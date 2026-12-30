//! The results of a folder search as the rows of a list: each file with a
//! heading and its lines with matches below it, and at the end the files that
//! were not searched. The rows are counted and not stored, so that a list of
//! thousands costs no more than its matches. The first row shown is always the
//! heading of the file whose lines follow, so the list never shows a line
//! without its file.
//!
//! A line can be left out of Replace. It stays so when the same search runs
//! again and when the editor changes its file; [`super::excluded`] says how.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use super::Asked;
use super::excluded::Marks;
use crate::folder_search::{self, FileMatches, Line, Portion, Skipped};
use crate::replacements::Replacements;
use crate::scroll::{Extent, Rest};

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// The heading of a file.
    File(usize),
    /// A line with matches: its file and its place among the file's lines.
    Line { file: usize, line: usize },
    /// The heading of the files that were not searched.
    NotSearched,
    /// One of those files.
    Skipped(usize),
}

/// A line to choose again after a search ran again.
#[derive(Clone, Debug)]
struct Kept {
    path: String,
    at: At,
    opened: bool,
    /// Whether Replace went past it at the end of the list.
    ended: bool,
}

/// Which line of a file to choose.
#[derive(Clone, Debug)]
pub(super) enum At {
    /// The one that shows this text, or else any line, nearest to where it
    /// was, in a text that somebody else may have changed.
    Line { number: usize, shown: String },
    /// The one with the first match from this byte of the text on.
    Byte(usize),
    /// The one with the first match after a new text that ends at this byte.
    /// An empty match right there belongs to that text.
    After(usize),
    /// The one after the file.
    Past,
}

impl At {
    /// The place of `line`.
    pub(super) fn line(line: &Line) -> Self {
        Self::Line {
            number: line.number,
            shown: line.shown.clone(),
        }
    }

    /// The line among `lines` and where its matches begin that are still to
    /// be replaced, 0 when all of them are; `None` when it comes after them.
    fn among(&self, lines: &[Line]) -> Option<(usize, usize)> {
        let from = |index: usize, at: usize| {
            let first = lines[index].matches[0].start;
            (index, if at > first { at } else { 0 })
        };
        match *self {
            Self::Line { number, ref shown } => lines
                .iter()
                .enumerate()
                .min_by_key(|(_, line)| (line.shown != *shown, line.number.abs_diff(number)))
                .map(|(index, _)| (index, 0)),
            Self::Byte(at) => {
                let is_before = |line: &Line| line.matches[line.matches.len() - 1].start < at;
                let index = lines.partition_point(is_before);
                (index < lines.len()).then(|| from(index, at))
            }
            Self::After(end) => lines.iter().enumerate().find_map(|(index, line)| {
                let mut matches = line.matches.iter();
                let next = matches
                    .find(|found| found.start > end || found.start == end && !found.is_empty())?;
                Some(from(index, next.start))
            }),
            Self::Past => None,
        }
    }
}

/// The results that the list shows, and the chosen one.
#[derive(Debug, Default)]
pub(super) struct Results {
    /// The search that found them; `None` before the first one.
    pub(super) asked: Option<Rc<Asked>>,
    files: Vec<Arc<FileMatches>>,
    /// The lines of each file that Replace leaves out, by their places among
    /// its lines, in order.
    excluded: Vec<Vec<usize>>,
    /// The lines left out by the paths of their files, which the search may
    /// not have found yet, or does not find any more.
    marks: HashMap<String, Marks>,
    /// The row of the heading of each file.
    starts: Vec<usize>,
    /// The rows of the files with their lines.
    rows: usize,
    /// The number of matches.
    pub(super) matches: usize,
    /// The files that were not searched.
    pub(super) skipped: Vec<Skipped>,
    /// Whether the search stopped at its limit.
    pub(super) more: bool,
    /// The largest line number, which the column of the numbers is wide
    /// enough for.
    pub(super) last_number: usize,
    /// The chosen row, a line with matches, once there is one.
    pub(super) chosen: Option<usize>,
    /// Where the matches of the chosen line begin that are still to be
    /// replaced: those before this byte of the text are in new text that was
    /// joined with the line.
    pub(super) from: usize,
    /// Whether the chosen line was opened.
    pub(super) opened: bool,
    /// Whether Replace went past the last line, so that it starts over at
    /// the top.
    pub(super) ended: bool,
    /// The first row shown.
    pub(super) first: usize,
    /// What the wheel scrolled besides whole rows.
    rest: Rest,
    /// The line to choose again once the search finds it.
    kept: Option<Kept>,
}

impl Results {
    /// The empty list of the search `asked`. The line chosen in `before`
    /// stays chosen and the lines left out stay so when the new search is
    /// the same one run again and still finds them.
    pub(super) fn new(asked: Rc<Asked>, before: &Self) -> Self {
        let mut new = Self {
            asked: Some(asked),
            ..Self::default()
        };
        if before
            .asked
            .as_ref()
            .zip(new.asked.as_ref())
            .is_some_and(|(old, asked)| old.is_like(asked))
        {
            new.kept = before.kept.clone().or_else(|| before.chosen_again());
            new.marks.clone_from(&before.marks);
        }
        new
    }

    /// The chosen line, to be chosen again once the same search has run
    /// again.
    fn chosen_again(&self) -> Option<Kept> {
        let (file, line) = self.line(self.chosen?)?;
        Some(Kept {
            path: file.path.clone(),
            at: match self.from {
                0 => At::line(line),
                from => At::Byte(from),
            },
            opened: self.opened,
            ended: self.ended,
        })
    }

    /// Whether the lines left out of the file `path` are known.
    pub(super) fn leaves_out_in(&self, path: &str) -> bool {
        self.marks.contains_key(path)
    }

    /// The editor put new texts into `places` of the text of the file
    /// `path`, whose lines with matches were `before` and are `after` now:
    /// once the same search has run again, the lines left out are the same
    /// ones.
    pub(super) fn follow(
        &mut self,
        path: &str,
        before: &[Line],
        places: &Replacements,
        after: &[Line],
    ) {
        if let Some(marks) = self.marks.get_mut(path) {
            marks.follow(before, places, after);
        }
    }

    /// Once the same search has run again, the line `at` of the file `path`
    /// is chosen.
    pub(super) fn keep_line(&mut self, path: &str, at: At) {
        self.kept = Some(Kept {
            path: path.to_owned(),
            at,
            opened: false,
            ended: false,
        });
    }

    /// Whether the search stopped at its limit in the file `path`, which has
    /// more matches than the list then.
    pub(super) fn is_cut_in(&self, path: &str) -> bool {
        self.more && self.files.last().is_some_and(|file| file.path == path)
    }

    /// Adds what the search found since the last portion, in a list that
    /// shows `shown` rows.
    pub(super) fn add(&mut self, portion: &Portion, shown: usize) {
        for file in &portion.files {
            self.count(file);
            let marks = self.marks.get_mut(&file.path);
            let excluded = marks.map(|marks| marks.find(&file.lines));
            self.excluded.push(excluded.unwrap_or_default());
            self.files.push(Arc::clone(file));
            self.chosen.get_or_insert(1);
            self.choose_kept(shown);
        }
        self.skipped.extend(portion.skipped.iter().cloned());
        self.more |= portion.more;
        if portion.ended
            && self.rows > 0
            && let Some(kept) = self.kept.take()
        {
            // Neither its file nor one after it has matches any more.
            self.choose(self.rows - 1, shown);
            self.ended = kept.ended || !matches!(kept.at, At::Line { .. });
        }
        if self.ended {
            // There may be a line after it by now.
            self.pass(shown);
        }
    }

    /// Counts the rows and the matches of `file`, the next one of the list.
    fn count(&mut self, file: &FileMatches) {
        self.starts.push(self.rows);
        self.rows += file.lines.len() + 1;
        self.matches += file.count();
        if let Some(line) = file.lines.last() {
            self.last_number = self.last_number.max(line.number);
        }
    }

    /// Chooses the line to choose again when the last file of the list is
    /// its file, or the first line of that file when it comes after it.
    fn choose_kept(&mut self, shown: usize) {
        let last = self.files.len() - 1;
        let Some(kept) = &self.kept else {
            return;
        };
        match folder_search::order(&self.files[last].path, &kept.path) {
            Ordering::Less => {}
            Ordering::Equal => {
                let (at, opened, ended) = (kept.at.clone(), kept.opened, kept.ended);
                if self.choose_at(last, &at, shown) {
                    self.opened = opened;
                    if ended {
                        self.pass(shown);
                    }
                }
            }
            Ordering::Greater => self.choose(self.first_line_of(last), shown),
        }
    }

    /// Chooses the line `at` of the file `file`, or the one after the file
    /// when it has no such line. Returns whether it has.
    fn choose_at(&mut self, file: usize, at: &At, shown: usize) -> bool {
        let first = self.first_line_of(file);
        let lines = &self.files[file].lines;
        if let Some((line, from)) = at.among(lines) {
            self.choose(first + line, shown);
            self.from = from;
            true
        } else {
            self.choose(first + lines.len() - 1, shown);
            self.pass(shown);
            false
        }
    }

    /// Puts `lines` into the place of the lines of the file `file`, which
    /// leaves the list without any; `more` tells whether it has more matches
    /// than fit into the list. When the editor put new texts into `places`
    /// of the text that was listed, the lines left out move along. Then the
    /// line `at` of the file is chosen, or the one after the file, in a list
    /// that shows `shown` rows; at the end of the list Replace starts over.
    pub(super) fn renew(
        &mut self,
        file: usize,
        (lines, more): (Vec<Line>, bool),
        places: Option<&Replacements>,
        at: &At,
        shown: usize,
    ) {
        let old = Arc::clone(&self.files[file]);
        let excluded = self.marks.get_mut(&old.path).map(|marks| {
            if let Some(places) = places {
                marks.follow(&old.lines, places, &lines);
            }
            marks.find(&lines)
        });
        let is_listed = !lines.is_empty();
        if is_listed {
            self.excluded[file] = excluded.unwrap_or_default();
            let path = old.path.clone();
            self.files[file] = Arc::new(FileMatches { path, lines });
        } else {
            self.excluded.remove(file);
            self.files.remove(file);
        }
        self.more |= more;
        self.starts.clear();
        (self.rows, self.matches) = (0, 0);
        let files = std::mem::take(&mut self.files);
        for file in &files {
            self.count(file);
        }
        self.files = files;
        if is_listed {
            self.choose_at(file, at, shown);
        } else if file < self.files.len() {
            self.choose(self.first_line_of(file), shown);
        } else if self.rows > 0 {
            self.choose(self.rows - 1, shown);
            self.ended = true;
        } else {
            self.chosen = None;
        }
        self.scroll(0.0, shown);
    }

    /// Goes on from the chosen line to the next one, in a list that shows
    /// `shown` rows; at its end Replace starts over.
    pub(super) fn pass(&mut self, shown: usize) {
        match self.neighbour(true, 1) {
            Some(next) => self.choose(next, shown),
            None => self.ended = true,
        }
    }

    /// The chosen line: its file and its place among the file's lines.
    pub(super) fn chosen_line(&self) -> Option<(usize, usize)> {
        match self.row(self.chosen?)? {
            Row::Line { file, line } => Some((file, line)),
            _ => None,
        }
    }

    /// Whether Replace leaves out the line `line` of the file `file`.
    pub(super) fn is_excluded(&self, file: usize, line: usize) -> bool {
        self.excluded[file].binary_search(&line).is_ok()
    }

    /// Leaves the line `line` of the file `file` out of Replace, or takes it
    /// in again.
    pub(super) fn toggle_excluded(&mut self, file: usize, line: usize) {
        // What was replaced on the chosen line already is not left out.
        let is_chosen = self.chosen_line() == Some((file, line));
        let from = if is_chosen { self.from } else { 0 };
        let is_excluded = self.is_excluded(file, line);
        let FileMatches { path, lines } = &*self.files[file];
        let marks = self.marks.entry(path.clone()).or_default();
        if is_excluded {
            marks.take_in(lines, line);
        } else {
            marks.leave_out(lines, line, from);
        }
        self.excluded[file] = marks.find(lines);
    }

    /// The files with matches, each with its lines that Replace leaves out.
    pub(super) fn files_with_excluded(
        &self,
    ) -> impl Iterator<Item = (&Arc<FileMatches>, &[usize])> {
        self.files
            .iter()
            .zip(self.excluded.iter().map(Vec::as_slice))
    }

    /// The number of matches that Replace leaves out.
    pub(super) fn excluded_matches(&self) -> usize {
        let matches = |file: &FileMatches, excluded: &[usize]| {
            let counts = excluded.iter().map(|&line| file.lines[line].matches.len());
            counts.sum::<usize>()
        };
        self.files_with_excluded()
            .map(|(file, excluded)| matches(file, excluded))
            .sum()
    }

    /// The number of files with matches.
    pub(super) const fn file_count(&self) -> usize {
        self.files.len()
    }

    /// The number of rows.
    pub(super) const fn len(&self) -> usize {
        let skipped = self.skipped.len();
        self.rows + if skipped == 0 { 0 } else { skipped + 1 }
    }

    /// What the row `index` is.
    pub(super) fn row(&self, index: usize) -> Option<Row> {
        if index >= self.rows {
            return match index - self.rows {
                0 if !self.skipped.is_empty() => Some(Row::NotSearched),
                0 => None,
                below => (below <= self.skipped.len()).then(|| Row::Skipped(below - 1)),
            };
        }
        let file = self.starts.partition_point(|start| *start <= index) - 1;
        Some(match index - self.starts[file] {
            0 => Row::File(file),
            line => Row::Line {
                file,
                line: line - 1,
            },
        })
    }

    /// The heading that belongs to `row`.
    pub(super) const fn heading(row: Row) -> Row {
        match row {
            Row::File(file) | Row::Line { file, .. } => Row::File(file),
            Row::NotSearched | Row::Skipped(_) => Row::NotSearched,
        }
    }

    /// The files with matches.
    #[cfg(test)]
    pub(super) fn files(&self) -> &[Arc<FileMatches>] {
        &self.files
    }

    /// The file `index` with matches.
    pub(super) fn file(&self, index: usize) -> &Arc<FileMatches> {
        &self.files[index]
    }

    /// The row of the first line with matches of the file `index`.
    pub(super) fn first_line_of(&self, index: usize) -> usize {
        self.starts[index] + 1
    }

    /// The line with matches in the row `index`, with its file.
    pub(super) fn line(&self, index: usize) -> Option<(&FileMatches, &Line)> {
        match self.row(index)? {
            Row::Line { file, line } => {
                let file = self.file(file);
                Some((file, &file.lines[line]))
            }
            _ => None,
        }
    }

    /// The row of the next or, `forward` false, the previous line with
    /// matches from the chosen one, `by` rows away or as far as the list
    /// goes; `None` at its end.
    pub(super) fn neighbour(&self, forward: bool, by: usize) -> Option<usize> {
        let chosen = self.chosen?;
        // The first row is a heading and the last one a line, and every
        // heading has a line below it.
        let row = if forward {
            (chosen + by).min(self.rows - 1)
        } else {
            chosen.saturating_sub(by).max(1)
        };
        let row = match self.row(row) {
            Some(Row::File(_)) if forward || by > 1 => row + 1,
            Some(Row::File(_)) => row - 1,
            _ => row,
        };
        (row != chosen).then_some(row)
    }

    /// Chooses the line in the row `index` and brings it into a list that
    /// shows `shown` rows.
    pub(super) fn choose(&mut self, index: usize, shown: usize) {
        self.kept = None;
        (self.from, self.opened, self.ended) = (0, false, false);
        self.chosen = Some(index);
        self.reveal(shown);
    }

    /// Opens the chosen line: a search that still runs does not move the
    /// choice any more, and Next Result goes on from it.
    pub(super) fn open(&mut self, shown: usize) {
        self.kept = None;
        self.opened = true;
        self.reveal(shown);
    }

    /// Scrolls so that the chosen line shows below the heading of its file.
    pub(super) fn reveal(&mut self, shown: usize) {
        let Some(chosen) = self.chosen else {
            return;
        };
        // The first row shown is a heading, unless there is room for one
        // row only.
        let heading = usize::from(shown > 1);
        if chosen < self.first + heading {
            self.first = chosen - heading;
        } else if chosen >= self.first + shown {
            self.first = chosen + 1 - shown.max(1);
        }
    }

    /// Scrolls the list by `rows` while `shown` rows show; returns whether
    /// it moved.
    pub(super) fn scroll(&mut self, rows: f32, shown: usize) -> bool {
        let last = self.len().saturating_sub(shown);
        self.rest.scroll(&mut self.first, rows, last)
    }

    /// Has the row nearest to `place` at the top while `shown` rows show, as
    /// the scroll bar does; returns whether the list moved.
    pub(super) fn go(&mut self, place: f64, shown: usize) -> bool {
        let last = self.len().saturating_sub(shown);
        self.rest.go(&mut self.first, place, last)
    }

    /// How far the list is scrolled; `None` when all of its rows show.
    pub(super) fn extent(&self, shown: usize) -> Option<Extent> {
        Extent::of_rows(self.first, shown, self.len())
    }
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
