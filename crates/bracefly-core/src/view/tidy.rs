//! Tidying a text for its file at a save, where `.editorconfig` or the settings ask for
//! it: the spaces and tabs at the end of every line that changed since the file was
//! opened go, except on a line with a cursor, and the text ends with a line break. All of
//! it belongs to the last step of undo and leaves Redo alone. Nothing else shows of it:
//! the cursors, the window and what is in progress stay where they are in the text.
//!
//! Which lines changed comes from the text as it was read, which shares the
//! chunks with the present one that no edit touched. So a change that was
//! taken back is none, and a line that only moved is the same line.

use std::collections::HashMap;
use std::ops::Range;

use super::TextView;
use super::changes::{LARGEST, partners};
use crate::history::Change;
use crate::replacements::Replacements;
use crate::rope::{Rope, Stretch};

/// Up to this many changes the highlighting takes note of one by one; after
/// more of them it begins at the first one again.
const FEW: usize = 64;

/// A line without its line ending.
fn content(line: &str) -> &str {
    line.strip_suffix('\n')
        .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line))
}

/// How many spaces and tabs the line `content` ends with. Those behind a
/// carriage return stay, because it would become a part of the line ending.
fn loose(content: &str) -> usize {
    let text = content.trim_end_matches([' ', '\t']);
    if text.ends_with('\r') {
        0
    } else {
        content.len() - text.len()
    }
}

/// Which of the lines `new` with blanks at their end the user changed or
/// added, where the text that was read had the lines `old`. As many of the
/// lines that say the same are old ones as there were before; which of them
/// is told by their neighbours.
fn touched(old: &[&str], new: &[&str]) -> Vec<bool> {
    let mut is_touched: Vec<bool> = new.iter().map(|line| loose(line) > 0).collect();
    // How often each line with blanks stood there, as far as no line of the
    // new ones is found to be it.
    let mut left: HashMap<&str, usize> = HashMap::new();
    for line in old.iter().filter(|line| loose(line) > 0) {
        *left.entry(line).or_default() += 1;
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let some_came_in = new.iter().any(|line| {
        left.get(line).is_some_and(|count| {
            let seen = seen.entry(line).or_default();
            *seen += 1;
            *seen > *count
        })
    });
    // Looking at the neighbours takes longest by far, and says something only
    // where a line came in like one that was there.
    if some_came_in {
        for (line, became) in old.iter().zip(partners(old, new)) {
            if let Some(index) = became.filter(|&index| new[index] == *line)
                && let Some(count) = left.get_mut(line)
            {
                *count -= 1;
                is_touched[index] = false;
            }
        }
    }
    for (line, is_touched) in new.iter().zip(&mut is_touched) {
        if *is_touched && let Some(count) = left.get_mut(line).filter(|count| **count > 0) {
            *count -= 1;
            *is_touched = false;
        }
    }
    is_touched
}

/// The lines of `text` that `range` touches, each with its line ending.
fn whole_lines(text: &Rope, range: &Range<usize>) -> Range<usize> {
    let first = text.byte_to_line(range.start);
    let last = text.byte_to_line(range.end);
    text.line_to_byte(first)..text.line_to_byte(last + 1)
}

impl TextView {
    /// Tidies the text for its file; see the module's description. The
    /// cursors that other tabs have in the text are at `elsewhere`. Returns
    /// whether the text changed.
    pub(crate) fn tidy(&mut self, elsewhere: Vec<usize>) -> bool {
        let blanks = if self.properties.trims() {
            let mut cursors = elsewhere;
            cursors.push(self.cursor);
            cursors.extend(self.others.iter().map(|other| other.cursor));
            cursors.sort_unstable();
            self.loose_blanks(&cursors)
        } else {
            Replacements::default()
        };
        let (version, state) = (self.text_version(), self.history.state());
        self.changes.begin_edit();
        let mut changes = Vec::new();
        let places = blanks.changes();
        let is_few = places.len() <= FEW;
        // From the last to the first, so that the places before stay valid.
        for places in places.into_iter().rev() {
            let change = blanks.change(places, &self.text);
            self.make(&change, is_few);
            changes.push(change);
        }
        if let Some(first) = blanks.first().filter(|_| !is_few) {
            self.highlight.forget_from(self.text.byte_to_line(first));
        }
        if self.properties.ends_with_break() && self.lacks_break() {
            // It comes in behind a cursor at the end, and moves nothing.
            let change = Change {
                at: self.text.len_bytes(),
                inserted: self.ending().to_owned(),
                ..Change::default()
            };
            self.make(&change, true);
            changes.push(change);
        }
        if changes.is_empty() {
            return false;
        }
        let moved = |at: usize| blanks.moved(at);
        self.move_places(moved);
        self.history.amend(changes, moved);
        self.rename_state(state);
        if self.tidied.end != version {
            self.tidied.start = version;
        }
        self.tidied.end = self.text_version();
        self.update_modified();
        true
    }

    /// Whether the text is as it was at version `since`, but for what saves
    /// tidied in it.
    pub(crate) fn is_as_of(&self, since: u64) -> bool {
        let now = self.text_version();
        since == now || self.tidied.end == now && self.tidied.contains(&since)
    }

    /// Whether the last line lacks its line ending; an empty text has none.
    fn lacks_break(&self) -> bool {
        let last = self.text.len_bytes().checked_sub(1);
        last.and_then(|last| self.text.byte(last))
            .is_some_and(|byte| byte != b'\n' && byte != b'\r')
    }

    /// Moves along what the view keeps of places in the text: each goes where
    /// `moved` says. The window needs nothing of this, because no line comes
    /// in or goes above it, and what of its first line went stood at the end.
    fn move_places(&mut self, moved: impl Fn(usize) -> usize) {
        let mut current = self.current();
        for cursor in std::iter::once(&mut current).chain(&mut self.others) {
            cursor.cursor = moved(cursor.cursor);
            cursor.anchor = cursor.anchor.map(&moved);
        }
        self.set_current(current);
        self.auto_closers = self.auto_closers.places().map(&moved).collect();
        if let Some(drag) = &mut self.drag {
            (drag.start, drag.end) = (moved(drag.start), moved(drag.end));
        }
        if let Some(gesture) = &mut self.gesture {
            gesture.row = moved(gesture.row);
        }
    }

    /// The spaces and tabs at the end of the lines that changed since the
    /// text was read, except on a line with one of `cursors`, which come in
    /// the order of the text; none when very much changed.
    fn loose_blanks(&self, cursors: &[usize]) -> Replacements {
        let mut blanks = Replacements::default();
        let stretches = self.changed_lines();
        let bytes = |stretch: &Stretch| stretch.old.len() + stretch.new.len();
        if stretches.iter().map(bytes).sum::<usize>() > LARGEST {
            return blanks;
        }
        for stretch in stretches {
            let new = self.text.slice_to_string(stretch.new.clone());
            let mut lines = Vec::new();
            // The blanks that can go, with the numbers of their lines.
            let mut found = Vec::new();
            let mut start = stretch.new.start;
            for line in new.split_inclusive('\n') {
                let content = content(line);
                let (end, loose) = (start + content.len(), loose(content));
                let next = cursors.partition_point(|cursor| *cursor < start);
                let has_cursor = cursors.get(next).is_some_and(|cursor| *cursor <= end);
                if loose > 0 && !has_cursor {
                    found.push((lines.len(), end - loose..end));
                }
                lines.push(content);
                start += line.len();
            }
            if found.is_empty() {
                continue;
            }
            let old = self.original.slice_to_string(stretch.old);
            let old: Vec<&str> = old.split_inclusive('\n').map(content).collect();
            let is_touched = touched(&old, &lines);
            for (line, range) in found {
                if is_touched[line] {
                    blanks.push(range, |_| ());
                }
            }
        }
        blanks
    }

    /// The stretches where the text can differ from the one that was read,
    /// in whole lines of both.
    fn changed_lines(&self) -> Vec<Stretch> {
        let mut lines: Vec<Stretch> = Vec::new();
        for stretch in self.text.stretches_since(&self.original) {
            let old = whole_lines(&self.original, &stretch.old);
            let new = whole_lines(&self.text, &stretch.new);
            match lines.last_mut() {
                // What lies between the two is a part of a line.
                Some(last) if old.start < last.old.end || new.start < last.new.end => {
                    (last.old.end, last.new.end) = (old.end, new.end);
                }
                _ => lines.push(Stretch { old, new }),
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests;
