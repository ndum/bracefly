//! Repositories for tests, with a Git whose configuration is that of the test alone and that
//! reaches no server.

use crate::git::branches::{self, Branch};
use crate::git::config::Own;
use crate::git::look::Known;
use crate::git::{Failure, Git, Repository, Task as GitTask};
use crate::programs::Environment;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{Place, real_starter};
/// The configuration of a user for a test that runs `git`. No test reaches a server of
/// somebody or takes a key of whoever runs it: what a test wants of a server stands on the
/// disk, and it says so itself where that goes over an ssh of its own.
const CONFIGURATION: &str = "[init]
\tdefaultBranch = main
[core]
\tsshCommand = \"echo 'A test reached for the network.' >&2; exit 1; #\"
[protocol \"http\"]
\tallow = never
[protocol \"https\"]
\tallow = never
[protocol \"git\"]
\tallow = never
";

/// The programs of this computer for a test that runs `git`, which finds nothing of the
/// configuration of whoever runs the test. `place` holds a file that stands for it.
pub(crate) fn environment_for_git(place: &Place) -> Environment {
    place.write("git-config", CONFIGURATION);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let endings = std::env::var("PATHEXT").unwrap_or_default();
    let endings = endings.split(';').filter(|ending| !ending.is_empty());
    let config = place.join("git-config").to_string_lossy().into_owned();
    let variables = [
        ("GIT_CONFIG_GLOBAL", &*config),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_AUTHOR_NAME", "A"),
        ("GIT_AUTHOR_EMAIL", "a@example.org"),
        ("GIT_COMMITTER_NAME", "A"),
        ("GIT_COMMITTER_EMAIL", "a@example.org"),
        ("LC_ALL", "C"),
    ];
    Environment {
        variables: variables
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
        path: std::env::split_paths(&path).collect(),
        endings: endings.map(str::to_owned).collect(),
        ..Environment::default()
    }
}

/// A repository in the folder `work` of a place that is made for a test, and the `git`
/// of this computer for it.
pub(crate) struct Trial {
    pub(crate) place: Place,
    pub(crate) git: Git,
}

impl Trial {
    /// `None` where the computer has no `git`, and there is nothing to try.
    pub(crate) fn new(name: &str) -> Option<Self> {
        let place = Place::new(&format!("git-{name}"));
        let environment = environment_for_git(&place);
        let git = Git::of(&environment, real_starter()).ok()?;
        std::fs::create_dir_all(place.join("work")).expect("a folder");
        let trial = Self { place, git };
        trial.act(&["init"]);
        Some(trial)
    }

    /// The folder with its files.
    pub(crate) fn root(&self) -> PathBuf {
        self.place.join("work")
    }

    pub(crate) fn repository(&self) -> Repository {
        Repository::around(&self.root()).expect("a repository")
    }

    /// What the settings say of the repository, for a user who agrees to everything.
    pub(crate) fn own(&self) -> Own {
        Own::of(&self.git, &self.repository(), &|_| true).expect("its settings")
    }

    /// What a look knows of the repository, for the same user.
    pub(crate) fn known(&self) -> Known {
        Known::for_a_test(self.repository(), self.git.clone(), self.own())
    }

    /// Makes a script at `path` in the repository, which leaves the file `mark` where it
    /// ran and hands on what it gets.
    pub(crate) fn script(&self, path: &str, mark: &Path) {
        let mark = mark.to_string_lossy().replace('\\', "/");
        self.write(path, &format!("#!/bin/sh\necho ran > '{mark}'\ncat\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(self.root().join(path), mode).expect("a script");
        }
    }

    /// The branches of the repository and of its servers.
    pub(crate) fn branches(&self) -> Vec<Branch> {
        let all = branches::all(&self.git, &self.repository(), &self.own().remotes);
        all.expect("branches")
    }

    /// The branch with the name `name`, that of its server included.
    pub(crate) fn branch(&self, name: &str) -> Branch {
        let mut all = self.branches().into_iter();
        all.find(|branch| branch.whole_name() == name)
            .unwrap_or_else(|| panic!("no branch {name}"))
    }

    /// Runs `git` with `arguments`; returns what it wrote.
    pub(crate) fn act(&self, arguments: &[&str]) -> String {
        self.try_to(arguments)
            .unwrap_or_else(|failure| panic!("{arguments:?}: {failure:?}"))
    }

    pub(crate) fn try_to(&self, arguments: &[&str]) -> Result<String, Failure> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let task = GitTask::default();
        let told = self.git.act(&self.root(), &arguments, Vec::new(), &task);
        told.map(|told| told.output)
    }

    pub(crate) fn write(&self, path: &str, text: &str) {
        self.place.write(&format!("work/{path}"), text);
    }

    /// Commits everything as it is.
    pub(crate) fn commit(&self, message: &str) {
        self.act(&["add", "--all"]);
        self.act(&["commit", "-m", message]);
    }
}
