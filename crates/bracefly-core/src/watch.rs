//! What the platform layer watches for a window: its folder and the folders of
//! the other open files, the file with the settings, and the folder in which Git
//! keeps the state of the repository. Which changes there count is the same on
//! both systems, so it stands here.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use crate::ignore::{ALWAYS_SKIPPED, HEAVY};
use crate::near::Followed;
use crate::ui::Event;

/// A folder that is watched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    /// The folder.
    pub folder: PathBuf,
    /// What counts in it.
    pub scope: Scope,
    /// The links to other computers that the user has agreed to; `None` for a folder of the
    /// user's own, wherever that lies.
    followed: Option<Followed>,
}

/// What counts in a watched folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everything below it, without the folders that every folder feature skips
    /// and without `node_modules` and `target`.
    Tree,
    /// Its own entries.
    Entries,
    /// Only the entry with this name, the settings file or the folder that it is to
    /// lie in, and the [`OWN_FOLDERS`] beside it, which can come at any time.
    Entry(OsString),
    /// Its own entries, in which the user describes languages or debuggers of
    /// their own.
    Own,
    /// What says in the folder of a repository which commit is checked out, what is
    /// staged, where the branches are and what Git is in the middle of.
    Repository,
}

impl Watch {
    /// The one of `folder`, in which `scope` counts. Nobody goes there by a link to another
    /// computer.
    #[must_use]
    pub fn new(folder: PathBuf, scope: Scope) -> Self {
        let followed = Some(Followed::default());
        Self {
            folder,
            scope,
            followed,
        }
    }

    /// The same, where the user has agreed to those `followed`.
    pub(crate) fn by(self, followed: &Followed) -> Self {
        let followed = Some(followed.clone());
        Self { followed, ..self }
    }

    /// The same for a folder of the user's own, wherever that lies.
    pub(crate) fn of_user(self) -> Self {
        Self {
            followed: None,
            ..self
        }
    }

    /// Whether the folder can be opened: a link can have come into the way since somebody
    /// wanted it watched, which leads to another computer and which nobody has agreed to.
    #[must_use]
    pub fn is_free(&self) -> bool {
        let mut followed = self.followed.iter();
        followed.all(|links| links.reaches(&self.folder))
    }

    /// Whether a change of `relative`, a path from the folder, counts.
    #[must_use]
    pub fn counts(&self, relative: &Path) -> bool {
        match &self.scope {
            Scope::Tree => !is_skipped(relative),
            Scope::Entries | Scope::Own => relative.components().count() <= 1,
            // Both systems find a file whatever the case of its name, and
            // Windows may tell of it by its short name, which has a tilde.
            Scope::Entry(name) => {
                let relative = relative.as_os_str();
                let mut names = OWN_FOLDERS.map(OsStr::new).into_iter().chain([&**name]);
                names.any(|name| relative.eq_ignore_ascii_case(name))
                    || relative.as_encoded_bytes().contains(&b'~')
            }
            Scope::Repository => is_of_repository(relative),
        }
    }

    /// Whether what lies in the folders of the folder counts, too.
    #[must_use]
    pub const fn is_deep(&self) -> bool {
        matches!(self.scope, Scope::Tree | Scope::Repository)
    }

    /// What the window is told once when the watch begins, because something
    /// can have come since the window looked last. The state of a repository is read when
    /// its watch begins.
    #[must_use]
    pub const fn first_event(&self) -> Option<Event> {
        match self.scope {
            Scope::Tree | Scope::Entries => Some(Event::Watched),
            Scope::Entry(_) | Scope::Own => Some(Event::SettingsChanged),
            Scope::Repository => None,
        }
    }

    /// What the window is told of changes that count.
    #[must_use]
    pub const fn event(&self) -> Event {
        match self.scope {
            Scope::Tree | Scope::Entries => Event::FilesChanged,
            Scope::Entry(_) | Scope::Own => Event::SettingsChanged,
            Scope::Repository => Event::RepositoryChanged,
        }
    }
}

/// The folders beside the settings file in which the user describes something of their
/// own: debuggers, tools that format and languages.
pub(crate) const OWN_FOLDERS: [&str; 3] = ["debuggers", "formatters", "languages"];

/// The entries of the folder of a repository that say something of its state: the
/// folder itself has no name.
const STATE: [&str; 11] = [
    "",
    "CHERRY_PICK_HEAD",
    "HEAD",
    "MERGE_HEAD",
    "REVERT_HEAD",
    "config",
    "config.worktree",
    "index",
    "packed-refs",
    "rebase-apply",
    "rebase-merge",
];

/// Whether `relative`, a path from the folder of a repository, says something of its
/// state. The objects do not, of which one call can write thousands, and neither do
/// the locks that every call takes and lets go.
fn is_of_repository(relative: &Path) -> bool {
    let relative = relative.to_string_lossy().replace('\\', "/");
    if relative.ends_with(".lock") {
        return false;
    }
    let (first, rest) = relative.split_once('/').unwrap_or((&relative, ""));
    match first {
        "refs" => true,
        "info" => rest == "exclude",
        // Windows can tell of an entry by its short name.
        _ => rest.is_empty() && (STATE.contains(&first) || first.contains('~')),
    }
}

/// Whether `relative`, a path from a folder, lies in a folder that the watch
/// of a tree skips.
fn is_skipped(relative: &Path) -> bool {
    relative.parent().is_some_and(is_skipped_folder)
}

/// Whether the watch of a tree skips what lies in `folder`, a path from the
/// folder that is watched.
pub(crate) fn is_skipped_folder(folder: &Path) -> bool {
    let mut names = folder.components().filter_map(|component| match component {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    names.any(|name| ALWAYS_SKIPPED.contains(&&*name) || HEAVY.contains(&&*name))
}

#[cfg(test)]
mod tests {
    use super::{Scope, Watch, is_skipped};
    use crate::ui::Event;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_tree_is_watched_without_the_folders_that_are_skipped() {
        assert!(is_skipped(Path::new("node_modules/pkg/index.js")));
        assert!(is_skipped(Path::new("app/target/debug/out.rs")));
        assert!(is_skipped(Path::new(".git/config")));
        assert!(!is_skipped(Path::new("src/main.rs")));
        // The entry itself does not count, only the folders that it lies in.
        assert!(!is_skipped(Path::new("target")));
        assert!(!is_skipped(Path::new("app/node_modules")));
        assert!(!is_skipped(Path::new("")));
    }

    #[test]
    fn each_scope_counts_what_is_its_own() {
        let of = |scope| Watch::new(PathBuf::from("/work"), scope);
        let paths = [
            "",
            "a.txt",
            "SETTINGS.toml",
            "SETTIN~1.TOM",
            "languages",
            "languages/a.toml",
            "src/a.txt",
            "target/a.o",
        ];
        let counted = |watch: &Watch| paths.map(|path| watch.counts(Path::new(path)));
        let (tree, entries) = (of(Scope::Tree), of(Scope::Entries));
        let all = [true; 7];
        assert_eq!(counted(&tree)[..7], all);
        assert!(!counted(&tree)[7]);
        let own = [true, true, true, true, true, false, false, false];
        assert_eq!(counted(&entries), own);
        let entry = of(Scope::Entry("settings.toml".into()));
        let own = [false, false, true, true, true, false, false, false];
        assert_eq!(counted(&entry), own);
        let settings = Event::SettingsChanged;
        for (watch, first, is_deep, event) in [
            (tree, Some(Event::Watched), true, Event::FilesChanged),
            (entries, Some(Event::Watched), false, Event::FilesChanged),
            (entry, Some(settings.clone()), false, settings),
            (of(Scope::Repository), None, true, Event::RepositoryChanged),
        ] {
            assert_eq!(watch.first_event(), first, "{watch:?}");
            assert_eq!(watch.is_deep(), is_deep, "{watch:?}");
            assert_eq!(watch.event(), event, "{watch:?}");
        }
    }

    #[test]
    fn of_a_repository_only_its_state_counts() {
        let watch = Watch::new(PathBuf::from("/work/.git"), Scope::Repository);
        for path in [
            "HEAD",
            "index",
            "packed-refs",
            "MERGE_HEAD",
            "rebase-merge",
            "refs/heads/main",
            "refs\\remotes\\origin\\main",
            "info/exclude",
            "PACKED~1",
        ] {
            assert!(watch.counts(Path::new(path)), "{path}");
        }
        for path in [
            "index.lock",
            "refs/heads/main.lock",
            "objects/4b/825dc642cb6eb9a060e54bf8d69288fbee4904",
            "logs/HEAD",
            "COMMIT_EDITMSG",
            "FETCH_HEAD",
            "ORIG_HEAD",
            "info/refs",
            "rebase-merge/done",
            "hooks/pre-commit",
        ] {
            assert!(!watch.counts(Path::new(path)), "{path}");
        }
    }
}
