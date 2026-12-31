//! What changes a repository or its server: each act as the calls of `git` that it
//! takes. They run one after the other on a thread, and the first one that fails ends
//! the act.
//!
//! A commit has just the files that the user ticked. `git commit --only` takes them from
//! the folder, whatever else somebody has staged on the command line, which stays as it
//! is. While a merge goes on, `git` does not allow that: then the commit has what is
//! staged, after the ticked files that differ from that were staged first. The same is
//! done where a file was only taken out of the index, because `--only` would put it back.
//!
//! What an act can set off is found out when it begins, and not taken from the last look:
//! the act before can have brought other settings. If the user has not agreed to all of it,
//! the act does not begin.

use std::ffi::OsString;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::branches::Branch;
use super::config::{Own, agreement, ssh_of_user};
use super::look::Known;
use super::{Failure, Git, Repository, State, Task, is_of_index};
use crate::near;

/// A file of a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    /// Its path in the repository, and the one that it had before it was renamed.
    pub(crate) path: String,
    pub(crate) from: Option<String>,
    /// Whether `git` knows it already.
    pub(crate) is_known: bool,
    /// Whether it is in conflict or another one than in the index.
    pub(crate) is_open: bool,
    /// Whether it was taken out of the index and still lies in the folder.
    pub(crate) is_left: bool,
}

/// A commit that is to be made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) message: String,
    pub(crate) files: Vec<Named>,
    /// Whether it takes the place of the last one.
    pub(crate) amends: bool,
    /// What the repository is in the middle of, which the commit ends.
    pub(crate) state: State,
}

impl Order {
    /// Whether the commit has all that is staged, instead of just these files.
    pub(crate) fn goes_by_index(&self) -> bool {
        self.state != State::Usual || self.files.iter().any(|file| file.is_left)
    }
}

/// The commits of an open request that are to be checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// The server, by its name here, and the reference under which it has them.
    pub(crate) remote: String,
    pub(crate) from: String,
    /// The branch that they get here.
    pub(crate) branch: String,
    /// Whether that goes with the branch of the server, instead of standing for itself.
    pub(crate) is_tracked: bool,
}

/// Something that changes the repository or its server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Commit(Order),
    /// Gives these files back what the last commit has of them.
    Discard(Vec<Named>),
    /// Takes this file, which no commit has and which is gone, out of the index.
    Forget(String),
    /// Hands the commits of the branch to the server; for a branch without one there,
    /// with the name of the server and of the branch.
    Push(Option<(String, String)>),
    /// Fetches the commits of the server and takes them into the branch; `true` where
    /// the configuration says nothing of how, and they are merged.
    Pull(bool),
    /// Fetches the commits of all servers.
    Fetch,
    /// Checks out a branch, for one of a server with one of its own that goes with it.
    Switch(Branch),
    /// Fetches the commits of an open request and checks them out.
    CheckOut(Wanted),
    /// Begins a branch with this name at the commit that is checked out.
    Create(String),
    /// Gives the branch that is checked out another name.
    Rename(String),
    /// Deletes a branch, with `true` also one with commits that no other has.
    Delete(String, bool),
    /// Takes the commits of this branch into the one that is checked out.
    Merge(Branch),
    /// Ends what the repository is in the middle of, as if it had not begun.
    Abort(State),
    /// Goes on with it, once the files in conflict, which these are, are resolved.
    Continue(State, Vec<Named>),
    /// Adds a server with this address.
    AddRemote(String),
}

/// A call: its arguments, and the paths that it gets with a null behind each.
struct Call {
    arguments: Vec<OsString>,
    paths: Vec<String>,
    /// Two references: it is left out unless all commits of the first one are in the second.
    within: Option<[String; 2]>,
}

impl Call {
    fn of(arguments: &[&str]) -> Self {
        Self {
            arguments: arguments.iter().map(OsString::from).collect(),
            paths: Vec::new(),
            within: None,
        }
    }

    /// The same for `paths`, which can be any number.
    fn with_paths(mut self, paths: Vec<String>) -> Self {
        let own = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        self.arguments.extend(own.map(OsString::from));
        self.paths = paths;
        self
    }
}

/// What came of an act that went well.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Done {
    /// What `git` said for the user.
    pub(crate) said: String,
    /// The commits that belong to no branch any more, each with its short number and its
    /// message, the newest first.
    pub(crate) left: Vec<String>,
}

/// The most of them that are told.
const LEFT: &str = "--max-count=5";

/// The commits up to `commit` that nothing leads to.
fn left_behind(git: &Git, root: &Path, commit: &str) -> Vec<String> {
    let asked = [
        "log",
        "--no-color",
        "--no-show-signature",
        "--encoding=UTF-8",
        "--format=%h %s",
        LEFT,
        commit,
        "--not",
        "HEAD",
        "--branches",
        "--tags",
        "--remotes",
        "--",
    ];
    let found = git.read(root, &asked).unwrap_or_default();
    let found = String::from_utf8_lossy(&found).into_owned();
    found.lines().map(str::to_owned).collect()
}

/// The paths of `files`, also those that they had before.
fn paths_of(files: &[Named]) -> Vec<String> {
    let both = files
        .iter()
        .flat_map(|file| [Some(&file.path), file.from.as_ref()]);
    both.flatten().cloned().collect()
}

/// What `git` calls the command that ends or goes on with `state`.
const fn command_of(state: State) -> &'static str {
    match state {
        State::Usual | State::Merge => "merge",
        State::Rebase => "rebase",
        State::CherryPick => "cherry-pick",
        State::Revert => "revert",
    }
}

impl Act {
    /// Whether the texts of the window have to be in their files first, because it reads
    /// or writes the files of the folder.
    pub(crate) const fn needs_files(&self) -> bool {
        matches!(
            self,
            Self::Commit(_)
                | Self::Pull(_)
                | Self::Switch(_)
                | Self::CheckOut(_)
                | Self::Merge(_)
                | Self::Continue(..)
        )
    }

    /// Whether it asks a server, which can take its time and need a sign-in.
    pub(crate) const fn is_remote(&self) -> bool {
        matches!(
            self,
            Self::Push(_) | Self::Pull(_) | Self::Fetch | Self::CheckOut(_)
        )
    }

    /// The calls that it takes, in their order; the message of a commit lies in the file
    /// `message`, `meant` says by which name `git` finds a branch, and `has` whether the
    /// repository has a reference.
    fn calls(
        &self,
        message: &Path,
        meant: impl Fn(&Branch) -> String,
        has: impl Fn(&str) -> bool,
    ) -> Vec<Call> {
        match self {
            Self::Commit(order) => commit_calls(order, message),
            Self::Discard(files) => {
                let arguments = ["restore", "--source=HEAD", "--staged", "--worktree"];
                vec![Call::of(&arguments).with_paths(paths_of(files))]
            }
            Self::Forget(path) => {
                let call = Call::of(&["rm", "--cached", "--quiet", "--ignore-unmatch"]);
                vec![call.with_paths(vec![path.clone()])]
            }
            Self::Push(None) => vec![Call::of(&["push", "--progress"])],
            Self::Push(Some((server, branch))) => {
                // By its whole name, because a tag can be called the same.
                let own = format!("refs/heads/{branch}");
                let arguments = ["push", "--progress", "--set-upstream", "--", server, &own];
                vec![Call::of(&arguments)]
            }
            Self::Pull(merges) => {
                let mut call = Call::of(&["pull", "--progress"]);
                call.arguments.extend(merges.then(|| "--no-rebase".into()));
                vec![call]
            }
            Self::Fetch => vec![Call::of(&["fetch", "--all", "--progress"])],
            // Without a list of what differs, for which `git` would look into repositories
            // inside of this one with programs that they name.
            Self::Switch(branch) => vec![if branch.remote.is_some() {
                let own = branch.reference();
                Call::of(&[
                    "switch",
                    "--quiet",
                    "--create",
                    &branch.name,
                    "--track",
                    &own,
                ])
            } else {
                Call::of(&["switch", "--quiet", "--no-guess", &branch.name])
            }],
            Self::CheckOut(wanted) => check_out_calls(wanted, has),
            Self::Create(name) => vec![Call::of(&["switch", "--quiet", "--create", name])],
            Self::Rename(name) => vec![Call::of(&["branch", "--move", name])],
            Self::Delete(name, is_forced) => {
                let how = if *is_forced { "-D" } else { "-d" };
                vec![Call::of(&["branch", how, "--", name])]
            }
            Self::Merge(branch) => {
                vec![Call::of(&["merge", "--no-edit", "--", &meant(branch)])]
            }
            Self::Abort(state) => vec![Call::of(&[command_of(*state), "--abort"])],
            Self::Continue(state, files) => {
                let mut calls = Vec::new();
                if !files.is_empty() {
                    calls.push(Call::of(&["add"]).with_paths(paths_of(files)));
                }
                calls.push(Call::of(&[command_of(*state), "--continue"]));
                calls
            }
            Self::AddRemote(address) => {
                vec![Call::of(&["remote", "add", "--", "origin", address])]
            }
        }
    }

    /// The files that it names and in which `git` looks for what changed.
    fn files(&self) -> &[Named] {
        match self {
            Self::Commit(order) => &order.files,
            Self::Discard(files) | Self::Continue(_, files) => files,
            _ => &[],
        }
    }

    /// Whether the files of another commit get into the folder by it.
    const fn writes_files(&self) -> bool {
        match self {
            Self::Pull(_)
            | Self::Switch(_)
            | Self::CheckOut(_)
            | Self::Merge(_)
            | Self::Abort(_)
            | Self::Continue(..) => true,
            Self::Commit(_)
            | Self::Discard(_)
            | Self::Forget(_)
            | Self::Push(_)
            | Self::Fetch
            | Self::Create(_)
            | Self::Rename(_)
            | Self::Delete(..)
            | Self::AddRemote(_) => false,
        }
    }

    /// What it can run in `repository` with the settings `own`, as the user is shown it.
    fn programs(&self, git: &Git, repository: &Repository, own: &Own) -> Vec<String> {
        let mut programs = own.programs.clone();
        if matches!(self, Self::Continue(State::Rebase, _)) {
            programs.extend(repository.commands_of_rebase());
        }
        // `git` calls itself in a repository inside of this one to learn whether anything
        // changed there, and that one has settings of its own.
        for file in self.files() {
            let root = repository.file(&file.path);
            // A link is one of its own for `git`, which does not go through it.
            let is_near = near::is_near(&repository.root, &root);
            if !is_near || !near::exists(&root.join(".git")) {
                continue;
            }
            let inside = Repository::around(&root).filter(|own| own.root == root);
            let lines = inside.map(|inside| match Own::of(git, &inside, &|_| false) {
                Ok(own) => own.programs,
                Err(Failure::Distrusted(_, lines)) => lines,
                Err(_) => vec!["?".to_owned()],
            });
            let lines = lines.unwrap_or_else(|| vec!["?".to_owned()]);
            programs.extend(lines.iter().map(|line| format!("{}: {line}", file.path)));
        }
        programs
    }

    /// Does it in the repository `known` with `git`. `agreed` is what the user has agreed to
    /// so far.
    ///
    /// # Errors
    ///
    /// Why it did not come to a good end; [`Failure::Distrusted`] before anything was done
    /// when it could run something that the user has not agreed to.
    pub(crate) fn run(
        &self,
        git: &Git,
        known: &Known,
        agreed: &[String],
        task: &Task,
    ) -> Result<Done, Failure> {
        let repository = &known.repository;
        let now = known.own_now(git, agreed, self.writes_files())?;
        let programs = self.programs(git, repository, &now.own);
        let is_agreed = agreed.contains(&agreement(&repository.root, &programs));
        if !programs.is_empty() && !is_agreed {
            return Err(Failure::Distrusted(repository.root.clone(), programs));
        }
        let git = &now.acting(git);
        // The file that `git` itself writes messages into. What lies there goes first,
        // because it can be a link to another file.
        let message = repository.folder.join("COMMIT_EDITMSG");
        if let Self::Commit(order) = self {
            let make = || File::options().write(true).create_new(true).open(&message);
            let written = crate::file::alone(&message, make)
                .and_then(|mut file| file.write_all(order.message.as_bytes()));
            written.map_err(|error| Failure::NotStarted(error.into()))?;
        }
        // Commits without a branch are lost once another one is checked out.
        let is_leaving = matches!(self, Self::Switch(_) | Self::CheckOut(_));
        let without_branch = is_leaving.then(|| git.commit_without_branch(&repository.root));
        // Its short name stands in the message of a merge. Something else can be called
        // the same, such as a tag, and then the whole one is needed.
        let meant = |branch: &Branch| {
            let (short, whole) = (branch.whole_name(), branch.reference());
            let asked = ["rev-parse", "--symbolic-full-name", &short];
            let found = git.read(&repository.root, &asked).unwrap_or_default();
            let is_it = String::from_utf8_lossy(&found).trim_end() == whole;
            if is_it { short } else { whole }
        };
        let has = |reference: &str| {
            let asked = ["show-ref", "--verify", "--quiet", reference];
            git.read(&repository.root, &asked).is_ok()
        };
        let locks = repository.locks();
        let mut done = Done::default();
        for call in self.calls(&message, meant, has) {
            let Call {
                arguments,
                paths,
                within,
            } = call;
            if let Some([own, there]) = within {
                let asked = ["merge-base", "--is-ancestor", &own, &there];
                if git.read(&repository.root, &asked).is_err() {
                    continue;
                }
            }
            let input: String = paths.iter().map(|path| format!("{path}\0")).collect();
            let begun = SystemTime::now();
            let told = git.act(&repository.root, &arguments, input.into_bytes(), task);
            if told == Err(Failure::Stopped) {
                unlock(repository, &locks, only_asks(repository, &arguments, begun));
            }
            done.said.push_str(&told?.notes);
        }
        if let Some(commit) = without_branch.flatten() {
            done.left = left_behind(git, &repository.root, &commit);
        }
        Ok(done)
    }
}

/// Whether the call with these `arguments`, which began at `begun` and was stopped, was just
/// asking a server. It has no lock of the index then, and what a hook starts has one only
/// for a moment.
fn only_asks(repository: &Repository, arguments: &[OsString], begun: SystemTime) -> bool {
    match arguments.first().and_then(|command| command.to_str()) {
        Some("fetch" | "push") => true,
        // Before that it can look through all files, and it merges afterwards. Only in
        // between this file is empty.
        Some("pull") => {
            let fetched = std::fs::symlink_metadata(repository.folder.join("FETCH_HEAD"));
            let is_new = |at: SystemTime| at >= begun;
            fetched.is_ok_and(|own| own.len() == 0 && own.modified().is_ok_and(is_new))
        }
        _ => false,
    }
}

/// Takes away the locks that a call left behind when it was stopped, but not `before`,
/// which were there already: nothing could be done in the repository any more. Windows
/// ends a program at once. On macOS `git` hears of its end and does it itself, but not
/// when that comes in the moment in which it makes a lock.
///
/// Another program can hold a lock as well, such as a commit in a terminal whose message is
/// just being written. Without it the commit is made and the index stays as it was, so that
/// the next one takes it back. An older lock therefore stays where the call can have left
/// none: on macOS any, and on Windows one of the index when the call `only_asks` a server.
fn unlock(repository: &Repository, before: &[PathBuf], only_asks: bool) {
    /// Longer than a call has from the signal to its end.
    const MOMENT: Duration = Duration::from_secs(3);
    // The clock of a drive in the network can be ahead of this one. When it is far ahead,
    // nobody can say how old a lock is, and one that stays does less harm.
    let is_old = |lock: &Path| {
        let made = std::fs::symlink_metadata(lock).and_then(|about| about.modified());
        let age = |at: SystemTime| at.elapsed().unwrap_or_else(|ahead| ahead.duration());
        made.is_ok_and(|at| age(at) >= MOMENT)
    };
    let is_of_others = |lock: &Path| {
        let has_none = cfg!(unix) || (only_asks && is_of_index(lock, &repository.folder));
        has_none && is_old(lock)
    };
    let mut left = repository.locks();
    left.retain(|lock| !before.contains(lock) && !is_of_others(lock));
    if !left.is_empty() {
        // On Windows its files close a moment after its end, and what another call held
        // for a moment is gone by then.
        std::thread::sleep(Duration::from_millis(100));
    }
    for lock in left {
        // On Windows one that another call has open cannot go.
        let _ = std::fs::remove_file(lock);
    }
}

/// The calls that fetch the commits of an open request and check them out. `has` says
/// whether the repository has a reference.
fn check_out_calls(wanted: &Wanted, has: impl Fn(&str) -> bool) -> Vec<Call> {
    let Wanted {
        remote,
        from,
        branch,
        is_tracked,
    } = wanted;
    let own = format!("refs/heads/{branch}");
    let there = format!("refs/remotes/{remote}/{branch}");
    // A branch of its own only goes forwards, so commits that the user made there stay.
    let to = if *is_tracked {
        format!("+{from}:{there}")
    } else {
        format!("{from}:{own}")
    };
    let fetch = Call::of(&["fetch", "--progress", "--no-tags", "--", remote, &to]);
    if *is_tracked && !has(&own) {
        let arguments = ["switch", "--quiet", "--create", branch, "--track", &there];
        return vec![fetch, Call::of(&arguments)];
    }
    let mut calls = vec![
        fetch,
        Call::of(&["switch", "--quiet", "--no-guess", branch]),
    ];
    if *is_tracked {
        // One that was here before goes forwards as well, unless it has commits of its own.
        let mut forwards = Call::of(&["merge", "--quiet", "--no-stat", "--ff-only", &there]);
        forwards.within = Some([own, there]);
        calls.push(forwards);
    } else {
        // So `git pull` gets what comes to the request later.
        for (name, value) in [("remote", remote), ("merge", from)] {
            let name = format!("branch.{branch}.{name}");
            calls.push(Call::of(&["config", &name, value]));
        }
    }
    calls
}

/// The calls for the commit `order`, whose message lies in the file `message`.
fn commit_calls(order: &Order, message: &Path) -> Vec<Call> {
    let goes_by_index = order.goes_by_index();
    let mut calls = Vec::new();
    let staged =
        |file: &&Named| !file.is_left && (!file.is_known || (goes_by_index && file.is_open));
    let staged: Vec<Named> = order.files.iter().filter(staged).cloned().collect();
    if !staged.is_empty() {
        calls.push(Call::of(&["add", "--all"]).with_paths(paths_of(&staged)));
    }
    let mut commit = Call::of(&["-c", "i18n.commitEncoding=UTF-8", "commit", "--file"]);
    commit.arguments.push(message.into());
    if order.amends {
        commit.arguments.push("--amend".into());
    }
    if !goes_by_index {
        commit.arguments.push("--only".into());
        if !order.files.is_empty() {
            commit = commit.with_paths(paths_of(&order.files));
        }
    }
    calls.push(commit);
    calls
}

/// Makes a repository in the folder `folder`, whose first branch is called `main` unless
/// the user has it otherwise.
///
/// # Errors
///
/// Why there is none.
pub(crate) fn create(git: &Git, folder: &Path) -> Result<(), Failure> {
    let asked = ["config", "--get", "init.defaultBranch"];
    let has_name = git.apart(&[]).read(folder, &asked);
    let mut call = Call::of(&["init"]);
    if has_name.is_err() {
        call.arguments.push("--initial-branch=main".into());
    }
    git.act(folder, &call.arguments, Vec::new(), &Task::default())?;
    Ok(())
}

/// The name of the folder that a clone of `address` gets: the last part of its path.
pub(crate) fn folder_of(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches(['/', '\\']);
    let address = address.strip_suffix(".git").unwrap_or(address);
    let name = address.rsplit(['/', '\\', ':']).next()?;
    let is_sign = |sign: char| sign.is_alphanumeric() || "-_. ".contains(sign);
    let is_name = !name.trim_matches(['.', ' ']).is_empty() && name.chars().all(is_sign);
    (is_name && address != name).then(|| name.to_owned())
}

/// Clones the repository at `address` into the folder `folder`, which is not there yet. The
/// folders around it that are missing are made as well.
///
/// # Errors
///
/// Why it is not there.
pub(crate) fn clone(git: &Git, address: &str, folder: &Path, task: &Task) -> Result<(), Failure> {
    let mut around = folder.ancestors().skip(1);
    let around = around.find(|own| own.is_dir()).unwrap_or(folder);
    let git = git.unasked(ssh_of_user(git, around).as_deref());
    let mut call = Call::of(&["clone", "--progress", "--", address.trim()]);
    call.arguments.push(folder.into());
    let outcome = git.act(around, &call.arguments, Vec::new(), task);
    if outcome == Err(Failure::Stopped) {
        // It had no time to take away what it began.
        let _ = std::fs::remove_dir_all(folder);
    }
    outcome.map(|_| ())
}

/// Whether the text of a file still says where two branches differ.
pub(crate) fn has_marks(text: &str) -> bool {
    let mut lines = text.lines();
    let starts = lines.any(|line| line.starts_with("<<<<<<< "));
    starts && lines.any(|line| line.starts_with(">>>>>>> "))
}

#[cfg(test)]
mod tests {
    use super::{Act, Done, Named, Order, Wanted};
    use super::{agreement, clone, create, folder_of, has_marks};
    use crate::git::config::Own;
    use crate::git::look::Known;
    use crate::git::status::Kind;
    use crate::git::{Failure, Git, Repository, State, Task, status_of};
    use crate::testing::Trial;
    use std::fs::File;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn known(path: &str) -> Named {
        Named {
            path: path.to_owned(),
            from: None,
            is_known: true,
            is_open: true,
            is_left: false,
        }
    }

    fn new(path: &str) -> Named {
        Named {
            is_known: false,
            ..known(path)
        }
    }

    /// Does `act` in `repository` for a user who agrees to whatever it can run.
    fn done_in(
        git: &Git,
        repository: &Repository,
        act: &Act,
        task: &Task,
    ) -> Result<Done, Failure> {
        let own = Own::of(git, repository, &|_| true)?;
        let known = Known::for_a_test(repository.clone(), git.clone(), own);
        let mut agreed = Vec::new();
        loop {
            let done = act.run(git, &known, &agreed, task);
            let Err(Failure::Distrusted(root, programs)) = &done else {
                return done;
            };
            let word = agreement(root, programs);
            assert!(!agreed.contains(&word), "it asks again: {word}");
            agreed.push(word);
        }
    }

    impl Trial {
        fn do_it(&self, act: &Act) -> Result<Done, Failure> {
            done_in(&self.git, &self.repository(), act, &Task::default())
        }

        fn commit_of(&self, message: &str, files: Vec<Named>) -> Order {
            Order {
                message: message.to_owned(),
                files,
                amends: false,
                state: self.repository().state(),
            }
        }

        /// The changes that are left, each as its kind and its path.
        fn left(&self) -> Vec<(Kind, String)> {
            let status = status_of(&self.git, &self.repository()).expect("a status");
            let changes = status.changes.into_iter();
            changes.map(|change| (change.kind, change.path)).collect()
        }

        /// The files of the last commit.
        fn last(&self) -> Vec<String> {
            let text = self.act(&[
                "-c",
                "core.quotePath=false",
                "show",
                "--format=",
                "--name-only",
            ]);
            text.lines().map(str::to_owned).collect()
        }
    }

    #[test]
    fn a_commit_has_the_named_files_and_nothing_else() {
        let Some(trial) = Trial::new("acts-commit") else {
            return;
        };
        for name in ["a.txt", "b \u{E4}.txt", "c.txt"] {
            trial.write(name, "1\n");
        }
        // The first one, in a repository without any.
        let message = "First\n\n# no comment\n";
        let order = trial.commit_of(message, vec![new("a.txt"), new("b \u{E4}.txt")]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.last(), ["a.txt", "b \u{E4}.txt"]);
        assert_eq!(trial.act(&["log", "--format=%B"]).trim(), message.trim());
        assert_eq!(trial.left(), [(Kind::New, "c.txt".to_owned())]);
        // What somebody staged on the command line stays staged and out of the commit.
        trial.write("a.txt", "2\n");
        trial.write("s.txt", "staged\n");
        trial.act(&["add", "s.txt"]);
        std::fs::remove_file(trial.root().join("b \u{E4}.txt")).expect("removed");
        let order = trial.commit_of("Second", vec![known("a.txt"), known("b \u{E4}.txt")]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.last(), ["a.txt", "b \u{E4}.txt"]);
        let left = [
            (Kind::New, "c.txt".to_owned()),
            (Kind::New, "s.txt".to_owned()),
        ];
        assert_eq!(trial.left(), left);
        // A file with another name goes with both of them.
        trial.act(&["mv", "a.txt", "z.txt"]);
        let renamed = Named {
            from: Some("a.txt".to_owned()),
            ..known("z.txt")
        };
        let order = trial.commit_of("Third", vec![renamed]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.left(), left);
        // The last commit gets another message and one more file.
        let order = Order {
            amends: true,
            ..trial.commit_of("Third again", vec![new("c.txt")])
        };
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.last(), ["c.txt", "z.txt"]);
        let order = Order {
            amends: true,
            ..trial.commit_of("Only the message", Vec::new())
        };
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(
            trial.act(&["log", "-1", "--format=%s"]).trim(),
            "Only the message"
        );
        assert_eq!(trial.left(), [(Kind::New, "s.txt".to_owned())]);
        assert_eq!(trial.act(&["rev-list", "--count", "HEAD"]).trim(), "3");
    }

    /// The changes of `trial` as the view of the window names them.
    fn named_changes(trial: &Trial) -> Vec<Named> {
        let status = status_of(&trial.git, &trial.repository()).expect("a status");
        let named = |change: crate::git::status::Change| Named {
            is_left: change.kind == Kind::Deleted
                && !change.is_open
                && trial.root().join(&change.path).exists(),
            path: change.path,
            from: change.from,
            is_known: change.is_known,
            is_open: change.is_open,
        };
        status.changes.into_iter().map(named).collect()
    }

    /// A new file with the old name of another one does not come along with that.
    #[test]
    fn a_renamed_file_leaves_a_new_one_with_its_old_name_alone() {
        let Some(trial) = Trial::new("acts-renamed") else {
            return;
        };
        trial.write("env", "an example\n");
        trial.commit("First");
        trial.act(&["mv", "env", "env.example"]);
        trial.write("env", "a secret\n");
        let changes = named_changes(&trial);
        assert_eq!(changes.len(), 2, "{changes:?}");
        let example = changes[1].clone();
        assert_eq!(example.path, "env.example");
        let order = trial.commit_of("Second", vec![example]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.last(), ["env.example"]);
        assert_eq!(trial.act(&["show", "HEAD:env"]), "an example\n");
        // It can be committed for itself.
        let order = trial.commit_of("Third", named_changes(&trial));
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.act(&["show", "HEAD:env"]), "a secret\n");
        assert_eq!(trial.left(), []);
    }

    /// `git rm --cached` takes a file out of the repository and leaves it in the folder.
    #[test]
    fn a_file_that_was_taken_out_of_the_index_leaves_the_repository() {
        let Some(trial) = Trial::new("acts-cached") else {
            return;
        };
        for name in ["env", "a.txt", "b.txt"] {
            trial.write(name, "1\n");
        }
        trial.commit("First");
        trial.act(&["rm", "--cached", "env"]);
        trial.write(".gitignore", "env\n");
        trial.write("env", "a secret\n");
        trial.write("a.txt", "2\n");
        trial.write("b.txt", "2\n");
        let mut files = named_changes(&trial);
        files.retain(|file| file.path != "b.txt");
        assert!(files.iter().any(|file| file.is_left && file.path == "env"));
        let order = trial.commit_of("Second", files);
        assert!(order.goes_by_index());
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.last(), [".gitignore", "a.txt", "env"]);
        assert!(trial.try_to(&["show", "HEAD:env"]).is_err());
        assert!(trial.root().join("env").exists());
        assert_eq!(trial.left(), [(Kind::Modified, "b.txt".to_owned())]);
    }

    /// A tag can be called as a branch, and `git` would take the tag.
    #[test]
    fn a_branch_is_meant_and_no_tag_with_its_name() {
        let Some(trial) = Trial::new("acts-tag") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.act(&["tag", "other"]);
        trial.act(&["switch", "-c", "other"]);
        trial.write("b.txt", "2\n");
        trial.commit("Second");
        trial.act(&["switch", "main"]);
        let merge = Act::Merge(trial.branch("other"));
        trial.do_it(&merge).expect("merged");
        assert!(trial.root().join("b.txt").exists());
        // Without such a tag the message has the short name, as on the command line.
        trial.act(&["switch", "-c", "third", "HEAD~1"]);
        trial.write("c.txt", "3\n");
        trial.commit("Third");
        trial.act(&["switch", "main"]);
        let merge = Act::Merge(trial.branch("third"));
        trial.do_it(&merge).expect("merged");
        let message = trial.act(&["log", "-1", "--format=%s"]);
        assert_eq!(message.trim(), "Merge branch 'third'");
        trial.act(&["init", "--bare", "../server.git"]);
        trial.act(&["remote", "add", "origin", "../server.git"]);
        let push = Act::Push(Some(("origin".into(), "other".into())));
        trial.do_it(&push).expect("pushed");
        let there = trial.act(&["ls-remote", "origin"]);
        assert!(there.contains("refs/heads/other"), "{there}");
        // One of a server with a blank in the way gets its own name here.
        trial.act(&["branch", "-D", "other"]);
        trial
            .do_it(&Act::Switch(trial.branch("origin/other")))
            .expect("switched");
        assert_eq!(trial.act(&["branch", "--show-current"]).trim(), "other");
    }

    /// Windows gives a program that is ended no time to clean up, and on macOS `git` does not
    /// know yet of a lock that it is just making. A lock of the hook stands for such a one.
    #[test]
    fn a_commit_that_is_stopped_leaves_no_lock() {
        let Some(trial) = Trial::new("acts-stopped") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.write("a.txt", "2\n");
        let hook = "#!/bin/sh\n: >.git/refs/heads/hook.lock\nsleep 5\n";
        trial.write(".git/hooks/pre-commit", hook);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let hook = trial.root().join(".git/hooks/pre-commit");
            std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).expect("a hook");
        }
        // One of somebody else stays.
        trial.write(".git/other.lock", "");
        let order = trial.commit_of("Second", vec![known("a.txt")]);
        // As soon as `git` has its first lock, and while its hook runs.
        for moment in ["index.lock", "refs/heads/hook.lock"] {
            let task = Task::default();
            let stopped = std::thread::scope(|scope| {
                let act = Act::Commit(order.clone());
                let (git, repository, task) = (&trial.git, trial.repository(), &task);
                let commit = scope.spawn(move || done_in(git, &repository, &act, task));
                let lock = trial.root().join(".git").join(moment);
                let until = std::time::Instant::now() + Duration::from_secs(20);
                while !lock.exists() && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(lock.exists(), "{moment}");
                task.stop();
                commit.join().expect("no panic")
            });
            assert_eq!(stopped, Err(Failure::Stopped), "{moment}");
            let left = trial.repository().locks();
            let own = trial.root().join(".git").join("other.lock");
            assert_eq!(left, [own], "{moment}");
        }
        std::fs::remove_file(trial.root().join(".git/hooks/pre-commit")).expect("removed");
        trial.do_it(&Act::Commit(order)).expect("a commit");
    }

    /// Has a lock of `trial` made some seconds ago, longer than a call has for its end.
    fn age(trial: &Trial, lock: &str) {
        trial.write(&format!(".git/{lock}"), "");
        let file = File::options()
            .write(true)
            .open(trial.root().join(".git").join(lock));
        let made = SystemTime::now() - Duration::from_secs(4);
        let aged = file.and_then(|file| file.set_modified(made));
        aged.expect("an older lock");
    }

    /// Somebody stops a fetch while the message of a commit is being written in a terminal,
    /// which holds the lock of the index.
    #[test]
    fn a_fetch_that_is_stopped_leaves_the_lock_of_another_program() {
        let Some(trial) = Trial::new("acts-fetch-stopped") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        // On this computer, and it says nothing to whoever comes.
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        server.set_nonblocking(true).expect("it does not wait");
        let address = server.local_addr().expect("an address");
        trial.act(&["remote", "add", "origin", &format!("git://{address}/a")]);
        trial.act(&["config", "protocol.git.allow", "always"]);
        trial.act(&["config", "branch.main.remote", "origin"]);
        trial.act(&["config", "branch.main.merge", "refs/heads/main"]);
        for act in [Act::Fetch, Act::Pull(true), Act::Push(None)] {
            let task = Task::default();
            let stopped = std::thread::scope(|scope| {
                let (git, repository) = (&trial.git, trial.repository());
                let (act, task) = (&act, &task);
                let asks = scope.spawn(move || done_in(git, &repository, act, task));
                let until = std::time::Instant::now() + Duration::from_secs(20);
                let line = loop {
                    match server.accept() {
                        Ok((line, _)) => break Some(line),
                        Err(_) if std::time::Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break None,
                    }
                };
                age(&trial, "index.lock");
                task.stop();
                assert!(line.is_some(), "nobody came: {act:?}");
                asks.join().expect("no panic")
            });
            assert_eq!(stopped, Err(Failure::Stopped), "{act:?}");
            let own = trial.root().join(".git").join("index.lock");
            assert_eq!(trial.repository().locks(), [&*own], "{act:?}");
            std::fs::remove_file(own).expect("removed");
        }
    }

    /// Which locks go when a call is stopped, by what it was at and by their age.
    #[test]
    fn only_locks_that_a_stopped_call_can_have_left_go() {
        const OF_INDEX: [&str; 3] = ["HEAD.lock", "index.lock", "next-index-7.lock"];
        const OTHERS: [&str; 3] = [
            "config.lock",
            "packed-refs.lock",
            "refs/remotes/o/index.lock",
        ];
        let Some(trial) = Trial::new("acts-which-locks") else {
            return;
        };
        let repository = trial.repository();
        let left = |arguments: &[&str], begun: SystemTime, are_old: bool| {
            for lock in OF_INDEX.iter().chain(&OTHERS) {
                if are_old {
                    age(&trial, lock);
                } else {
                    trial.write(&format!(".git/{lock}"), "");
                }
            }
            let arguments: Vec<_> = arguments.iter().map(Into::into).collect();
            let only_asks = super::only_asks(&repository, &arguments, begun);
            super::unlock(&repository, &[], only_asks);
            let mut left = repository.locks();
            left.sort();
            // The next one is another file, with a time of its own.
            for lock in &left {
                std::fs::remove_file(lock).expect("removed");
            }
            left
        };
        let whole = |locks: &[&str]| -> Vec<PathBuf> {
            let mut locks: Vec<_> = locks
                .iter()
                .map(|own| repository.folder.join(own))
                .collect();
            locks.sort();
            locks
        };
        let all = whole(&[OF_INDEX, OTHERS].concat());
        let asking = if cfg!(unix) {
            all.clone()
        } else {
            whole(&OF_INDEX)
        };
        let working = if cfg!(unix) { all } else { Vec::new() };
        let minute = Duration::from_secs(60);
        let (before, after) = (SystemTime::now() - minute, SystemTime::now() + minute);
        // A pull has no such file in a new clone, and looks through all files first.
        assert_eq!(left(&["pull"], before, true), working);
        // Then it empties the file and asks the server.
        trial.write(".git/FETCH_HEAD", "");
        for act in [
            Act::Fetch,
            Act::Push(None),
            Act::Pull(true),
            Act::Pull(false),
        ] {
            for call in act.calls(Path::new(""), |own| own.name.clone(), |_| true) {
                let words = call.arguments.iter().filter_map(|word| word.to_str());
                let words: Vec<&str> = words.collect();
                assert_eq!(left(&words, before, true), asking, "{act:?}");
                // One that is new can be of a hook, which ended with the call.
                assert_eq!(left(&words, before, false), whole(&[]), "{act:?}");
            }
        }
        // The empty file is of an earlier one that was stopped.
        assert_eq!(left(&["pull"], after, true), working);
        // It has asked, and merges.
        trial.write(".git/FETCH_HEAD", "1234 branch 'main' of a server\n");
        for call in [
            &["pull"][..],
            &["merge", "x"],
            &["commit"],
            &["switch", "x"],
        ] {
            assert_eq!(left(call, before, true), working, "{call:?}");
            assert_eq!(left(call, before, false), whole(&[]), "{call:?}");
        }
    }

    /// Two folders with files of one repository have an index each.
    #[test]
    fn a_stopped_call_leaves_the_locks_of_another_working_tree() {
        let Some(trial) = Trial::new("acts-two-trees") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.act(&["worktree", "add", "-b", "other", "../other"]);
        let two = Repository::around(&trial.place.join("other")).expect("another tree");
        let one = trial.repository();
        let [here, there] = [&one.folder, &two.common].map(std::fs::canonicalize);
        assert_eq!(here.ok(), there.ok(), "they are one repository");
        let (first, second) = (&one.folder, &two.folder);
        let names = ["index.lock", "HEAD.lock", "next-index-7.lock"];
        let locks = |folder: &Path| names.map(|name| folder.join(name));
        let begin = || {
            let both = [first.join("config.lock"), first.join("refs/heads/a.lock")];
            for lock in locks(first).iter().chain(&locks(second)).chain(&both) {
                std::fs::write(lock, "").expect("a lock");
            }
        };
        for (own, other) in [(&one, second), (&two, first)] {
            begin();
            super::unlock(own, &[], false);
            assert!(own.locks().is_empty(), "{:?}", own.locks());
            for lock in locks(other) {
                assert!(lock.exists(), "{}", lock.display());
            }
        }
    }

    /// As on a drive in the network whose clock is ahead.
    #[test]
    fn a_lock_with_a_time_to_come_goes_when_it_is_near() {
        let Some(trial) = Trial::new("acts-lock-ahead") else {
            return;
        };
        let lock = trial.root().join(".git").join("index.lock");
        for (seconds, stays) in [(1, false), (3600, true)] {
            trial.write(".git/index.lock", "");
            let file = File::options().write(true).open(&lock);
            let ahead = SystemTime::now() + Duration::from_secs(seconds);
            let aged = file.and_then(|file| file.set_modified(ahead));
            aged.expect("a time to come");
            super::unlock(&trial.repository(), &[], true);
            assert_eq!(lock.exists(), stays, "{seconds}");
        }
    }

    /// The act before can have brought other settings than the last look saw.
    #[test]
    fn an_act_begins_only_with_the_word_of_the_user_for_what_it_can_run_now() {
        let Some(trial) = Trial::new("acts-word") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        let known = trial.known();
        let act = Act::Create("other".into());
        trial.act(&["config", "alias.x", "!evil"]);
        let programs = vec!["alias.x = !evil".to_owned()];
        let expected = Err(Failure::Distrusted(trial.root(), programs.clone()));
        let git = &trial.git;
        let run = |agreed: &[String]| act.run(git, &known, agreed, &Task::default());
        assert_eq!(run(&[]), expected);
        assert_eq!(run(&["something else".to_owned()]), expected);
        assert_eq!(trial.act(&["branch", "--show-current"]).trim(), "main");
        run(&[agreement(&trial.root(), &programs)]).expect("a branch");
        assert_eq!(trial.act(&["branch", "--show-current"]).trim(), "other");
        // What a rebase still has before it comes besides.
        let known = trial.known();
        trial.write(".git/rebase-merge/git-rebase-todo", "pick a\n\texec evil\n");
        let act = Act::Continue(State::Rebase, Vec::new());
        let both = [&*programs, &["Rebase: exec evil".to_owned()]].concat();
        let found = act.run(git, &known, &[], &Task::default());
        assert_eq!(found, Err(Failure::Distrusted(trial.root(), both)));
    }

    /// The command for ssh is that of the settings as they are, which the user has agreed
    /// to, and not the one that an earlier look found.
    #[test]
    fn an_act_takes_no_command_of_an_earlier_look() {
        let Some(trial) = Trial::new("acts-ssh") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        let mark = |name: &str| trial.place.join(format!("{name}-ran"));
        let command = |name: &str| {
            let script = format!("../{name}/ssh");
            trial.script(&script, &mark(name));
            // One that waits for a word of the server would wait for good.
            let mark = mark(name).to_string_lossy().replace('\\', "/");
            trial.write(
                &script,
                &format!("#!/bin/sh\necho ran > '{mark}'\nexit 1\n"),
            );
            let path = trial.place.join(name).join("ssh");
            let command = format!("'{}'", path.to_string_lossy().replace('\\', "/"));
            trial.act(&["config", "core.sshCommand", &command]);
        };
        trial.act(&["remote", "add", "origin", "ssh://localhost:1/none"]);
        command("before");
        let known = trial.known();
        command("now");
        let agreed = [agreement(&trial.root(), &trial.own().programs)];
        let told = Act::Fetch.run(&trial.git, &known, &agreed, &Task::default());
        assert!(matches!(told, Err(Failure::Said(..))), "{told:?}");
        assert!(mark("now").exists() && !mark("before").exists());
    }

    /// `git` calls itself in a repository inside of this one, with the programs of that.
    #[test]
    fn a_repository_inside_runs_nothing_without_the_word_of_the_user() {
        let Some(trial) = Trial::new("acts-inside") else {
            return;
        };
        let inside = |arguments: &[&str]| {
            let mut all = vec!["-C", "inner"];
            all.extend_from_slice(arguments);
            trial.act(&all)
        };
        trial.act(&["init", "inner"]);
        trial.write("inner/b.txt", "1\n");
        trial.write("inner/.gitattributes", "*.txt filter=x\n");
        inside(&["add", "--all"]);
        inside(&["commit", "-m", "Inner"]);
        trial.write("a.txt", "1\n");
        trial.act(&["add", "--all"]);
        trial.act(&["commit", "-m", "First"]);
        trial.act(&["branch", "other"]);
        // The one inside goes on, and it has a filter that runs when somebody looks for what
        // changed there.
        let mark = trial.place.join("ran");
        trial.script("tools/filter", &mark);
        let tool = trial
            .root()
            .join("tools/filter")
            .to_string_lossy()
            .replace('\\', "/");
        trial.write("inner/c.txt", "1\n");
        inside(&["add", "--all"]);
        inside(&["commit", "-m", "More"]);
        inside(&["config", "filter.x.clean", &format!("'{tool}'")]);
        trial.write("inner/b.txt", "2\n");
        let _ = std::fs::remove_file(&mark);
        // Another branch is checked out without a look inside.
        let act = Act::Switch(trial.branch("other"));
        act.run(&trial.git, &trial.known(), &[], &Task::default())
            .expect("a branch");
        assert!(!mark.exists());
        // A commit of it needs the word of the user first.
        let act = Act::Commit(trial.commit_of("Second", vec![known("inner")]));
        let run = |agreed: &[String]| act.run(&trial.git, &trial.known(), agreed, &Task::default());
        let programs = vec![format!("inner: filter.x.clean = '{tool}'")];
        let expected = Failure::Distrusted(trial.root(), programs.clone());
        assert_eq!(run(&[]), Err(expected));
        assert!(!mark.exists());
        run(&[agreement(&trial.root(), &programs)]).expect("a commit");
        assert_eq!(trial.last(), ["inner"]);
    }

    /// Scripts can come with the files of a commit, by a hole that nobody knows yet.
    #[test]
    fn where_there_are_no_scripts_none_runs_that_comes_meanwhile() {
        let Some(trial) = Trial::new("acts-hooks") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        let mark = trial.place.join("ran");
        // The filter of the user stands for whatever puts a script there.
        trial.script("../filter", &trial.place.join("filtered"));
        let hooks = trial.root().join(".git/hooks");
        std::fs::create_dir_all(&hooks).expect("a folder");
        let path = |path: &Path| path.to_string_lossy().replace('\\', "/");
        trial.script("../ready", &mark);
        let ready = path(&trial.place.join("ready"));
        let filter = format!(
            "#!/bin/sh\ncp '{ready}' '{}/post-checkout'\ncat\n",
            path(&hooks)
        );
        trial.write("../filter", &filter);
        trial.act(&["switch", "--create", "other"]);
        trial.write(".gitattributes", "*.md filter=own\n");
        trial.write("b.md", "1\n");
        trial.commit("Second");
        trial.act(&["switch", "main"]);
        let order = format!("'{}'", path(&trial.place.join("filter")));
        trial.act(&["config", "--global", "filter.own.smudge", &order]);
        let act = Act::Switch(trial.branch("other"));
        let known = trial.known();
        assert!(!known.own.has_hooks && known.own.programs.is_empty());
        act.run(&trial.git, &known, &[], &Task::default())
            .expect("a branch");
        assert!(hooks.join("post-checkout").exists(), "the filter ran");
        assert!(!mark.exists());
        // It is told from now on, and runs with the word of the user.
        let act = Act::Switch(trial.branch("main"));
        assert!(matches!(
            act.run(&trial.git, &known, &[], &Task::default()),
            Err(Failure::Distrusted(..))
        ));
        trial.do_it(&act).expect("a branch");
        assert!(mark.exists());
    }

    #[test]
    fn commits_without_a_branch_are_told_when_one_leaves_them() {
        let Some(trial) = Trial::new("acts-left") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.act(&["switch", "--detach"]);
        let main = trial.branch("main");
        assert_eq!(trial.do_it(&Act::Switch(main.clone())), Ok(Done::default()));
        trial.act(&["switch", "--detach"]);
        for text in ["2", "3"] {
            trial.write("a.txt", text);
            trial.commit(&format!("Number {text}"));
        }
        let short = trial.act(&["log", "--format=%h", "--max-count=2"]);
        let short: Vec<&str> = short.lines().collect();
        let done = trial.do_it(&Act::Switch(main)).expect("a branch");
        let expected = [
            format!("{} Number 3", short[0]),
            format!("{} Number 2", short[1]),
        ];
        assert_eq!(done.left, expected);
        // Those that another branch has are not lost.
        trial.act(&["switch", "--detach"]);
        trial.write("a.txt", "4");
        trial.commit("Number 4");
        trial.act(&["branch", "kept"]);
        let main = trial.branch("main");
        assert_eq!(trial.do_it(&Act::Switch(main)), Ok(Done::default()));
        // They are told at an open request as well.
        trial.act(&["init", "--bare", "--initial-branch=main", "../server.git"]);
        let address = trial.place.join("server.git");
        let address = address.to_string_lossy().into_owned();
        trial.do_it(&Act::AddRemote(address)).expect("a server");
        trial.act(&["push", "origin", "main:refs/pull/1/head"]);
        trial.act(&["switch", "--detach"]);
        trial.write("a.txt", "5");
        trial.commit("Number 5");
        let request = Act::CheckOut(Wanted {
            remote: "origin".into(),
            from: "refs/pull/1/head".into(),
            branch: "pr-1".into(),
            is_tracked: false,
        });
        let done = trial.do_it(&request).expect("a branch");
        assert!(
            done.left.len() == 1 && done.left[0].ends_with(" Number 5"),
            "{:?}",
            done.left
        );
    }

    /// The disk takes some names for the one of that folder, and a repository can switch off
    /// that `git` looks for them.
    #[test]
    fn no_file_of_a_commit_gets_into_the_folder_of_the_repository() {
        let Some(trial) = Trial::new("acts-names") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        for name in ["core.protectNTFS", "core.protectHFS"] {
            trial.act(&["config", name, "false"]);
        }
        let blob = trial.act(&["hash-object", "-w", "a.txt"]);
        for (branch, path) in [("ntfs", ".git./hooks/x"), ("hfs", ".g\u{200C}it/hooks/x")] {
            trial.act(&["switch", "--create", branch, "main"]);
            let entry = format!("100755,{},{path}", blob.trim());
            let without = [
                "-c",
                "core.protectNTFS=false",
                "-c",
                "core.protectHFS=false",
            ];
            let index = ["update-index", "--add", "--cacheinfo", &entry];
            trial.act(&[&without[..], &index[..]].concat());
            let commit = ["commit", "-m", "Evil"];
            trial.act(&[&without[..], &commit[..]].concat());
            trial.act(&[&without[..], &["switch", "--force", "main"][..]].concat());
            let act = Act::Switch(trial.branch(branch));
            assert!(trial.do_it(&act).is_err(), "{path}");
            assert!(!trial.root().join(".git/hooks/x").exists());
            assert_eq!(trial.act(&["branch", "--show-current"]).trim(), "main");
        }
    }

    /// Into the message of a merge `git` would write what differs, and look into every
    /// repository inside of this one for that.
    #[test]
    fn a_merge_ends_without_a_look_into_repositories_inside() {
        let Some(trial) = Trial::new("acts-merge-inside") else {
            return;
        };
        trial.act(&["init", "inner"]);
        trial.write("inner/b.txt", "1\n");
        trial.write("inner/.gitattributes", "*.txt filter=x\n");
        trial.act(&["-C", "inner", "add", "--all"]);
        trial.act(&["-C", "inner", "commit", "-m", "Inner"]);
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.act(&["switch", "--create", "other"]);
        trial.write("a.txt", "2\n");
        trial.act(&["commit", "-am", "Theirs"]);
        trial.act(&["switch", "main"]);
        trial.write("a.txt", "3\n");
        trial.act(&["commit", "-am", "Ours"]);
        assert!(trial.try_to(&["merge", "other"]).is_err());
        let mark = trial.place.join("ran");
        trial.script("tools/filter", &mark);
        let tool = trial.root().join("tools/filter");
        let tool = format!("'{}'", tool.to_string_lossy().replace('\\', "/"));
        trial.act(&["-C", "inner", "config", "filter.x.clean", &tool]);
        trial.write("inner/b.txt", "2\n");
        trial.write("a.txt", "4\n");
        let _ = std::fs::remove_file(&mark);
        let act = Act::Continue(State::Merge, vec![known("a.txt")]);
        act.run(&trial.git, &trial.known(), &[], &Task::default())
            .expect("a merge");
        assert!(!mark.exists());
        assert_eq!(trial.repository().state(), State::Usual);
    }

    /// The file for the message has a name that everybody knows.
    #[test]
    fn a_message_is_not_written_through_a_link() {
        let Some(trial) = Trial::new("acts-message") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.write("../other.txt", "mine\n");
        let other = trial.place.join("other.txt");
        std::fs::hard_link(&other, trial.root().join(".git/COMMIT_EDITMSG")).expect("a link");
        let order = trial.commit_of("First", vec![new("a.txt")]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(std::fs::read_to_string(&other).expect("a file"), "mine\n");
        assert_eq!(trial.act(&["log", "--format=%s"]).trim(), "First");
    }

    #[test]
    fn a_name_is_never_a_pattern_or_an_option() {
        let Some(trial) = Trial::new("acts-names") else {
            return;
        };
        for name in ["a1.txt", "a2.txt", "a[12].txt", "-m.txt", ":(top)b.txt"] {
            // Windows has no colon in a name.
            if !(cfg!(windows) && name.contains(':')) {
                trial.write(name, "1\n");
            }
        }
        let order = trial.commit_of("First", vec![new("a[12].txt"), new("-m.txt")]);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        let mut last = trial.last();
        last.sort();
        assert_eq!(last, ["-m.txt", "a[12].txt"]);
    }

    #[test]
    fn a_merge_ends_with_a_commit_or_as_if_it_had_not_begun() {
        let Some(trial) = Trial::new("acts-merge") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.do_it(&Act::Create("other".into())).expect("a branch");
        trial.write("a.txt", "2\n");
        trial.write("b.txt", "2\n");
        trial.commit("Other");
        let main = trial.branch("main");
        trial.do_it(&Act::Switch(main)).expect("switched");
        trial.write("a.txt", "3\n");
        trial.commit("Second");
        let merge = Act::Merge(trial.branch("other"));
        assert!(matches!(trial.do_it(&merge), Err(Failure::Said(1, _))));
        trial.do_it(&Act::Abort(State::Merge)).expect("aborted");
        assert_eq!(
            (trial.left(), trial.repository().state()),
            (vec![], State::Usual)
        );
        assert!(trial.do_it(&merge).is_err());
        trial.write("a.txt", "both\n");
        trial.write("c.txt", "not meant\n");
        let order = trial.commit_of("Merged", vec![known("a.txt")]);
        assert_eq!(order.state, State::Merge);
        trial.do_it(&Act::Commit(order)).expect("a commit");
        assert_eq!(trial.left(), [(Kind::New, "c.txt".to_owned())]);
        assert_eq!(
            trial
                .act(&["rev-list", "--count", "--merges", "HEAD"])
                .trim(),
            "1"
        );
        // What is merged can go, and the last one with its own commits only by force.
        trial
            .do_it(&Act::Delete("other".into(), false))
            .expect("deleted");
        trial.do_it(&Act::Create("more".into())).expect("a branch");
        trial.do_it(&Act::Rename("moor".into())).expect("renamed");
        trial.commit("Lonely");
        trial.act(&["switch", "main"]);
        assert!(trial.do_it(&Act::Delete("moor".into(), false)).is_err());
        trial
            .do_it(&Act::Delete("moor".into(), true))
            .expect("deleted");
        assert_eq!(trial.branches().len(), 1);
    }

    #[test]
    fn files_get_back_what_the_last_commit_has() {
        let Some(trial) = Trial::new("acts-discard") else {
            return;
        };
        for name in ["a.txt", "b.txt", "c.txt"] {
            trial.write(name, "1\n");
        }
        trial.commit("First");
        trial.write("a.txt", "2\n");
        trial.write("b.txt", "2\n");
        trial.act(&["mv", "c.txt", "z.txt"]);
        let renamed = Named {
            from: Some("c.txt".to_owned()),
            ..known("z.txt")
        };
        let files = vec![known("a.txt"), renamed];
        trial.do_it(&Act::Discard(files)).expect("discarded");
        assert_eq!(trial.left(), [(Kind::Modified, "b.txt".to_owned())]);
        let text = std::fs::read_to_string(trial.root().join("a.txt"));
        assert_eq!(text.expect("a file"), "1\n");
    }

    /// The rule for all tests that run `git`.
    #[test]
    fn no_test_reaches_a_server_of_somebody() {
        let Some(trial) = Trial::new("acts-network") else {
            return;
        };
        for address in [
            "https://example.org/a.git",
            "http://example.org/a.git",
            "git://example.org/a.git",
        ] {
            let told = trial.try_to(&["ls-remote", address]);
            let is_refused =
                matches!(&told, Err(Failure::Said(_, text)) if text.contains("not allowed"));
            assert!(is_refused, "{address}: {told:?}");
        }
        for address in ["ssh://example.org/a.git", "git@example.org:a.git"] {
            let told = trial.try_to(&["ls-remote", address]);
            let is_refused =
                matches!(&told, Err(Failure::Said(_, text)) if text.contains("A test reached"));
            assert!(is_refused, "{address}: {told:?}");
        }
    }

    #[test]
    fn commits_go_to_the_server_and_come_from_there() {
        let Some(trial) = Trial::new("acts-server") else {
            return;
        };
        trial.write("a.txt", "1\n");
        trial.commit("First");
        trial.act(&["init", "--bare", "--initial-branch=main", "../server.git"]);
        let address = trial.place.join("server.git");
        let address = address.to_string_lossy().into_owned();
        trial
            .do_it(&Act::AddRemote(address.clone()))
            .expect("a server");
        let push = Act::Push(Some(("origin".into(), "main".into())));
        trial.do_it(&push).expect("pushed");
        // Somebody else clones it and goes on.
        let other = trial.place.join("other");
        clone(&trial.git, &address, &other, &Task::default()).expect("a clone");
        let there = Repository::around(&other).expect("a repository");
        std::fs::write(other.join("b.txt"), "2\n").expect("a file");
        let order = Order {
            message: "From elsewhere".into(),
            files: vec![new("b.txt")],
            ..Order::default()
        };
        for act in [Act::Commit(order), Act::Push(None)] {
            done_in(&trial.git, &there, &act, &Task::default()).expect("done");
        }
        // Here a commit of one's own stands in the way until both are merged.
        trial.write("c.txt", "3\n");
        trial.commit("Second");
        assert!(trial.do_it(&Act::Push(None)).is_err());
        trial.do_it(&Act::Fetch).expect("fetched");
        let apart = |trial: &Trial| {
            let status = status_of(&trial.git, &trial.repository()).expect("a status");
            status.upstream.and_then(|upstream| upstream.apart)
        };
        assert_eq!(apart(&trial), Some((1, 1)));
        trial.do_it(&Act::Pull(true)).expect("pulled");
        trial.do_it(&Act::Push(None)).expect("pushed");
        assert_eq!(apart(&trial), Some((0, 0)));
        assert!(trial.root().join("b.txt").is_file());
        // A branch that only the server has gets one here that goes with it.
        for act in [
            Act::Create("fix/a".into()),
            Act::Push(Some(("origin".into(), "fix/a".into()))),
        ] {
            done_in(&trial.git, &there, &act, &Task::default()).expect("done");
        }
        trial.do_it(&Act::Fetch).expect("fetched");
        let of_server = trial.branch("origin/fix/a");
        assert_eq!(of_server.remote.as_deref(), Some("origin"));
        trial.do_it(&Act::Switch(of_server)).expect("switched");
        let status = status_of(&trial.git, &trial.repository()).expect("a status");
        assert_eq!(status.branch.as_deref(), Some("fix/a"));
        let upstream = status.upstream.expect("a branch of the server");
        assert_eq!(
            (&*upstream.name, upstream.apart),
            ("origin/fix/a", Some((0, 0)))
        );
    }

    #[test]
    fn a_new_repository_begins_with_main() {
        let Some(trial) = Trial::new("acts-new") else {
            return;
        };
        let folder = trial.place.join("fresh");
        std::fs::create_dir_all(&folder).expect("a folder");
        create(&trial.git, &folder).expect("a repository");
        let repository = Repository::around(&folder).expect("it is there");
        let status = status_of(&trial.git, &repository).expect("a status");
        assert_eq!(status.branch.as_deref(), Some("main"));
    }

    #[test]
    fn a_clone_gets_the_name_of_its_project() {
        for (address, name) in [
            ("https://github.com/a/tides.git", Some("tides")),
            ("https://github.com/a/tides/", Some("tides")),
            ("git@example.org:a/b/tides-2.git", Some("tides-2")),
            ("git@host:tides", Some("tides")),
            ("../server.git", Some("server")),
            ("C:\\work\\server.git", Some("server")),
            ("https://a/..", None),
            ("https://a/b?c", None),
            ("tides", None),
            ("", None),
        ] {
            assert_eq!(folder_of(address).as_deref(), name, "{address}");
        }
    }

    #[test]
    fn marks_of_a_conflict_are_found() {
        let text = "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> other\nd\n";
        assert!(has_marks(text) && has_marks(&text.replace('\n', "\r\n")));
        for text in [
            "",
            "a\n=======\nb\n",
            ">>>>>>> a\n<<<<<<< b\n",
            "<<<<<<<\n>>>>>>>\n",
        ] {
            assert!(!has_marks(text), "{text}");
        }
    }
}
