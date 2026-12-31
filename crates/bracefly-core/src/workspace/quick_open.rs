//! The files that the box at the top lists. Quick open, Go to File of the
//! JetBrains IDEs, finds a file by parts of its path. The files of the window's
//! folder are gathered in the background without the ignored ones and without
//! `node_modules` and `target`; pressing Go to File again in the box includes
//! them, as in the JetBrains IDEs, and so does Include or Exclude Ignored Files
//! for the window. The files opened recently in the folder come first, the
//! latest first, while what is typed matches their names; then the other files
//! by score, at most 100 in all.
//!
//! Recent Files lists the files opened last in the window without the active
//! one, also those outside the folder, and in a window without a folder those
//! that its first page names after them. Whether the files opened last are
//! still there is looked up in the background, because the answer of a network
//! drive can take seconds.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{self, AtomicUsize};
use std::thread;

use super::{Workspace, label};
use crate::folder_search::workers;
use crate::frame::{Layer, Viewport};
use crate::fuzzy::{Query, Scorer};
use crate::panics;
use crate::spelling::composed;
use crate::ui::{Event, Listing, Platform};
use crate::unicode;

/// The most files the box lists.
pub(super) const MOST: usize = 100;
/// The most files a window remembers as opened recently.
pub(super) const HISTORY: usize = 50;

/// How many files a thread scores before it takes the next ones, so that a
/// slower processor holds up none of the others.
#[cfg(not(test))]
const PIECE: usize = 1024;
/// Few in the tests.
#[cfg(test)]
const PIECE: usize = 16;

/// A file in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    /// The file.
    pub(super) path: PathBuf,
    /// The path as shown and matched: relative to the folder, or whole
    /// outside of it, with `/` between the folders.
    pub(super) shown: String,
    /// The indices of the characters of `shown` that matched.
    positions: Vec<usize>,
}

/// A file opened last, for the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Recent {
    pub(super) path: PathBuf,
    /// The path as shown and matched, as in [`Found`].
    pub(super) shown: String,
    /// Whether the lists have it: at first when it was opened in this
    /// window, then when it is there.
    pub(super) is_listed: bool,
}

/// The files of the window's folder for quick open.
#[derive(Clone, Debug, Default)]
pub(super) struct Gathered {
    /// The number of the last gathering started.
    started: u64,
    /// The files of the last gathering that ended, which stay listed until
    /// the next one ends.
    files: Option<Arc<Vec<String>>>,
    /// Whether the folder has more files than one gathering takes.
    pub(super) is_cut: bool,
    /// Whether the window includes the ignored files.
    pub(super) include_ignored: bool,
}

#[cfg(all(test, windows))]
impl Gathered {
    /// How many files are known.
    pub(super) fn count(&self) -> usize {
        self.files.as_ref().map_or(0, |files| files.len())
    }
}

/// `path` relative to `root` with `/` between the folders, when it lies
/// below it.
pub(super) fn relative(path: &Path, root: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|part| composed(&part.as_os_str().to_string_lossy()).into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The whole `path` with `/` between the folders.
pub(super) fn whole(path: &Path) -> String {
    composed(&path.to_string_lossy()).replace(std::path::MAIN_SEPARATOR, "/")
}

/// The file at the path `shown`, relative to `root` with `/`.
pub(super) fn below(root: &Path, shown: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in shown.split('/') {
        path.push(part);
    }
    path
}

/// Compares two paths without regard to the case of ASCII letters, then
/// with it.
fn compare_paths(left: &str, right: &str) -> Ordering {
    let lower = |character: char| character.to_ascii_lowercase();
    left.chars()
        .map(lower)
        .cmp(right.chars().map(lower))
        .then_with(|| left.cmp(right))
}

/// The best `most` of `files` for `query`, the best first; of equal scores the
/// shorter path comes first. The files of a large folder are shared among
/// several threads, which the window waits for.
fn best<'a>(files: &'a [String], query: &Query, most: usize) -> Vec<&'a str> {
    let order = |left: &(u32, &str), right: &(u32, &str)| {
        (right.0.cmp(&left.0))
            .then_with(|| left.1.len().cmp(&right.1.len()))
            .then_with(|| compare_paths(left.1, right.1))
    };
    let keep_best = |scored: &mut Vec<(u32, &'a str)>| {
        scored.sort_unstable_by(order);
        scored.truncate(most);
    };
    let next = AtomicUsize::new(0);
    let score = || {
        let mut scorer = Scorer::new(query);
        let mut scored: Vec<(u32, &str)> = Vec::new();
        while let index = next.fetch_add(1, atomic::Ordering::Relaxed)
            && let Some(piece) = files.chunks(PIECE).nth(index)
        {
            // Most files are worse than the best ones of the pieces before.
            let worst = scored.get(..most).and_then(<[_]>::last).copied();
            let matches = piece.iter().filter_map(|file| {
                let found = (scorer.score(file)?, file.as_str());
                let is_better = worst.is_none_or(|worst| order(&found, &worst).is_lt());
                is_better.then_some(found)
            });
            scored.extend(matches);
            keep_best(&mut scored);
        }
        scored
    };
    let threads = workers().min(files.len().div_ceil(PIECE));
    let mut scored = thread::scope(|scope| {
        let others: Vec<_> = (1..threads).map(|_| scope.spawn(score)).collect();
        let mut scored = score();
        for other in others {
            scored.extend(other.join().unwrap_or_else(|reason| panics::go_on(reason)));
        }
        scored
    });
    keep_best(&mut scored);
    scored.into_iter().map(|(_, file)| file).collect()
}

/// The listed files among `recent` whose names `typed` matches, at most
/// `most`.
pub(super) fn recent(typed: &str, recent: &[Recent], most: usize) -> Vec<Found> {
    let query = Query::new(typed);
    let mut scorer = Scorer::new(&query);
    recent
        .iter()
        .filter(|file| file.is_listed && query.matches_name(&file.shown))
        .take(most)
        .map(|file| Found {
            path: file.path.clone(),
            shown: file.shown.clone(),
            positions: scorer.positions(&file.shown),
        })
        .collect()
}

impl Workspace {
    /// Include or Exclude Ignored Files: switches the window between the two,
    /// gathers its files again for an open box and searches again in an open
    /// panel.
    pub(super) fn toggle_ignored(&mut self, platform: &mut dyn Platform) -> bool {
        self.gathered.include_ignored = !self.gathered.include_ignored;
        if self.lists_folder() {
            self.gather(platform);
        }
        self.search_folder_again(platform);
        true
    }

    /// Whether the open box lists files of the window's folder.
    fn lists_folder(&self) -> bool {
        self.chooser
            .as_ref()
            .is_some_and(|chooser| chooser.kind.has_folder())
    }

    /// Starts gathering the files of the window's folder in the background.
    pub(super) fn gather(&mut self, platform: &mut dyn Platform) {
        let Some(root) = self.folder().map(Path::to_path_buf) else {
            return;
        };
        self.gathered.started += 1;
        let number = self.gathered.started;
        let include_ignored = self.gathered.include_ignored;
        platform.run_in_background(Box::new(move || {
            let (files, complete) = crate::walk::files(&root, include_ignored, crate::walk::LIMIT);
            Some(Event::Listed(Listing {
                number,
                files: Arc::new(files),
                complete,
            }))
        }));
    }

    /// Forgets the gathered files, for a new folder; a gathering that still
    /// runs is dropped when it ends.
    pub(super) fn forget_files(&mut self) {
        self.gathered.started += 1;
        self.gathered.files = None;
        self.gathered.is_cut = false;
    }

    /// The files of a gathering that ended: kept when it is the latest one,
    /// and listed in an open box.
    pub(super) fn listed(&mut self, listing: &Listing, viewport: &Viewport) -> bool {
        if listing.number != self.gathered.started {
            return false;
        }
        self.gathered.files = Some(Arc::clone(&listing.files));
        self.gathered.is_cut = !listing.complete;
        if !self.lists_folder() {
            return false;
        }
        self.refill_chooser(viewport);
        true
    }

    /// The files opened last, the latest first, without the active tab's
    /// file: relative in the window's folder, with the whole path outside of
    /// it; with `within` only those in the folder, if there is one. The
    /// folders and files of the first page are not listed yet.
    pub(super) fn recent_files(&self, within: bool) -> Vec<Recent> {
        let active = self.active_path();
        let root = self.tree.as_ref().map(|tree| tree.root.as_path());
        let own = self.history.iter().map(|path| (path, true));
        let editor = self.editor.borrow();
        let of_page = editor.recent_paths.iter().filter(|_| root.is_none());
        let mut recent: Vec<Recent> = Vec::new();
        for (path, is_listed) in own.chain(of_page.map(|path| (path, false))) {
            if Some(path) == active.as_ref() || recent.iter().any(|known| known.path == *path) {
                continue;
            }
            let shown = match root.map(|root| relative(path, root)) {
                Some(Some(shown)) => shown,
                Some(None) if within => continue,
                _ => whole(path),
            };
            recent.push(Recent {
                path: path.clone(),
                shown,
                is_listed,
            });
        }
        recent
    }

    /// Looks up in the background which of the files `recent` are there; one
    /// in a tab stays listed whether it is or not.
    pub(super) fn look_up(&self, recent: &[Recent], platform: &mut dyn Platform) {
        let is_open = |file: &&Recent| {
            let own = |tab: &super::Tab| tab.doc().view.path.as_ref() == Some(&file.path);
            self.tabs.iter().any(own)
        };
        let closed = recent.iter().filter(|file| !is_open(file));
        let paths: Vec<PathBuf> = closed.map(|file| file.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        let followed = self.followed.clone();
        platform.run_in_background(Box::new(move || {
            let mut seen = HashSet::new();
            let looked = paths.into_iter().map(|path| {
                let far = followed.far_link(&path, &mut seen);
                let is_there = far.is_none() && path.is_file();
                (path, is_there)
            });
            Some(Event::LookedUp(looked.collect()))
        }));
    }

    /// The files that `typed` finds, at most `most`: those of `recent_files`
    /// whose names match, then the folder's other files by score.
    pub(super) fn files(&self, typed: &str, recent_files: &[Recent], most: usize) -> Vec<Found> {
        let mut rows = recent(typed, recent_files, most);
        let (Some(tree), Some(files)) = (&self.tree, &self.gathered.files) else {
            return rows;
        };
        let query = Query::new(typed);
        let mut scorer = Scorer::new(&query);
        // Those among them that are listed already fill a row each, so that
        // as many are enough.
        for shown in best(files, &query, most) {
            if rows.len() == most {
                break;
            }
            if rows.iter().all(|row| row.shown != shown) {
                rows.push(Found {
                    path: below(&tree.root, shown),
                    positions: scorer.positions(shown),
                    shown: shown.to_owned(),
                });
            }
        }
        rows
    }
}

/// Draws the file name of `found`, then its folders dimmed, with the
/// matched characters marked.
pub(super) fn draw_found(
    found: &Found,
    layer: &mut Layer,
    viewport: &Viewport,
    left: f32,
    baseline: f32,
    right: f32,
) {
    let palette = viewport.palette();
    let (folders, name) = found
        .shown
        .rsplit_once('/')
        .unwrap_or(("", found.shown.as_str()));
    // Each part with the place of its first character, by which the places
    // of the matched ones count.
    let before = found.shown.chars().count() - name.chars().count();
    let mut x = left;
    for (part, mut index, color) in [(name, before, palette.name), (folders, 0, palette.dim)] {
        for cluster in unicode::clusters(part) {
            let characters = index..index + cluster.chars().count();
            index = characters.end;
            let is_matched = found.positions.iter().any(|at| characters.contains(at));
            let color = if is_matched { palette.matched } else { color };
            let next = label::put(
                &mut layer.glyphs,
                &viewport.interface,
                cluster,
                x,
                baseline,
                color,
                right,
            );
            if next <= x {
                return;
            }
            x = next;
        }
        // A cell between the name and its folders.
        x += viewport.interface.cell_width;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{PIECE, Recent, best, compare_paths};
    use crate::fuzzy::{Query, Scorer};
    use crate::testing::Random;
    use crate::ui::{App, Command, Event, Key, Language, Listing};
    use crate::workspace::driven::{Driven, folder, rows_of, window};

    #[test]
    fn the_best_files_are_those_of_a_plain_sort() {
        const PARTS: [&str; 9] = ["a", "b", "A", "ab", "/", "/", "_", ".", "é"];
        let mut random = Random(0x9C_BE57);
        for round in 0..200 {
            // From none to a few more than some pieces have.
            let count = random.below(5) * PIECE + random.below(PIECE);
            let mut files: Vec<String> = (0..count)
                .map(|index| {
                    let length = 1 + random.below(9);
                    let start: String = (0..length).map(|_| random.pick(&PARTS)).collect();
                    format!("{start}{index}")
                })
                .collect();
            files.sort_by_key(|file| file.len() % 7);
            let typed = random.pick(&["", "a", "ab", "b a", "/a", "é", "zz"]);
            let query = Query::new(typed);
            let mut all: Vec<(u32, &str)> = Vec::new();
            for file in &files {
                all.extend(
                    Scorer::new(&query)
                        .score(file)
                        .map(|points| (points, &**file)),
                );
            }
            all.sort_by(|left, right| compare_paths(left.1, right.1));
            all.sort_by_key(|(_, file)| file.len());
            all.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
            let most = random.pick(&[1, 5, 30]);
            let expected: Vec<&str> = all.iter().take(most).map(|(_, file)| *file).collect();
            let found = best(&files, &query, most);
            assert_eq!(found, expected, "{typed:?} in round {round}");
        }
    }

    #[test]
    fn a_file_opened_last_is_listed_once() {
        let files = [("a.txt", "a"), ("ab.txt", "b"), ("abc.txt", "c")];
        let place = folder("quick-once", &files);
        let mut driven = Driven::new(&place);
        driven.run(Command::QuickOpen);
        let recent = [Recent {
            path: place.join("ab.txt"),
            shown: "ab.txt".to_owned(),
            is_listed: true,
        }];
        let shown = |typed: &str, most: usize| -> Vec<String> {
            let files = driven.workspace.files(typed, &recent, most);
            files.into_iter().map(|file| file.shown).collect()
        };
        assert_eq!(shown("", 9), ["ab.txt", "a.txt", "abc.txt"]);
        assert_eq!(shown("", 2), ["ab.txt", "a.txt"]);
        assert_eq!(shown("b", 9), ["ab.txt", "abc.txt"]);
        assert_eq!(shown("c", 9), ["abc.txt"]);
    }

    #[test]
    fn the_box_says_when_the_folder_has_more_files_than_it_finds() {
        assert_eq!(crate::walk::LIMIT, 500_000, "the box names the number");
        let place = folder("quick-cut", &[("a.txt", "a")]);
        let mut driven = Driven::new(&place);
        let list = |driven: &mut Driven, complete: bool| {
            let number = driven.workspace.gathered.started;
            driven.send(&Event::Listed(Listing {
                number,
                files: Arc::new(vec!["a.txt".to_owned()]),
                complete,
            }));
            let frame = driven.workspace.frame(&window());
            rows_of(frame.overlay.glyphs.iter()).swap_remove(0)
        };
        for command in [Command::QuickOpen, Command::SearchEverywhere] {
            driven.run(command);
            driven.typed("a");
            assert_eq!(list(&mut driven, true), "a", "{command:?}");
            assert_eq!(list(&mut driven, false), "a first 500,000 files");
            driven.run(Command::ToggleIgnoredFiles);
            assert_eq!(list(&mut driven, true), "a with ignored files");
            assert_eq!(
                list(&mut driven, false),
                "a first 500,000 files, including ignored ones"
            );
            driven.platform.language = Language::SwissGerman;
            driven.key(Key::Escape);
            driven.key(Key::Escape);
            driven.run(command);
            driven.typed("a");
            assert_eq!(
                list(&mut driven, false),
                "a erste 500 000 Dateien, einschliesslich ignorierter"
            );
            driven.run(Command::ToggleIgnoredFiles);
            assert_eq!(list(&mut driven, false), "a erste 500 000 Dateien");
            driven.platform.language = Language::English;
            driven.key(Key::Escape);
            driven.key(Key::Escape);
        }
        // Nothing is known yet of the files of another folder.
        let other = folder("quick-cut-other", &[("a.txt", "a")]);
        driven.workspace.open_folder(&other);
        driven.platform.held = Some(Vec::new());
        driven.run(Command::QuickOpen);
        driven.typed("a");
        let frame = driven.workspace.frame(&window());
        assert_eq!(rows_of(frame.overlay.glyphs.iter())[0], "a");
    }
}
