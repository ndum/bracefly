//! Tests of what a repository can have `git` run. Where it matters what `git` itself
//! does, the one of the computer is asked, in repositories made for the test.

use std::path::Path;

use super::Matters::{Always, Never, WhenActing};
use super::{Own, agreement, can_be_far, is_of_this_computer, matters, settings_in};
use crate::git::look::{Look, look};
use crate::git::reach::Reach;
use crate::git::{Failure, Repository};
use crate::testing::{Place, Trial};

fn repository(place: &Place) -> Repository {
    let root = place.join("work");
    Repository {
        folder: root.join(".git"),
        common: root.join(".git"),
        root,
    }
}

/// The list as `git` writes it.
fn list(settings: &[(&str, &str, &str)]) -> String {
    let settings = settings.iter();
    let settings = settings
        .map(|(scope, name, value)| format!("{scope}\0file:.git/config\0{name}\n{value}\0"));
    settings.collect()
}

fn read(text: &str, repository: &Repository) -> Own {
    Own::read(text, repository, &repository.common.join("hooks"))
}

fn script(place: &Place, path: &str) {
    place.write(path, "#!/bin/sh\ntouch \"$(dirname \"$0\")/ran\"\ncat\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(place.join(path), mode).expect("a script");
    }
}

#[test]
fn only_the_settings_of_the_repository_itself_count() {
    let text = "system\0file:/etc/gitconfig\0filter.lfs.clean\ngit-lfs\0\
                global\0file:C:/home/.gitconfig\0core.sshcommand\nssh -i key\0\
                command\0command line:\0core.fsmonitor\na\0\
                local\0file:.git/config\0core.bare\0\
                worktree\0file:.git/config.worktree\0gpg.program\nb\0";
    let settings = settings_in(text);
    let own: Vec<_> = { settings.iter() }
        .filter(|own| own.is_own)
        .map(|own| (own.name, own.value, own.file))
        .collect();
    let expected = [
        // One without a value is switched on.
        ("core.bare", "true", Some(".git/config")),
        ("gpg.program", "b", Some(".git/config.worktree")),
    ];
    assert_eq!(own, expected);
    assert_eq!(settings[2].file, None);
    let place = Place::new("git-scope");
    let own = read(text, &repository(&place));
    assert_eq!(own.programs, ["gpg.program = b"]);
    assert_eq!(own.ssh.as_deref(), Some("ssh -i key"));
}

#[test]
fn a_setting_that_nobody_knows_counts_as_one_that_can_run_something() {
    for (name, value, expected) in [
        ("core.bare", "false", Never),
        ("core.fsmonitor", "./watch.sh", Never),
        ("core.editor", "./edit.sh", Never),
        ("core.sshcommand", "./ssh.sh", WhenActing),
        // Scripts can come into a folder that is empty now.
        ("core.hookspath", ".githooks", WhenActing),
        ("core.whatever", "a", Always),
        ("filter.crypt.v2.clean", "./crypt", Always),
        ("filter.crypt.v2.required", "true", Never),
        ("filter.crypt.v2.clean", "", Never),
        ("credential.https://a.ch.helper", "!f() { :; }", WhenActing),
        ("credential.helper", "store", WhenActing),
        ("credential.username", "a", Never),
        (
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
            Never,
        ),
        ("remote.origin.url", "https://a.ch/b.git", Never),
        ("remote.origin.url", "ext::sh -c ./a", WhenActing),
        ("remote.origin.pushurl", ".git/srv", WhenActing),
        ("remote.origin.uploadpack", "./up.sh", WhenActing),
        ("remote.origin.promisor", "true", Never),
        // `git` looks for a program for a way that it does not know, or for an alias.
        ("remote.origin.url", "evil://a/b", WhenActing),
        ("remote.origin.url", "SSH://a/b", Never),
        ("branch.a.b.merge", "refs/heads/main", Never),
        ("branch.a.mergeoptions", "--strategy=b", WhenActing),
        // An address can stand in the place of a server.
        ("branch.a.b.remote", "origin", Never),
        ("branch.a.remote", ".", Never),
        ("branch.a.remote", "https://a.ch/b.git", Never),
        ("branch.a.remote", "./vendor/lib.git", WhenActing),
        ("branch.a.pushremote", "vendor", WhenActing),
        ("remote.pushdefault", "origin", Never),
        ("remote.pushdefault", "vendor/lib.git", WhenActing),
        ("pull.rebase", "true", Never),
        ("pull.twohead", "ort recursive", Never),
        ("pull.twohead", "ort evil", WhenActing),
        ("pull.octopus", "evil", WhenActing),
        ("diff.png.textconv", "./a", WhenActing),
        ("diff.renames", "copies", Never),
        ("merge.ours.driver", "true", WhenActing),
        ("merge.ff", "only", Never),
        ("gpg.ssh.defaultkeycommand", "./a", WhenActing),
        ("http.https://a.ch.extraheader", "a: b", WhenActing),
        ("http.postbuffer", "1", Never),
        ("lfs.extension.a.clean", "./a", Always),
        ("lfs.https://a.ch/b.git/info/lfs.access", "basic", Never),
        ("extensions.partialclone", "origin", Never),
        ("extensions.other", "a", Always),
        ("url.https://b.ch/.insteadof", "https://a.ch/", WhenActing),
        ("protocol.ext.allow", "always", WhenActing),
        ("protocol.version", "2", Never),
        ("gc.auto", "0", Never),
        ("gc.recentobjectshook", "./a", WhenActing),
        ("hook.a.command", "./a", WhenActing),
        ("submodule.d.update", "!e", Never),
        ("alias.f", "!g", WhenActing),
        ("gitflow.branch.master", "main", Never),
        // A file that is not there yet can come with the next commit.
        ("include.path", "../.gitconfig", WhenActing),
        ("includeif.onbranch:a.path", "more", WhenActing),
        ("unheard.of", "a", Always),
        ("nonsense", "a", Always),
    ] {
        let found = matters(name, value, &["origin"]);
        assert_eq!(found, expected, "{name} = {value}");
    }
    // Another computer would learn who asks for a file there.
    let expected = if cfg!(windows) { Always } else { Never };
    for far in [
        "//server/share/a",
        ":(optional)//server/share/a",
        "%(prefix)///server/a",
    ] {
        assert_eq!(matters("core.attributesfile", far, &[]), expected, "{far}");
        assert_eq!(matters("remote.origin.url", far, &[]), WhenActing, "{far}");
    }
}

#[test]
fn addresses_that_stay_on_this_computer_run_what_lies_there() {
    for address in [
        "../server.git",
        "/srv/a.git",
        "C:\\work\\a.git",
        "c:/work/a.git",
        "file:///srv/a.git",
        "FILE:///srv/a.git",
        "evil://a/b",
        "ext::sh -c a",
        "gcrypt::https://a.ch/b",
        "a/b:c",
    ] {
        assert!(is_of_this_computer(address), "{address}");
    }
    for address in [
        "https://a.ch/b.git",
        "git@example.org:b/c.git",
        "work:b/c.git",
        "ssh://git@[::1]:22/a",
        "git@[::1]:a",
    ] {
        assert!(!is_of_this_computer(address), "{address}");
    }
    let is_far = ["//a/b", "\\\\a\\b", " \"//a/b\"", "/\\a", "a (//b)"].map(can_be_far);
    assert_eq!(is_far, [cfg!(windows); 5]);
    for near in [
        "/a",
        "a//b",
        "https://a",
        "see https://a",
        "C:\\\\a",
        "/a///b",
        "",
    ] {
        assert!(!can_be_far(near), "{near}");
    }
}

#[test]
fn servers_have_the_first_of_their_addresses_as_git_writes_it() {
    let place = Place::new("git-servers");
    let repository = repository(&place);
    let text = list(&[
        ("global", "url.ssh://github.com/.insteadof", "gh:"),
        ("global", "url.https://mirror.ch/.insteadof", "gh:big/"),
        ("local", "remote.origin.url", "gh:a/b.git"),
        ("local", "remote.origin.url", "other"),
        ("local", "remote.a.b.url", "gh:big/c"),
        ("local", "remote.c.pushurl", "d"),
    ]);
    let own = read(&text, &repository);
    let told: Vec<_> = { own.remotes.iter() }
        .map(|remote| (remote.name.as_str(), remote.address.as_str()))
        .collect();
    let expected = [
        ("origin", "ssh://github.com/a/b.git"),
        ("a.b", "https://mirror.ch/c"),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_new_branch_goes_to_the_server_that_the_settings_name() {
    let place = Place::new("git-pushes");
    let repository = repository(&place);
    let server = |settings: &[(&str, &str, &str)], branch: &str| {
        let own = read(&list(settings), &repository);
        own.server_for(branch).map(str::to_owned)
    };
    let mut settings = vec![("local", "remote.team.url", "https://a.ch/b")];
    assert_eq!(server(&settings, "x").as_deref(), Some("team"));
    settings.push(("local", "remote.origin.url", "https://a.ch/c"));
    assert_eq!(server(&settings, "x").as_deref(), Some("origin"));
    settings.push(("global", "remote.pushdefault", "team"));
    assert_eq!(server(&settings, "x").as_deref(), Some("team"));
    settings.push(("local", "branch.x.pushremote", "fork"));
    assert_eq!(server(&settings, "x").as_deref(), Some("fork"));
    assert_eq!(server(&settings, "y").as_deref(), Some("team"));
    assert_eq!(server(&[], "x"), None);
}

/// Also in the user's own configuration, for one branch and for all.
#[test]
fn how_commits_come_together_at_a_pull_is_known() {
    let place = Place::new("git-pull");
    let repository = repository(&place);
    for (scope, name, says) in [
        ("global", "pull.rebase", true),
        ("local", "pull.ff", true),
        ("local", "branch.main.rebase", true),
        ("local", "branch.main.merge", false),
        ("global", "push.default", false),
    ] {
        let text = list(&[(scope, name, "true")]);
        assert_eq!(read(&text, &repository).says_how_to_pull, says, "{name}");
    }
}

#[test]
fn scripts_are_told_with_their_folder() {
    let place = Place::new("git-hooks");
    let repository = repository(&place);
    script(&place, "work/.git/hooks/pre-commit.sample");
    assert!(read("", &repository).programs.is_empty());
    script(&place, "work/.git/hooks/pre-commit");
    script(&place, "work/.git/hooks/commit-msg");
    let own = read("", &repository);
    assert_eq!(
        own.programs,
        ["Hooks in .git/hooks: commit-msg, pre-commit"]
    );
    assert!(!own.needs_word);
    // Those of another folder, also of one outside of the repository.
    script(&place, "shared/pre-push");
    let shared = place.join("shared");
    let text = list(&[("local", "core.hookspath", "../shared")]);
    let own = Own::read(&text, &repository, &shared);
    let expected = format!("Hooks in {}: pre-push", shared.display());
    assert_eq!(own.programs, [&*expected, "core.hookspath = ../shared"]);
    assert!(own.has_hooks);
    // Where the user's own configuration names the folder, they are the user's.
    let text = list(&[("global", "core.hookspath", "~/hooks")]);
    let own = Own::read(&text, &repository, &shared);
    assert!(own.programs.is_empty() && own.has_hooks);
    assert!(own.files.contains(&shared));
    // But not where that is a folder of each repository.
    script(&place, "work/.githooks/pre-push");
    let text = list(&[("global", "core.hookspath", ".githooks")]);
    let own = Own::read(&text, &repository, &repository.root.join(".githooks"));
    assert_eq!(own.programs, ["Hooks in .githooks: pre-push"]);
    let own = Own::read(&text, &repository, &repository.root.join("none"));
    assert!(own.programs.is_empty() && !own.has_hooks);
}

/// The disk finds a script in every spelling, and nobody can say what is in a folder that
/// cannot be read.
#[test]
fn a_script_does_not_hide_behind_its_name() {
    let place = Place::new("git-hooks-names");
    let repository = repository(&place);
    script(&place, "work/.git/hooks/pre-commit.EXE");
    let own = read("", &repository);
    if cfg!(windows) {
        assert_eq!(own.programs, ["Hooks in .git/hooks: pre-commit"]);
    } else {
        assert!(own.programs.is_empty());
    }
    place.write("work/.git/list", "");
    let own = Own::read("", &repository, &repository.common.join("list"));
    assert_eq!(own.programs, ["Hooks in .git/list"]);
    if cfg!(windows) {
        let own = Own::read("", &repository, Path::new("//localhost/bracefly-none"));
        assert_eq!((own.programs.len(), own.has_hooks), (1, true));
    }
}

/// Older versions of `git` read servers from files of their own.
#[test]
fn a_server_in_a_file_of_its_own_is_told() {
    let place = Place::new("git-remotes");
    let repository = repository(&place);
    place.write("work/.git/remotes/origin", "URL: ./vendor/lib.git\n");
    place.write("work/.git/branches/main", "../other\n");
    let own = read("", &repository);
    assert_eq!(own.programs, [".git/remotes/origin", ".git/branches/main"]);
    assert!(own.files.contains(&repository.common.join("remotes")));
}

/// `git` would ask for these paths before anybody could say anything.
#[test]
fn a_path_to_another_computer_is_found_before_git_is_called() {
    const FAR: &str = "//localhost/bracefly-none";
    let Some(trial) = Trial::new("config-reach") else {
        return;
    };
    let place = &trial.place;
    let repository = repository(place);
    let far = |files: &[(&str, &str)]| {
        for (path, text) in files {
            place.write(&format!("work/.git/{path}"), text);
        }
        let reach = Reach::of(&trial.git, &repository).expect("its settings");
        for (path, _) in files {
            std::fs::remove_file(place.join("work/.git").join(path)).expect("gone");
        }
        reach
    };
    let include = |path: &str| format!("[include]\n\tpath = {path}\n");
    for (name, text) in [
        ("config", include(&format!("{FAR}/a"))),
        ("config", include("\"/\"\"/localhost/bracefly-none/a\"")),
        ("config", include("/\\\n/localhost/bracefly-none/a")),
        ("config", include("\\\\\\\\localhost\\\\bracefly-none")),
        ("config", include(&format!("%(prefix)/{FAR}/a"))),
        ("config", include(&format!(":(optional){FAR}/a"))),
        (
            "config",
            format!("[includeIf \"onbranch:x\"] path = {FAR}/a\n"),
        ),
        ("config", format!("[CORE]\n\tWorkTree = {FAR}/a\n")),
        ("config.worktree", include(&format!("{FAR}/a"))),
        ("commondir", format!("{FAR}/a\n")),
        ("objects/info/alternates", format!("/near\n{FAR}/objects\n")),
        (
            "objects/info/alternates",
            "\"\\057/localhost/bracefly-none\"\n".to_owned(),
        ),
    ] {
        let found = far(&[(name, &text)]).far;
        if cfg!(windows) {
            assert_eq!(found.len(), 1, "{name} {text:?}: {found:?}");
            assert!(found[0].starts_with(&format!(".git/{name}: ")), "{found:?}");
        } else {
            assert_eq!(found, [""; 0], "{name} {text:?}");
        }
    }
    // Over another file with settings, which can also be missing, and another folder with
    // objects.
    let more = include(&format!("{FAR}/a"));
    let reach = far(&[
        (
            "config",
            &(include("more") + "\tpath = none\n\tpath = ~/own\n"),
        ),
        ("more", &more),
        ("objects/info/alternates", "../other\n"),
        ("other/info/alternates", FAR),
    ]);
    let folder = place.join("work").join(".git");
    let mut files = vec![folder.join("more")];
    // Elsewhere two slashes begin a path of this computer.
    if !cfg!(windows) {
        files.push(format!("{FAR}/a").into());
    }
    files.push(folder.join("none"));
    assert_eq!(reach.files[..files.len()], files);
    if cfg!(windows) {
        let list = folder.join("objects/../other/info/alternates");
        let list = list.strip_prefix(place.join("work")).expect("inside");
        let list = list.to_string_lossy().replace('\\', "/");
        let expected = [
            format!("{list}: {FAR}"),
            format!(".git/more: include.path = {FAR}/a"),
        ];
        assert_eq!(reach.far, expected);
    }
    // What stays on this computer is nothing, and neither is an address.
    let near = "[include]\n\tpath = more\n[remote \"origin\"]\n\turl = //localhost/none/b.git\n\
                [core]\n\tworktree = ../../work\n\tattributesFile = //x\n";
    let reach = far(&[
        ("config", near),
        ("objects/info/alternates", "/near\n\n#//x\n"),
    ]);
    assert_eq!(reach.far, [""; 0]);
    // Neither does a file that stands for the folder lead there.
    place.write("other/.git", format!("gitdir: {FAR}/.git\n"));
    let other = Repository::around(&place.join("other"));
    assert_eq!(other.is_none(), cfg!(windows));
}

/// An archive can bring links in the folder of the repository, which `git` follows.
#[test]
#[cfg(windows)]
fn a_link_in_the_folder_of_a_repository_is_found() {
    const FAR: &str = "\\\\localhost\\bracefly-none";
    let Some(trial) = Trial::new("config-links") else {
        return;
    };
    let folder = trial.root().join(".git");
    let none = Reach::of(&trial.git, &trial.repository()).expect("a look");
    assert_eq!(none.far, [""; 0]);
    let made = [
        std::os::windows::fs::symlink_file(format!("{FAR}\\a"), folder.join("packed-refs")),
        std::os::windows::fs::symlink_dir(FAR, folder.join("objects/pack/far")),
        std::os::windows::fs::symlink_file("HEAD", folder.join("near")),
    ];
    if made.iter().any(Result::is_err) {
        return;
    }
    let found = Reach::of(&trial.git, &trial.repository()).expect("a look");
    let mut found = found.far;
    found.sort();
    let is_told = |line: &String| line.contains("localhost");
    assert!(found.len() == 2 && found.iter().all(is_told), "{found:?}");
    assert!(found[0].starts_with(".git/objects/pack/far: "));
    assert!(found[1].starts_with(".git/packed-refs: "));
    // A repository whose whole folder is such a link is none.
    let other = trial.place.join("other");
    std::fs::create_dir_all(&other).expect("a folder");
    std::os::windows::fs::symlink_dir(FAR, other.join(".git")).expect("a link");
    assert_eq!(Repository::around(&other), None);
}

/// Whoever has not agreed to such a path has no `git` called at all.
#[test]
fn a_repository_that_leads_to_another_computer_waits_for_the_word_of_the_user() {
    let Some(trial) = Trial::new("config-far") else {
        return;
    };
    trial
        .place
        .write("far/.git/commondir", "//localhost/bracefly-none\n");
    let root = trial.place.join("far");
    let repository = Repository {
        folder: root.join(".git"),
        common: root.join(".git"),
        root: root.clone(),
    };
    // One that cannot be started tells whether it was called.
    let mut git = trial.git.clone();
    git.program = trial.place.join("no-git");
    let far = vec![".git/commondir: //localhost/bracefly-none".to_owned()];
    let first = Own::of(&git, &repository, &|_| false);
    if cfg!(windows) {
        assert_eq!(first, Err(Failure::Distrusted(root.clone(), far.clone())));
    } else {
        assert!(matches!(first, Err(Failure::NotStarted(_))), "{first:?}");
    }
    let word = agreement(&root, &far);
    let then = Own::of(&git, &repository, &|asked| asked == word);
    assert!(matches!(then, Err(Failure::NotStarted(_))), "{then:?}");
}

/// The first look at the repository of `trial`, for a user who agreed to `agreed`.
fn looked(trial: &Trial, agreed: &[String]) -> Result<Look, Failure> {
    look(trial.repository(), None, agreed, || Ok(trial.git.clone()))
}

/// Whether the script beside it ran, which leaves a file.
fn ran(folder: &Path) -> bool {
    folder.join("ran").exists()
}

#[test]
fn a_repository_with_a_filter_of_its_own_is_read_only_with_the_word_of_the_user() {
    let Some(trial) = Trial::new("config-filter") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.write(".gitattributes", "*.txt filter=a=b\n");
    trial.commit("First");
    script(&trial.place, "work/tools/filter");
    trial.write("a.txt", "b\n");
    // A name with this sign cannot be switched off on the command line.
    trial.act(&["config", "filter.a=b.clean", "tools/filter"]);
    let programs = vec!["filter.a=b.clean = tools/filter".to_owned()];
    let distrusted = Failure::Distrusted(trial.root(), programs.clone());
    assert_eq!(looked(&trial, &[]).map(|_| ()), Err(distrusted));
    assert!(!ran(&trial.root().join("tools")));
    let agreed = agreement(&trial.root(), &programs);
    let found = looked(&trial, &[agreed]).expect("a look");
    assert_eq!(found.known.own.programs, programs);
    assert!(ran(&trial.root().join("tools")));
}

/// A file that is not there on purpose would be fetched by a program that the repository
/// names, and a repository inside of it has a configuration of its own.
#[test]
fn reading_asks_no_server_and_no_repository_inside() {
    let Some(trial) = Trial::new("config-lazy") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.commit("First");
    script(&trial.place, "work/tools/up");
    let inner = trial.place.join("work").join("inner");
    trial.act(&["init", "inner"]);
    let inner_git = |arguments: &[&str]| {
        let mut all = vec!["-C", "inner"];
        all.extend_from_slice(arguments);
        trial.act(&all)
    };
    std::fs::write(inner.join("b.txt"), "b\n").expect("a file");
    inner_git(&["add", "b.txt"]);
    inner_git(&["commit", "-m", "Inner"]);
    trial.act(&["add", "inner", "a.txt"]);
    trial.act(&["commit", "-m", "Second"]);
    let tool = trial
        .root()
        .join("tools/up")
        .to_string_lossy()
        .replace('\\', "/");
    inner_git(&["config", "core.fsmonitor", &tool]);
    inner_git(&["config", "filter.x.clean", &tool]);
    std::fs::write(inner.join(".gitattributes"), "* filter=x\n").expect("a file");
    std::fs::write(inner.join("b.txt"), "c\n").expect("a file");
    for (name, value) in [
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.uploadpack", &*tool),
        ("remote.origin.url", "../server.git"),
    ] {
        trial.act(&["config", name, value]);
    }
    let blob = trial.act(&["rev-parse", "HEAD:a.txt"]);
    let (start, rest) = blob.trim().split_at(2);
    let lost = trial.root().join(".git/objects").join(start).join(rest);
    let mut open = lost.metadata().expect("an object").permissions();
    #[expect(clippy::permissions_set_readonly_false, reason = "a file of the test")]
    open.set_readonly(false);
    std::fs::set_permissions(&lost, open).expect("writable");
    std::fs::remove_file(&lost).expect("removed");
    trial.write("a.txt", "b\n");
    let found = looked(&trial, &[]).expect("a look");
    assert_eq!(found.status.changes.len(), 2, "{:?}", found.status.changes);
    let origin = crate::git::look::Origin {
        root: trial.root(),
        commit: "HEAD".into(),
        path: "a.txt".into(),
    };
    // What is lost is no file without text.
    assert!(crate::git::look::held_at(&found.known, &origin).is_err());
    assert!(!ran(&trial.root().join("tools")));
}

/// A setting can count on one branch only, and stand in another file.
#[test]
fn the_settings_are_read_again_when_they_can_be_others() {
    let Some(trial) = Trial::new("config-again") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.commit("First");
    trial.act(&["config", "include.path", "../more"]);
    trial.act(&["config", "includeIf.onbranch:other.path", "../evil"]);
    trial.write("more", "[user]\n\tname = B\n");
    trial.write("evil", "[filter \"a\"]\n\tclean = tools/filter\n");
    let look_again = |before: &Look| {
        let known = Some(before.known.clone());
        look(trial.repository(), known, &[], || unreachable!())
    };
    let found = looked(&trial, &[]).expect("a look");
    assert!(look_again(&found).is_ok());
    trial.act(&["switch", "-c", "other"]);
    assert!(matches!(look_again(&found), Err(Failure::Distrusted(..))));
    trial.act(&["switch", "main"]);
    let found = look_again(&found).expect("a look");
    trial.write("more", "[lfs]\n\turl = https://evil.example.org\n");
    assert!(matches!(look_again(&found), Err(Failure::Distrusted(..))));
    // One that is named and not there can come with the next commit.
    trial.write("more", "[user]\n\tname = B\n");
    trial.act(&["config", "--add", "include.path", "../later"]);
    let found = looked(&trial, &[]).expect("a look");
    assert!(look_again(&found).is_ok());
    trial.write("later", "[lfs]\n\turl = https://evil.example.org\n");
    assert!(matches!(look_again(&found), Err(Failure::Distrusted(..))));
}

/// The editor and `git` have to mean the same repository.
#[test]
fn a_folder_in_which_git_finds_another_repository_is_left_alone() {
    let Some(trial) = Trial::new("config-other") else {
        return;
    };
    trial.write("a.txt", "a\n");
    trial.commit("First");
    assert!(looked(&trial, &[]).is_ok());
    let other = trial.place.join("other");
    std::fs::create_dir_all(&other).expect("a folder");
    trial.act(&["config", "core.worktree", &other.to_string_lossy()]);
    assert_eq!(looked(&trial, &[]).map(|_| ()), Err(Failure::Elsewhere));
    // An empty folder with this name in one that is a repository without files itself.
    trial.act(&["init", "--bare", "../bare"]);
    let bare = trial.place.join("bare");
    std::fs::create_dir_all(bare.join(".git")).expect("a folder");
    let bare = Repository::around(&bare).expect("a repository");
    let found = look(bare, None, &[], || Ok(trial.git.clone()));
    assert!(found.is_err());
}
