//! The calls of `git`, with the one of the computer that runs the tests; without one there
//! is nothing to try. Every repository is made for the test and thrown away.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::acts::{Act, Named, Order};
use super::branches;
use super::config::ssh_of_user;
use super::log::{self, changed, commits, file, of_file};
use super::look::look;
#[cfg(windows)]
use super::reach::Links;
use super::status::{Kind, Status};
use super::{
    Failure, Git, Lines, Repository, SSH, State, Task, common_of, folder_of, lock, root_of,
    status_of, without_questions, words_of,
};
use crate::programs::Environment;
use crate::terminal::{Between, Launch, Program, Running, Size};
use crate::testing::{Place, Trial, environment_for_git, real_starter};
use crate::ui::Starter;

impl Trial {
    fn status(&self) -> Status {
        status_of(&self.git, &self.repository()).expect("a status")
    }

    /// The changes, each as its letter and its path.
    fn changes(&self) -> Vec<(Kind, String)> {
        let changes = self.status().changes.into_iter();
        changes.map(|change| (change.kind, change.path)).collect()
    }
}

#[test]
fn a_repository_is_found_from_every_folder_in_it() {
    let place = Place::new("git-around");
    place.repository("one/.git");
    place.write("one/src/deep/a.rs", "");
    let one = place.join("one");
    let found = Repository::around(&one.join("src").join("deep")).expect("a repository");
    assert_eq!((&found.root, &found.folder), (&one, &one.join(".git")));
    assert_eq!(found.common, found.folder);
    assert_eq!(
        found.inside(&one.join("src/deep/a.rs")),
        Some("src/deep/a.rs".into())
    );
    assert_eq!((found.inside(&one), found.inside(&place.0)), (None, None));
    assert_eq!(
        found.file("src/deep/a.rs"),
        one.join("src").join("deep").join("a.rs")
    );
    assert_eq!(found.file("inner/"), one.join("inner"));
    // A second working tree and a submodule have a file that leads there.
    place.write("two/.git", "gitdir: ../one/.git/worktrees/two\n");
    place.write("one/.git/worktrees/two/HEAD", "ref: refs/heads/main\n");
    place.write("one/.git/worktrees/two/commondir", "../..\n");
    let two = Repository::around(&place.join("two")).expect("a repository");
    assert_eq!(
        two.folder,
        place.join("two").join("../one/.git/worktrees/two")
    );
    assert_eq!(two.common, two.folder.join("../.."));
    // A file that says nothing leads nowhere.
    place.write("three/.git", "nonsense");
    assert_eq!(folder_of(&place.join("three")), None);
    assert_eq!(Repository::around(&place.join("three")), None);
    assert_eq!(root_of(Path::new("/")), None);
    assert_eq!(common_of(Path::new("/none")), PathBuf::from("/none"));
    // A folder of this name that lacks what makes a repository is none, and the next one
    // above it counts, as for `git`.
    for (name, text) in [
        ("HEAD", ""),
        ("HEAD", "main"),
        ("config", ""),
        ("refs/x", ""),
    ] {
        let inner = format!("one/src/{}/.git/{name}", text.len());
        place.write(&inner, text);
        let inner = place.join(&inner);
        assert_eq!(root_of(&inner), Some(&*one), "{inner:?}");
    }
    place.repository("one/src/.git");
    let deep = one.join("src").join("deep");
    assert_eq!(root_of(&deep), Some(&*one.join("src")));
}

#[test]
fn the_status_follows_the_files() {
    let Some(trial) = Trial::new("status") else {
        return;
    };
    let status = trial.status();
    assert_eq!(
        (status.commit, status.branch.as_deref()),
        (None, Some("main"))
    );
    trial.write("a.txt", "one\n");
    trial.write("b c/d.txt", "two\n");
    trial.write("gone.txt", "three\n");
    trial.write(".gitignore", "ignored\n");
    trial.write("ignored/x", "");
    assert_eq!(trial.changes().len(), 4);
    trial.commit("First");
    assert_eq!(trial.changes(), []);
    trial.write("a.txt", "other\n");
    trial.write("new/one.txt", "");
    trial.write("new/two.txt", "");
    std::fs::remove_file(trial.root().join("gone.txt")).expect("removed");
    trial.act(&["mv", "b c/d.txt", "\u{E4} e.txt"]);
    assert_eq!(
        trial.changes(),
        [
            (Kind::Modified, "a.txt".to_owned()),
            (Kind::Deleted, "gone.txt".to_owned()),
            (Kind::New, "new/one.txt".to_owned()),
            (Kind::New, "new/two.txt".to_owned()),
            (Kind::Renamed, "\u{E4} e.txt".to_owned()),
        ]
    );
    let renamed = trial.status().changes.pop().expect("a change");
    assert_eq!(renamed.from.as_deref(), Some("b c/d.txt"));
}

#[test]
fn a_merge_that_waits_for_somebody_is_told() {
    let Some(trial) = Trial::new("merge") else {
        return;
    };
    trial.write("a.txt", "one\n");
    trial.commit("First");
    trial.act(&["switch", "-c", "other"]);
    trial.write("a.txt", "two\n");
    trial.commit("Second");
    trial.act(&["switch", "main"]);
    trial.write("a.txt", "three\n");
    trial.commit("Third");
    let failure = trial.try_to(&["merge", "other"]).expect_err("a conflict");
    let Failure::Said(1, text) = failure else {
        panic!("{failure:?}");
    };
    assert!(text.contains("CONFLICT"), "{text}");
    let status = trial.status();
    assert!(status.has_conflicts() && status.state == State::Merge);
    trial.act(&["merge", "--abort"]);
    assert_eq!(trial.status().state, State::Usual);
}

#[test]
fn commits_branches_and_old_texts_are_read() {
    let Some(trial) = Trial::new("log") else {
        return;
    };
    let repository = trial.repository();
    // A repository without a commit has none to tell of, and no old text.
    assert!(commits(&trial.git, &repository, "HEAD", (0, 9)).is_err());
    assert!(file(&trial.git, &repository, "HEAD", "a.txt").is_err());
    trial.write("a.txt", "one\n");
    trial.commit("First\n\nWith a body.");
    trial.write("a.txt", "two\r\n");
    trial.write("b.txt", "\u{E4}\n");
    trial.commit("Second");
    trial.act(&["mv", "a.txt", "c.txt"]);
    trial.commit("-Third");
    let some = |skip: usize, count: usize| -> Vec<String> {
        let commits = commits(&trial.git, &repository, "HEAD", (skip, count));
        let commits = commits.expect("commits").into_iter();
        commits.map(|commit| commit.subject).collect()
    };
    assert_eq!(some(0, 9), ["-Third", "Second", "First"]);
    assert_eq!([some(0, 1), some(2, 9)].concat(), ["-Third", "First"]);
    // A file keeps its commits under another name.
    let of = |path: &str| -> Vec<(String, String)> {
        let task = Task::default();
        let commits = of_file(&trial.git, &repository, ("HEAD", path), 9, &task);
        let commits = commits.expect("commits");
        let told = commits
            .into_iter()
            .map(|own| (own.commit.subject, own.path));
        told.collect()
    };
    let told = |all: &[(&str, &str)]| -> Vec<(String, String)> {
        let own = all.iter();
        own.map(|(subject, path)| ((*subject).to_owned(), (*path).to_owned()))
            .collect()
    };
    let names = [("-Third", "c.txt"), ("Second", "a.txt"), ("First", "a.txt")];
    assert_eq!(of("c.txt"), told(&names));
    assert_eq!(of("b.txt"), told(&[("Second", "b.txt")]));
    let list = commits(&trial.git, &repository, "HEAD", (0, 9)).expect("commits");
    assert_eq!(list[2].message(), "First\n\nWith a body.");
    let files = |commit: &log::Commit| -> Vec<(Kind, String)> {
        let files = changed(&trial.git, &repository, commit).expect("files");
        files
            .into_iter()
            .map(|file| (file.kind, file.path))
            .collect()
    };
    assert_eq!(files(&list[0]), [(Kind::Renamed, "c.txt".to_owned())]);
    assert_eq!(
        files(&list[1]),
        [
            (Kind::Modified, "a.txt".to_owned()),
            (Kind::New, "b.txt".to_owned())
        ]
    );
    assert_eq!(files(&list[2]), [(Kind::New, "a.txt".to_owned())]);
    let text = |commit: &str, path: &str| {
        let bytes = file(&trial.git, &repository, commit, path).expect("an answer");
        bytes.map(|bytes| String::from_utf8(bytes).expect("a text"))
    };
    assert_eq!(text(&list[1].id, "b.txt").as_deref(), Some("\u{E4}\n"));
    assert_eq!(text(&list[2].id, "a.txt").as_deref(), Some("one\n"));
    assert_eq!(text("HEAD", "a.txt"), None);
    // Branches of this repository and of a server.
    trial.act(&["branch", "side", "HEAD~1"]);
    trial.act(&["init", "--bare", "../server.git"]);
    trial.act(&["remote", "add", "origin", "../server.git"]);
    trial.act(&["push", "--set-upstream", "origin", "main"]);
    trial.write("d.txt", "");
    trial.commit("Fourth");
    let list = trial.branches();
    let names: Vec<String> = list.iter().map(branches::Branch::whole_name).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    let main = list.iter().find(|branch| branch.is_current).expect("one");
    assert_eq!((main.ahead, main.behind), (1, 0));
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    let known = trial.own().remotes;
    assert_eq!(
        (known.len(), known[0].address.as_str()),
        (1, "../server.git")
    );
    let status = trial.status();
    assert_eq!(status.upstream.and_then(|own| own.apart), Some((1, 0)));
}

/// What a repository names itself does not run when its settings are read, and what
/// watches its files and its scripts not even when its status is.
#[test]
fn reading_runs_nothing_of_the_repository() {
    let Some(trial) = Trial::new("safe") else {
        return;
    };
    trial.write("a.txt", "one\n");
    trial.write(".gitattributes", "*.txt filter=own\n");
    trial.commit("First");
    let mark = trial.place.join("ran");
    let order = format!(
        "echo ran > '{}'; cat",
        mark.to_string_lossy().replace('\\', "/")
    );
    trial.act(&["config", "core.fsmonitor", &order]);
    trial.act(&["config", "core.hooksPath", "hooks"]);
    trial.write("hooks/post-index-change", "#!/bin/sh\nexit 1\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let hook = trial.root().join("hooks/post-index-change");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).expect("a hook");
    }
    trial.write("a.txt", "two\n");
    let programs = [
        "Hooks in hooks: post-index-change",
        "core.hookspath = hooks",
    ];
    assert_eq!(trial.own().programs, programs);
    let status = trial.status();
    let paths: Vec<&str> = status.changes.iter().map(|change| &*change.path).collect();
    assert_eq!(paths, ["a.txt", "hooks/post-index-change"]);
    assert!(!mark.exists());
    // A filter runs as soon as somebody asks for the status.
    trial.act(&["config", "filter.own.clean", &order]);
    assert_eq!(trial.own().programs.len(), 3);
    assert!(!mark.exists());
    trial.status();
    assert!(mark.exists());
}

/// Windows would sign in there before anybody has agreed to anything. These lead back to the
/// test, so whoever follows one finds something.
#[test]
#[cfg(windows)]
fn a_repository_does_not_begin_on_another_computer() {
    let place = Place::new("git-away");
    place.repository("home");
    place.repository("outer/.git");
    place.write("outer/inner/a.txt", "");
    assert!(root_of(&place.join("outer/inner")).is_some());
    let named = format!("gitdir: {}\n", place.away("home"));
    place.write("tree/.git", named);
    assert_eq!(folder_of(&place.join("tree")), None);
    place.write("linked/commondir", place.away("home"));
    let linked = place.join("linked");
    assert!(Path::new(&place.away("home")).join("HEAD").is_file());
    assert_eq!(common_of(&linked), linked);
    if place.link_away("outer/inner/.git", "home") {
        // Neither is the one around it, which is another one.
        assert_eq!(root_of(&place.join("outer/inner")), None);
    }
}

/// It works in the folder of the repository, so each of them would be one of that.
#[test]
fn git_finds_no_program_in_a_folder_that_begins_nowhere() {
    let place = Place::new("git-path");
    let mut environment = environment_for_git(&place);
    // Whoever runs the test can have such a folder in the path.
    environment.path.retain(|folder| folder.is_absolute());
    let path_of = |environment: &Environment| {
        let git = Git::of(environment, real_starter()).ok()?;
        let mut own = git.variables.into_iter().rev();
        own.find(|(name, _)| name == "PATH")?.1
    };
    assert_eq!(path_of(&environment), None);
    environment.path.insert(0, "bin".into());
    if let Some(path) = path_of(&environment) {
        let mut folders = std::env::split_paths(&path);
        assert!(folders.all(|folder| folder.is_absolute()), "{path}");
    } else {
        assert!(Git::of(&environment, real_starter()).is_err());
    }
}

/// A commit can hold names that Linux has and that would lead somewhere else here.
#[test]
fn a_path_of_a_commit_stays_in_the_folder() {
    let root = Path::new("C:\\work");
    let repository = Repository {
        root: root.to_path_buf(),
        folder: root.join(".git"),
        common: root.join(".git"),
    };
    assert_eq!(repository.file("a/b.txt"), root.join("a").join("b.txt"));
    assert_eq!(repository.file("/a//b/"), root.join("a").join("b"));
    for path in ["../a", "a/../../b", "./a"] {
        let file = repository.file(path);
        let is_up = |part| part == std::path::Component::ParentDir;
        assert!(
            file.starts_with(root) && !file.components().any(is_up),
            "{file:?}"
        );
    }
    for path in [
        "\\\\server\\share\\a",
        "a/\\\\server\\share",
        "D:\\a",
        "a/D:/b",
        "a:b",
    ] {
        let file = repository.file(path);
        assert!(file.starts_with(root), "{file:?}");
        let has_sign = file.to_string_lossy().contains('\u{FFFD}');
        assert_eq!(has_sign, cfg!(windows), "{file:?}");
    }
}

#[test]
fn a_call_can_be_stopped_and_tells_what_went_wrong() {
    let Some(trial) = Trial::new("stop") else {
        return;
    };
    let failure = trial.try_to(&["switch", "none"]).expect_err("no branch");
    assert_eq!(
        failure,
        Failure::Said(128, "invalid reference: none".into())
    );
    // Nobody waits for it any more before it has begun.
    let task = Task::default();
    task.stop();
    let arguments: Vec<OsString> = vec!["status".into()];
    let stopped = trial.git.act(&trial.root(), &arguments, Vec::new(), &task);
    assert_eq!(stopped, Err(Failure::Stopped));
    let environment = crate::programs::Environment::default();
    let missing = Git::of(&environment, real_starter()).map(|_| ());
    let page = environment.source_of(&["git".to_owned()]);
    assert!(page.page.is_some() || page.install.is_some());
    assert_eq!(missing, Err(Failure::Missing(page)));
    // One that the settings name and that is not there is another thing.
    let named = vec![("git".to_owned(), "/none/git".to_owned())];
    let wrong = Git::of(&environment.with(named), real_starter()).map(|_| ());
    assert_eq!(wrong, Err(Failure::Named("/none/git".to_owned())));
}

/// Git gives a program that it starts for a message the variables of its repository.
#[test]
fn a_call_is_about_the_repository_of_its_folder() {
    let Some(trial) = Trial::new("ties") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.commit("First");
    trial.act(&["init", "../other"]);
    let mut environment = environment_for_git(&trial.place);
    let other = trial.place.join("other").join(".git");
    for name in ["GIT_DIR", "GIT_COMMON_DIR"] {
        let other = other.to_string_lossy().into_owned();
        environment.variables.push((name.to_owned(), other));
    }
    let git = Git::of(&environment, real_starter()).expect("git");
    let output = git.read(&trial.root(), &["log", "--format=%s"]);
    assert_eq!(output, Ok(b"First\n".to_vec()));
}

/// Disks that take capitals and small letters for the same can write a name otherwise
/// than a commit does.
#[test]
fn a_file_is_found_in_a_commit_also_with_other_capitals() {
    let Some(trial) = Trial::new("capitals") else {
        return;
    };
    trial.write("docs/readme.md", "a\n");
    trial.commit("First");
    let of = |path: &str| file(&trial.git, &trial.repository(), "HEAD", path);
    assert_eq!(of("docs/none.md"), Ok(None));
    assert_eq!(of("docs/readme.md"), Ok(Some(b"a\n".to_vec())));
    let folder = trial.root().join("docs");
    if folder.join("README.md").exists() {
        std::fs::rename(folder.join("readme.md"), folder.join("README.md")).expect("renamed");
        assert_eq!(of("docs/README.md"), Ok(Some(b"a\n".to_vec())));
    } else {
        assert_eq!(of("docs/README.md"), Ok(None));
    }
}

/// Most programs of macOS write a name with its accents apart, and `git` has it in one piece.
#[cfg(target_os = "macos")]
#[test]
fn a_file_is_found_in_a_commit_also_with_its_accents_apart() {
    let Some(trial) = Trial::new("accents") else {
        return;
    };
    trial.write("O\u{308}l/gro\u{308}ße.txt", "a\n");
    trial.commit("First");
    let of = |path: &str| file(&trial.git, &trial.repository(), "HEAD", path);
    assert_eq!(of("O\u{308}l/gro\u{308}ße.txt"), Ok(Some(b"a\n".to_vec())));
    assert_eq!(of("Öl/größe.txt"), Ok(Some(b"a\n".to_vec())));
    // A repository that comes from another system can lack the setting that tells `git` to
    // put them together.
    trial.act(&["config", "core.precomposeunicode", "false"]);
    assert_eq!(of("Öl/gro\u{308}ße.txt"), Ok(Some(b"a\n".to_vec())));
}

/// Of a list with more files than anybody reads the first ones count, each of them whole.
#[test]
fn a_very_long_state_is_cut_behind_a_file() {
    // Where the list ends goes by the length of the names: within one of them at least once.
    for length in [200, 203, 206, 209] {
        let Some(trial) = Trial::new("long-state") else {
            return;
        };
        // They are in the index and nowhere else.
        let name = |number: usize| format!("{}/{number:05}.txt", "l".repeat(length));
        let line = |number: usize| format!("100644 {} 0\t{}\n", "1".repeat(40), name(number));
        let lines: String = (0..14_000).map(line).collect();
        let arguments = ["update-index", "--index-info"].map(OsString::from);
        let task = Task::default();
        let made = trial
            .git
            .act(&trial.root(), &arguments, lines.into_bytes(), &task);
        assert!(made.is_ok(), "{made:?}");
        let status = trial.status();
        let count = status.changes.len();
        assert!(status.is_cut && count > 10_000, "{count}");
        for (number, change) in status.changes.iter().enumerate() {
            assert_eq!(change.path, name(number));
        }
    }
}

/// The list of all packs names them as it stands there, whoever wrote it, and so a name can lead
/// to a link in the folder of the files. The one here leads to another folder of the test.
#[test]
#[cfg(windows)]
fn a_list_of_packs_leads_nowhere() {
    let Some(trial) = Trial::new("packs") else {
        return;
    };
    trial.write("a.txt", "1\n");
    trial.commit("First");
    trial.act(&["repack", "-adq"]);
    trial.act(&["multi-pack-index", "write"]);
    let packs = trial.root().join(".git/objects/pack");
    let list = packs.join("multi-pack-index");
    let files = std::fs::read_dir(&packs).expect("packs").flatten();
    let files: Vec<PathBuf> = files.map(|entry| entry.path()).collect();
    let store = trial.place.join("home/store");
    std::fs::create_dir_all(&store).expect("a folder");
    let mut bytes = std::fs::read(&list).expect("a list");
    for file in files.iter().filter(|file| **file != list) {
        let name = file
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        // As long as the one that it takes the place of.
        let end = name.rfind('.').expect("an ending");
        let other = format!("../../../L/{}{}", "x".repeat(end - 11), &name[end..]);
        let at = bytes
            .windows(name.len())
            .position(|own| own == name.as_bytes());
        if let Some(at) = at {
            bytes[at..at + name.len()].copy_from_slice(other.as_bytes());
        }
        std::fs::rename(file, store.join(&other[11..])).expect("it moves");
    }
    let mut rights = std::fs::metadata(&list).expect("a list").permissions();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "Windows has no others"
    )]
    rights.set_readonly(false);
    std::fs::set_permissions(&list, rights).expect("rights");
    std::fs::write(&list, bytes).expect("a list");
    if std::os::windows::fs::symlink_dir(&store, trial.root().join("L")).is_err() {
        return;
    }
    let mut plain = std::process::Command::new(&trial.git.program);
    plain
        .current_dir(trial.root())
        .args(["cat-file", "-e", "HEAD"]);
    for (name, value) in &trial.git.variables {
        match value {
            Some(value) => plain.env(name, value),
            None => plain.env_remove(name),
        };
    }
    // As long as this holds, the setting matters.
    assert!(plain.output().expect("git").status.success());
    let own = trial.git.read(&trial.root(), &["cat-file", "-e", "HEAD"]);
    assert!(matches!(own, Err(Failure::Said(..))), "{own:?}");
    // A call that does something goes by the list only where that is one of `git`.
    let has = |git: &Git| {
        let asked = ["cat-file", "-e", "HEAD"].map(OsString::from);
        let told = git.act(&trial.root(), &asked, Vec::new(), &Task::default());
        told.is_ok()
    };
    assert!(has(&trial.git));
    let folders = vec![trial.root().join(".git")];
    assert!(!Links::of(&trial.repository(), folders).have_plain_packs());
    assert!(!has(&trial.git.without_packs()));
}

/// `git` keeps two lists to be faster, one of all packs and one of the folders with new files.
/// What the editor does in a repository leaves both to the user.
#[test]
fn an_act_leaves_the_lists_of_the_user_alone() {
    let Some(trial) = Trial::new("lists") else {
        return;
    };
    trial.write("a.txt", "1\n");
    trial.commit("First");
    trial.act(&["repack", "-adq"]);
    trial.act(&["multi-pack-index", "write"]);
    trial.act(&["update-index", "--force-untracked-cache"]);
    trial.act(&["status"]);
    let index = trial.root().join(".git/index");
    let has_folders = || {
        let bytes = std::fs::read(&index).expect("an index");
        bytes.windows(4).any(|own| own == b"UNTR")
    };
    assert!(has_folders());
    trial.write("a.txt", "2\n");
    let look = look(&trial.repository(), None, &[], || Ok(trial.git.clone()));
    let known = look.expect("a look").known;
    let named = || {
        let now = known.own_now(&trial.git, &[], false).expect("a judgement");
        let asked = ["config", "core.multiPackIndex"].map(OsString::from);
        let git = now.acting(&trial.git);
        let told = git.act(&trial.root(), &asked, Vec::new(), &Task::default());
        told.map(|told| told.output)
    };
    assert_eq!(named(), Err(Failure::Said(1, String::new())));
    let file = Named {
        path: "a.txt".to_owned(),
        from: None,
        is_known: true,
        is_open: true,
        is_left: false,
    };
    let order = Order {
        message: "Second".to_owned(),
        files: vec![file],
        amends: false,
        state: State::Usual,
    };
    let done = Act::Commit(order).run(&trial.git, &known, &[], &Task::default());
    assert!(done.is_ok() && has_folders(), "{done:?}");
    // One of somebody else, with a path in the place of a name, is no list for anybody.
    let list = trial.root().join(".git/objects/pack/multi-pack-index");
    let mut bytes = std::fs::read(&list).expect("a list");
    let mut parts = bytes.windows(5);
    let name = parts.position(|own| own == b"pack-").expect("a name");
    bytes[name + 4] = b'/';
    std::fs::rename(&list, list.with_extension("old")).expect("it goes");
    std::fs::write(&list, bytes).expect("a list");
    if cfg!(windows) {
        assert_eq!(named(), Ok("false\n".to_owned()));
    }
}

/// A program that says nothing and goes on until somebody ends it. How the systems end one
/// with all that it started is for the tests of their layers.
#[derive(Clone, Default)]
struct Endless(Arc<(Mutex<bool>, Condvar)>);

impl Program for Endless {
    fn resize(&self, _size: Size) {}

    fn runs(&self) -> Option<String> {
        None
    }

    fn code(&self) -> Option<i32> {
        lock(&self.0.0).then_some(1)
    }

    fn end(&self) {
        *lock(&self.0.0) = true;
        self.0.1.notify_all();
    }
}

impl Read for Endless {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        let has_ended = lock(&self.0.0);
        let whole = Duration::from_secs(60);
        let (_held, waited) = {
            self.0
                .1
                .wait_timeout_while(has_ended, whole, |ended| !*ended)
        }
        .unwrap_or_else(PoisonError::into_inner);
        assert!(!waited.timed_out(), "nobody ends it");
        Ok(0)
    }
}

#[test]
fn a_call_that_is_stopped_ends_at_once() {
    let Some(trial) = Trial::new("stopped") else {
        return;
    };
    let starter: Starter = Arc::new(|_: &Launch<'_>| {
        let program = Endless::default();
        Ok(Running {
            input: Box::new(io::sink()),
            output: Box::new(program.clone()),
            errors: Some(Box::new(program.clone())),
            program: Arc::new(program),
            between: Between::Nothing,
        })
    });
    let git = Git {
        starter,
        ..trial.git.clone()
    };
    for is_early in [true, false] {
        for is_act in [true, false] {
            let call = |task: &Task| {
                if is_act {
                    git.act(&trial.root(), &[], Vec::new(), task).err()
                } else {
                    git.read_for(&trial.root(), &[], Some(task)).err()
                }
            };
            let task = Task::default();
            if is_early {
                task.stop();
            }
            let stopped = std::thread::scope(|scope| {
                let waits = scope.spawn(|| call(&task));
                if !is_early {
                    std::thread::sleep(Duration::from_millis(50));
                    assert!(!waits.is_finished());
                    task.stop();
                }
                waits.join().expect("no panic")
            });
            assert_eq!(stopped, Some(Failure::Stopped), "{is_early} {is_act}");
        }
    }
}

#[test]
fn ssh_gets_the_option_that_keeps_it_from_asking() {
    for (command, expected) in [
        ("ssh", Some("ssh -o BatchMode=yes")),
        (
            "ssh -i ~/.ssh/work",
            Some("ssh -i ~/.ssh/work -o BatchMode=yes"),
        ),
        (
            "'C:/Program Files/OpenSSH/ssh.exe' -v",
            Some("'C:/Program Files/OpenSSH/ssh.exe' -v -o BatchMode=yes"),
        ),
        (
            "C:\\Windows\\SSH.EXE",
            Some("C:\\Windows\\SSH.EXE -o BatchMode=yes"),
        ),
        ("plink.exe -batch", None),
        ("/opt/ssh/tunnel", None),
        ("", None),
    ] {
        assert_eq!(without_questions(command).as_deref(), expected, "{command}");
    }
}

/// Windows gives a program without a window a console that nobody sees.
#[test]
fn only_windows_needs_that_option() {
    let Some(trial) = Trial::new("ssh") else {
        return;
    };
    let command_of = |git: &Git, configured: Option<&str>| {
        let git = git.unasked(configured);
        let mut own = git.variables.iter().filter(|(name, _)| name == SSH);
        let last = own.next_back().and_then(|(_, value)| value.clone());
        assert!(own.next().is_none());
        last
    };
    let on_windows = |command: &str| cfg!(windows).then(|| command.to_owned());
    assert_eq!(
        command_of(&trial.git, None),
        on_windows("ssh -o BatchMode=yes")
    );
    assert_eq!(
        command_of(&trial.git, Some("ssh -4")),
        on_windows("ssh -4 -o BatchMode=yes")
    );
    assert_eq!(command_of(&trial.git, Some("plink")), None);
    // A variable of the user goes before the configuration, and that before GIT_SSH.
    let environment = |name: &str, value: &str| {
        let mut environment = environment_for_git(&trial.place);
        let pair = (name.to_owned(), value.to_owned());
        environment.variables.push(pair);
        Git::of(&environment, real_starter()).expect("git")
    };
    let git = environment(SSH, "ssh -6");
    let own = if cfg!(windows) {
        "ssh -6 -o BatchMode=yes"
    } else {
        "ssh -6"
    };
    assert_eq!(command_of(&git, Some("ssh -4")).as_deref(), Some(own));
    let git = environment("GIT_SSH", "C:\\a b\\ssh.exe");
    assert_eq!(
        command_of(&git, None),
        on_windows("'C:\\a b\\ssh.exe' -o BatchMode=yes")
    );
    assert_eq!(
        command_of(&git, Some("ssh")),
        on_windows("ssh -o BatchMode=yes")
    );
    // Whoever has a program that asks in the place of ssh keeps it.
    let git = environment("SSH_ASKPASS_REQUIRE", "force");
    assert_eq!(command_of(&git, Some("ssh")), None);
}

/// A clone is about no repository, also not about one around its folder.
#[test]
fn a_clone_goes_by_the_configuration_of_the_user_alone() {
    let Some(trial) = Trial::new("ssh-user") else {
        return;
    };
    trial.act(&["config", "--global", "--unset", "core.sshCommand"]);
    trial.act(&["config", "core.sshCommand", "of-the-repository"]);
    assert_eq!(ssh_of_user(&trial.git, &trial.root()), None);
    assert_eq!(trial.own().ssh.as_deref(), Some("of-the-repository"));
    trial.act(&["config", "--global", "core.sshCommand", "ssh -4"]);
    let found = ssh_of_user(&trial.git, &trial.root());
    assert_eq!(found.as_deref(), Some("ssh -4"));
    // That of the repository goes before it for what the repository does.
    assert_eq!(trial.own().ssh.as_deref(), Some("of-the-repository"));
}

#[test]
fn what_a_stopped_clone_began_is_taken_away() {
    let Some(trial) = Trial::new("clone-stopped") else {
        return;
    };
    trial.place.write("into/half/.git/objects/pack/a.pack", "x");
    let pack = trial.place.join("into/half/.git/objects/pack/a.pack");
    let mut kept = pack.metadata().expect("a file").permissions();
    kept.set_readonly(true);
    std::fs::set_permissions(&pack, kept).expect("read only, as git has it");
    let task = Task::default();
    task.stop();
    let folder = trial.place.join("into").join("half");
    let address = trial.root().to_string_lossy().into_owned();
    let stopped = super::acts::clone(&trial.git, &address, &folder, &task);
    assert_eq!(stopped, Err(Failure::Stopped));
    assert!(!folder.exists());
}

#[test]
fn progress_is_the_last_line_that_says_something() {
    let mut lines = Lines::default();
    assert_eq!(lines.last(), None);
    lines.add(b"Enumerating objects: 5, done.\n");
    lines.add(b"Writing objects:  20% (1/5)\rWriting objects: ");
    assert_eq!(lines.last().as_deref(), Some("Writing objects:"));
    lines.add(b" 60% (3/5)\r");
    assert_eq!(lines.last().as_deref(), Some("Writing objects:  60% (3/5)"));
    lines.add(b"\nremote: Resolving deltas\n");
    assert_eq!(lines.last().as_deref(), Some("Resolving deltas"));
    // What was written over is no part of what stays.
    assert_eq!(
        lines.whole(),
        "Enumerating objects: 5, done.\n\nremote: Resolving deltas\n"
    );
}

#[test]
fn an_error_is_told_without_what_is_for_the_command_line() {
    let errors = b"\x1b[31merror:\x1b[m one\nhint: do this\n\nfatal: two\n";
    assert_eq!(words_of(errors, b"other"), "one\ntwo");
    assert_eq!(
        words_of(b"\n", b"CONFLICT (content)\n"),
        "CONFLICT (content)"
    );
    let many: String = (0..40).map(|number| format!("{number}\n")).collect();
    let told = words_of(many.as_bytes(), b"");
    assert!(
        told.starts_with("\u{2026}\n24\n") && told.ends_with("\n39"),
        "{told}"
    );
}
