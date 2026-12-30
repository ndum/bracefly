//! What a session can reach at the start. A drive that is not connected, a
//! volume that is not mounted or a server that does not answer can be there
//! again the next time: the tabs and the folder that lie there stay in the
//! session, and the window opens without them ([`Unreached`]). What is gone
//! from a drive that is there leaves the session.
//!
//! A server that does not answer takes the system many seconds to give up, so
//! every drive but that of the session itself is asked on a thread of its own,
//! and the start waits half a second for them at the most.

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::session::TabRecord;

/// How long the start waits for the drives of a session.
const PATIENCE: Duration = Duration::from_millis(500);

/// What a window of the session had on a drive that cannot be reached now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Unreached {
    /// The folder of the window, with the open folders of its tree.
    pub(super) folder: Option<PathBuf>,
    pub(super) open_folders: Vec<PathBuf>,
    /// Its tabs, each with the place that it had in the row.
    pub(super) tabs: Vec<(usize, TabRecord)>,
}

/// The drives that a session needs and that did not answer.
#[derive(Debug, Default)]
pub(super) struct Reach {
    missing: Vec<PathBuf>,
}

/// The drive, the share of a server or, on macOS, the volume that `path` lies
/// on.
fn root_of(path: &Path) -> PathBuf {
    let names: Vec<Component> = path.components().collect();
    let is_start = |name: &&Component| matches!(name, Component::Prefix(_) | Component::RootDir);
    let start = names.iter().take_while(is_start).count();
    // macOS mounts every volume but the first in a folder of this name, which
    // comes right after the root. On Windows the root itself comes second.
    let second = names.get(1);
    let is_volume = second.is_some_and(|name| name.as_os_str() == "Volumes");
    let length = if is_volume { 3 } else { start };
    names.iter().take(length).collect()
}

impl Reach {
    /// Asks for the drives of `paths`, of a session that lies at `session`.
    pub(super) fn of<'a>(session: &Path, paths: impl Iterator<Item = &'a Path>) -> Self {
        Self::asking(root_of(session), paths, PATIENCE, Path::is_dir)
    }

    /// The same with `is_there`, which tells whether a drive answers, asked
    /// for up to `patience` about all but `own`.
    fn asking<'a>(
        own: PathBuf,
        paths: impl Iterator<Item = &'a Path>,
        patience: Duration,
        is_there: fn(&Path) -> bool,
    ) -> Self {
        let mut missing: Vec<PathBuf> = Vec::new();
        for path in paths {
            let root = root_of(path);
            if root != own && !missing.contains(&root) {
                missing.push(root);
            }
        }
        let (tell, told) = mpsc::channel();
        for root in missing.clone() {
            let tell = tell.clone();
            thread::spawn(move || {
                let is_there = is_there(&root);
                let _ = tell.send((root, is_there));
            });
        }
        drop(tell);
        let until = Instant::now() + patience;
        while let Ok((root, is_there)) =
            told.recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            missing.retain(|known| !is_there || *known != root);
        }
        Self { missing }
    }

    /// Whether the drive of `path` can be reached.
    pub(super) fn has(&self, path: &Path) -> bool {
        self.missing.is_empty() || !self.missing.contains(&root_of(path))
    }
}

#[cfg(test)]
mod tests {
    use super::{Reach, root_of};
    use crate::ui::{App, Command, Language};
    use crate::workspace::driven::{Driven, folder, started};
    use crate::workspace::session::TabRecord;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// A drive or a volume that is not there.
    fn missing_drive() -> String {
        if cfg!(windows) {
            let mut letters = ('D'..='Z').rev();
            let letter = letters.find(|letter| !Path::new(&format!("{letter}:\\")).exists());
            format!("{}:/", letter.expect("a free letter"))
        } else {
            "/Volumes/bracefly-none/".to_owned()
        }
    }

    /// The next start can have the drive again, so the session keeps what lies
    /// on it, at its place.
    #[test]
    fn what_lies_on_a_missing_drive_stays_in_the_session() {
        let place = folder("reach", &[("a.txt", "a"), ("b.txt", "b")]);
        let drive = missing_drive();
        let path = |name: &str| place.join(name).to_string_lossy().replace('\\', "/");
        let there = [path("a.txt"), path("b.txt"), path("gone.txt")];
        let tab = |path: &str| format!("[[window.tab]]\npath = '{path}'\ncursor = 1\n");
        let session = format!(
            "version = 1\n[[window]]\nfolder = '{drive}work'\nactive = 2\nopen_folders = \
             ['{drive}work/src']\n{}{}{}{}{}",
            tab(&there[0]),
            tab(&format!("{drive}work/c.txt")),
            tab(&there[1]),
            tab(&there[2]),
            tab(&format!("{drive}d.txt")),
        );
        place.write("own/session.toml", &session);
        let file = place.join("own/session.toml");
        let paths = |file: &Path| -> Vec<String> {
            let text = std::fs::read_to_string(file).expect("a session");
            let lines = text.lines().filter(|line| line.starts_with("path"));
            let names = lines.map(|line| line.rsplit(['/', '\\']).next().expect("a name"));
            names
                .map(|name| name.trim_end_matches(['"', '\'']).to_owned())
                .collect()
        };
        let begin = || {
            let mut windows = started(&place, Some(file.clone()), &[], Language::English);
            windows.pop().expect("a window")
        };
        let end = |mut driven: Driven| driven.workspace.closed(&mut driven.platform);
        let driven = begin();
        assert_eq!(driven.row(), ["a.txt", "[b.txt]"]);
        assert!(driven.workspace.tree.is_none());
        assert!(driven.platform.errors.is_empty());
        end(driven);
        // What is gone from a drive that is there leaves it.
        assert_eq!(paths(&file), ["a.txt", "c.txt", "b.txt", "d.txt"]);
        let text = std::fs::read_to_string(&file).expect("a session");
        assert!(text.contains("active = 2\n"), "{text}");
        assert_eq!(text.matches("work").count(), 3, "{text}");
        // Another folder takes the place of the missing one, and whoever
        // closes all tabs means those, too.
        let mut driven = begin();
        driven.workspace.open_folder(&place.0);
        end(driven);
        let text = std::fs::read_to_string(&file).expect("a session");
        assert_eq!(text.matches("work").count(), 1, "{text}");
        // A file whose drive is there again is in the session once.
        let mut driven = begin();
        let missing = driven.workspace.unreached.tabs.len();
        let tab = TabRecord {
            path: place.join("b.txt"),
            ..TabRecord::default()
        };
        driven.workspace.unreached.tabs.push((0, tab));
        driven.run(Command::CloseTab);
        driven.open_path(place.join("b.txt"));
        assert_eq!(driven.workspace.unreached.tabs.len(), missing);
        driven.run(Command::CloseAllTabs);
        end(driven);
        assert_eq!(paths(&file), [""; 0]);
    }

    #[test]
    fn a_path_lies_on_a_drive_a_share_or_a_volume() {
        let root = |path: &str| root_of(Path::new(path));
        assert_eq!(root("/Volumes/Stick/a/b.txt"), Path::new("/Volumes/Stick"));
        assert_eq!(root("/Volumes"), Path::new("/Volumes"));
        assert_eq!(root("/Users/Volumes/a.txt"), Path::new("/"));
        if cfg!(windows) {
            assert_eq!(root(r"D:\work\a.txt"), Path::new(r"D:\"));
            let share = r"\\server\share\work\a.txt";
            assert_eq!(root(share), Path::new(r"\\server\share\"));
        }
    }

    #[test]
    fn only_what_does_not_answer_in_time_is_missing() {
        let paths = [
            "/Volumes/here/a",
            "/Volumes/gone/b",
            "/Volumes/slow/c",
            "/d",
        ];
        let is_there = |root: &Path| {
            assert_ne!(root, Path::new("/"), "the drive of the session answered");
            if root.ends_with("slow") {
                std::thread::sleep(Duration::from_secs(20));
            }
            !root.ends_with("gone")
        };
        let begun = Instant::now();
        let reach = Reach::asking(
            PathBuf::from("/"),
            paths.iter().map(Path::new),
            Duration::from_secs(1),
            is_there,
        );
        assert!(begun.elapsed() < Duration::from_secs(10));
        let there = paths.map(|path| reach.has(Path::new(path)));
        assert_eq!(there, [true, false, false, true]);
        assert!(reach.has(Path::new("/Volumes/here/other")));
    }
}
