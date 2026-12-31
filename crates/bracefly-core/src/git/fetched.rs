//! The commits of an open request, fetched to be looked at. Nothing of the repository
//! changes by it: no branch comes or moves, neither here nor in what is known of the
//! server. Nor does `git` note what it fetched, as it does for `git pull`: one that goes
//! on at the same time, here or in a terminal, would merge the request.

use std::ffi::OsString;

use super::config::agreement;
use super::look::Known;
use super::{Failure, Git, Task};

/// Where the commits of a request lie on the server, and which ones it says these are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// The server, by its name in the repository.
    pub(crate) remote: String,
    /// The reference that the server keeps for the request.
    pub(crate) from: String,
    /// The branch that is to take it over.
    pub(crate) into: String,
    /// The last commit of the request.
    pub(crate) head: String,
    /// The last one of that branch, or the one where the request left it. Empty where the
    /// server says neither.
    pub(crate) base: String,
}

/// What was fetched of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fetched {
    /// Its last commit, and the one where it left the branch that is to take it over.
    pub(crate) head: String,
    pub(crate) base: String,
    /// How many lines came with it and how many went.
    pub(crate) sizes: (usize, usize),
}

/// How many lines came and how many went, in what `diff-tree --numstat -z` says.
fn sizes_in(output: &str) -> (usize, usize) {
    let mut fields = output.split('\0');
    let (mut came, mut gone) = (0, 0);
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        // A file that is no text has a dash in the place of both.
        let mut number = || parts.next().and_then(|part| part.parse::<usize>().ok());
        let (more, less) = (number().unwrap_or(0), number().unwrap_or(0));
        came += more;
        gone += less;
        // Behind an empty path stand the two of a file with another name.
        if parts.next() == Some("") {
            fields.nth(1);
        }
    }
    (came, gone)
}

/// Fetches the commits of the request at `place` into the repository `known` with `git`.
/// `agreed` is what the user has agreed to so far, and `task` can stop it.
///
/// # Errors
///
/// Why they are not there; [`Failure::Distrusted`] before anything was done when `git` could
/// run something that the user has not agreed to.
pub(crate) fn fetch(
    git: &Git,
    known: &Known,
    agreed: &[String],
    place: &Place,
    task: &Task,
) -> Result<Fetched, Failure> {
    let repository = &known.repository;
    let root = &repository.root;
    let now = known.own_now(git, agreed, false)?;
    let programs = &now.own.programs;
    if !programs.is_empty() && !agreed.contains(&agreement(root, programs)) {
        return Err(Failure::Distrusted(root.clone(), programs.clone()));
    }
    let git = &now.acting(git);
    let Place { remote, from, .. } = place;
    let into = format!("refs/heads/{}", place.into);
    let act = |arguments: &[&str]| {
        let quiet = ["-c", "gc.auto=0", "-c", "maintenance.auto=false"];
        let arguments = quiet.iter().chain(arguments).map(OsString::from);
        git.act(root, &arguments.collect::<Vec<_>>(), Vec::new(), task)
    };
    act(&[
        "fetch",
        "--progress",
        "--no-write-fetch-head",
        "--no-tags",
        "--no-recurse-submodules",
        // Not even what is known of the branches of the server changes.
        "--refmap=",
        "--",
        remote,
        from,
        &into,
    ])?;
    let one = |arguments: &[&str]| {
        let told = git.read(root, arguments).ok()?;
        let told = String::from_utf8_lossy(&told).trim().to_owned();
        (!told.is_empty()).then_some(told)
    };
    let commit = |name: &str| {
        let name = (!name.is_empty()).then(|| format!("{name}^{{commit}}"))?;
        one(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &name,
        ])
    };
    // Others can have come in the place of the ones that the server told of.
    let missing = |name: &str| Failure::Said(1, format!("{name}: ?"));
    let head = commit(&place.head).ok_or_else(|| missing(from))?;
    let base = if let Some(base) = commit(&place.base) {
        base
    } else {
        // The server did not say it, so `git` asks for the last commit of the branch.
        let told = act(&["ls-remote", "--", remote, &into])?;
        let mut lines = told.output.lines().filter_map(|line| line.split_once('\t'));
        let id = lines.find_map(|(id, name)| (name == into).then_some(id));
        id.and_then(commit).ok_or_else(|| missing(&into))?
    };
    // Without a common commit, as where only the last ones were cloned, it is held against
    // the branch as that is.
    let base = one(&["merge-base", "--end-of-options", &base, &head]).unwrap_or(base);
    // A clone can lack the texts of files on purpose. This one gets them from the server,
    // for whatever shows them later asks none.
    let sizes = act(&[
        "diff-tree",
        "-r",
        "-z",
        "-M",
        "--numstat",
        "--end-of-options",
        &base,
        &head,
    ])?;
    Ok(Fetched {
        sizes: sizes_in(&sizes.output),
        head,
        base,
    })
}

#[cfg(test)]
mod tests {
    use super::{Fetched, Place, fetch, sizes_in};
    use crate::git::{Failure, Task};
    use crate::testing::Trial;

    /// A repository and its server, which has the request 7 with two commits: one line of
    /// `a.txt` is another one, `b.txt` is new, and the branch `main` went on since.
    fn with_request(test: &str) -> Option<(Trial, Place)> {
        let trial = Trial::new(&format!("fetched-{test}"))?;
        trial.write("a.txt", "1\n2\n3\n");
        trial.commit("First");
        trial.act(&["init", "--bare", "--initial-branch=main", "../server.git"]);
        trial.act(&["remote", "add", "origin", "../server.git"]);
        trial.act(&["push", "origin", "main"]);
        trial.act(&["fetch", "origin"]);
        trial.act(&["switch", "--create", "request"]);
        trial.write("a.txt", "1\ntwo\n3\n");
        trial.commit("Second");
        trial.write("b.txt", "1\n2\n");
        trial.commit("Third");
        trial.act(&["push", "origin", "request:refs/pull/7/head"]);
        // Somebody has all tags come with whatever is fetched.
        trial.act(&["--git-dir=../server.git", "tag", "v1", "refs/pull/7/head"]);
        trial.act(&["config", "remote.origin.tagOpt", "--tags"]);
        trial.act(&["switch", "main"]);
        trial.write("c.txt", "1\n");
        trial.commit("Elsewhere");
        trial.act(&["push", "../server.git", "main"]);
        trial.act(&["reset", "--hard", "HEAD~1"]);
        trial.act(&["branch", "-D", "request"]);
        let there = |name: &str| {
            let id = trial.act(&["--git-dir=../server.git", "rev-parse", name]);
            id.trim().to_owned()
        };
        let place = Place {
            remote: "origin".to_owned(),
            from: "refs/pull/7/head".to_owned(),
            into: "main".to_owned(),
            head: there("refs/pull/7/head"),
            base: there("refs/heads/main"),
        };
        Some((trial, place))
    }

    fn fetched(trial: &Trial, agreed: &[String], place: &Place) -> Result<Fetched, Failure> {
        fetch(&trial.git, &trial.known(), agreed, place, &Task::default())
    }

    #[test]
    fn a_request_is_held_against_where_it_left_the_branch() {
        let Some((trial, place)) = with_request("plain") else {
            return;
        };
        let references = || trial.act(&["for-each-ref"]);
        let before = references();
        // A server that lies on the disk has a configuration of its own.
        let known = trial.known();
        let agreed = [super::agreement(
            &known.repository.root,
            &known.own.programs,
        )];
        let own = fetched(&trial, &agreed, &place).expect("the commits");
        let subject = |id: &str| {
            let subject = trial.act(&["show", "--no-patch", "--format=%s", id]);
            subject.trim().to_owned()
        };
        assert_eq!(
            (&*subject(&own.head), &*subject(&own.base)),
            ("Third", "First")
        );
        assert_eq!(own.sizes, (3, 1));
        // No branch came or moved, not even what is known of the server.
        assert_eq!(references(), before);
        // It is the same where the server says at once where the request left the branch.
        let known = Place {
            base: own.base.clone(),
            ..place.clone()
        };
        assert_eq!(fetched(&trial, &agreed, &known), Ok(own.clone()));
        // And where it says nothing of that, or something that is not there.
        for base in [String::new(), "0".repeat(40)] {
            let unsaid = Place {
                base,
                ..place.clone()
            };
            assert_eq!(fetched(&trial, &agreed, &unsaid), Ok(own.clone()));
        }
        // One that the server does not have says so, and so does a commit that did not come.
        let other = Place {
            from: "refs/pull/8/head".to_owned(),
            ..place.clone()
        };
        let gone = Place {
            head: "1".repeat(40),
            ..place
        };
        for (place, told) in [(&other, "refs/pull/8/head"), (&gone, "refs/pull/7/head: ?")] {
            let failure = fetched(&trial, &agreed, place).expect_err("there is none");
            assert!(
                matches!(&failure, Failure::Said(_, text) if text.contains(told)),
                "{failure:?}"
            );
        }
    }

    /// `git pull` merges what `git` notes of the last fetch. One that goes on while the
    /// commits of a request come must not find these there.
    #[test]
    fn a_pull_does_not_find_the_request() {
        let Some((trial, place)) = with_request("pull") else {
            return;
        };
        trial.act(&["config", "remote.origin.tagOpt", "--no-tags"]);
        let notes = trial.repository().folder.join("FETCH_HEAD");
        let read = || std::fs::read_to_string(&notes).ok();
        let known = trial.known();
        let agreed = [super::agreement(
            &known.repository.root,
            &known.own.programs,
        )];
        // What stands there from a fetch of the user stays, and none comes where there is
        // none.
        trial.act(&["fetch", "origin", "main"]);
        let before = read().expect("the notes");
        fetched(&trial, &agreed, &place).expect("the commits");
        assert_eq!(read(), Some(before));
        std::fs::remove_file(&notes).expect("the notes");
        fetched(&trial, &agreed, &place).expect("the commits");
        assert_eq!(read(), None);
    }

    /// A clone without the texts of files gets those that the comparison needs.
    #[test]
    fn a_clone_that_lacks_files_gets_those_of_the_request() {
        let Some((trial, place)) = with_request("partial") else {
            return;
        };
        for name in ["uploadpack.allowFilter", "uploadpack.allowAnySHA1InWant"] {
            trial.act(&["--git-dir=../server.git", "config", name, "true"]);
        }
        for (name, value) in [
            ("core.repositoryFormatVersion", "1"),
            ("extensions.partialClone", "origin"),
            ("remote.origin.promisor", "true"),
            ("remote.origin.partialCloneFilter", "blob:none"),
        ] {
            trial.act(&["config", name, value]);
        }
        trial.act(&["reflog", "expire", "--expire=all", "--all"]);
        trial.act(&["gc", "--prune=all", "--quiet"]);
        let lacking = trial.act(&[
            "--git-dir=../server.git",
            "rev-parse",
            "refs/pull/7/head:b.txt",
        ]);
        let read = |what: &str| trial.git.read(&trial.root(), &["cat-file", "blob", what]);
        assert!(read(lacking.trim()).is_err());
        let known = trial.known();
        let agreed = [super::agreement(
            &known.repository.root,
            &known.own.programs,
        )];
        let own = fetched(&trial, &agreed, &place).expect("the commits");
        assert_eq!(own.sizes, (3, 1));
        // What reads asks no server, and finds them here.
        assert_eq!(read(lacking.trim()).expect("a file"), b"1\n2\n");
    }

    /// Whoever wrote the configuration of a repository can name programs in it.
    #[test]
    fn nothing_of_the_repository_runs_unasked() {
        let Some((trial, place)) = with_request("trust") else {
            return;
        };
        let mark = trial.place.join("ran");
        let own = mark.to_string_lossy().replace('\\', "/");
        trial.write("own.sh", &format!("echo ran > '{own}'\nexit 1\n"));
        trial.act(&["config", "core.sshCommand", "sh ./own.sh"]);
        trial.act(&["config", "remote.origin.url", "ssh://example.org/a/b.git"]);
        let Err(Failure::Distrusted(root, programs)) = fetched(&trial, &[], &place) else {
            panic!("it was not asked for");
        };
        assert_eq!(root, trial.repository().root);
        assert!(!mark.exists() && !programs.is_empty());
        let agreed = [super::agreement(&root, &programs)];
        let failure = fetched(&trial, &agreed, &place);
        assert!(!matches!(failure, Err(Failure::Distrusted(..))) && mark.exists());
    }

    #[test]
    fn lines_are_counted_by_their_files() {
        for (output, sizes) in [
            ("", (0, 0)),
            ("3\t1\ta.txt\x002\t0\tb c.txt\0", (5, 1)),
            ("-\t-\tlogo.png\x001\t1\ta\0", (1, 1)),
            // The names of a file that moved are no numbers of lines.
            ("1\t0\t\x007\t7\told\x008\t8\tnew\x002\t2\tb\0", (3, 2)),
        ] {
            assert_eq!(sizes_in(output), sizes, "{output:?}");
        }
    }
}
