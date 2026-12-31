//! The text of a field of the search bar or of the panel of the folder search:
//! one line or several, with a caret and a selection, the keys of a text field
//! and an undo of its own. The lines are separated by line feeds; a new line
//! comes from Ctrl+Shift+Enter or from pasted text. The caret goes over whole
//! grapheme clusters, as in the text of a file.

use std::ops::Range;

use super::fields::Shown;
use crate::access::{Span, Text};
use crate::bindings::Places;
use crate::composition::Composition;
use crate::rope::Rope;
use crate::ui::{Key, Modifiers};
use crate::view::Unit;
use crate::words::CharClass;
use crate::{unicode, words};

/// How many changes of the field undo keeps.
const UNDO_STEPS: usize = 100;

/// The text of the field, its caret and its history.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Input {
    /// The characters, the lines separated by line feeds.
    chars: Vec<char>,
    /// The caret, in characters from the start.
    caret: usize,
    /// The other end of the selection; the caret itself without one.
    anchor: usize,
    /// The texts before the last changes, for undo.
    undo: Vec<Snapshot>,
    /// The texts that undo took back, for redo.
    redo: Vec<Snapshot>,
    /// Whether the last change was typing, which further typing joins.
    typing: bool,
    /// How many changes came after the last replacing with this text;
    /// negative where undo went back behind it.
    since_replacing: i32,
    /// The mark of the key bindings of macOS: the start and the end of what was
    /// selected when it was set.
    mark: Option<(usize, usize)>,
    /// What an input method composes at the caret, while the field is drawn.
    composed: Option<Composition>,
    /// The part of the text that showed last.
    shown: Shown,
}

/// The text and the caret at one moment, for undo and redo.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    chars: Vec<char>,
    caret: usize,
    anchor: usize,
}

impl Input {
    /// A field that begins with `text`, all of it selected, which undo does
    /// not take away.
    pub(super) fn starting_with(text: &str) -> Self {
        let mut input = Self {
            chars: clean(text),
            ..Self::default()
        };
        input.select_all();
        input
    }

    /// The same with a point in the place of every sign, for what only the user may know.
    pub(super) fn masked(&self) -> Self {
        Self {
            chars: vec!['\u{2022}'; self.chars.len()],
            caret: self.caret,
            anchor: self.anchor,
            shown: self.shown,
            ..Self::default()
        }
    }

    /// Its text for whoever reads it aloud, without the rows in which it shows.
    pub(super) fn described(&self) -> Text {
        let place = |count: usize| self.bytes_before(count);
        Text {
            content: Rope::from(self.text()),
            selected: vec![(place(self.anchor), place(self.caret))],
            has_lines: self.chars.contains(&'\n'),
            ..Text::default()
        }
    }

    /// The bytes that its first `count` characters take.
    pub(super) fn bytes_before(&self, count: usize) -> usize {
        self.chars[..count].iter().map(|own| own.len_utf8()).sum()
    }

    /// How many of its characters begin before its byte `at`.
    pub(super) fn characters_before(&self, at: usize) -> usize {
        let mut byte = 0;
        let before = self.chars.iter().take_while(|own| {
            let is_before = byte < at;
            byte += own.len_utf8();
            is_before
        });
        before.count()
    }

    /// Selects `span` of its bytes, and puts the caret at its end.
    pub(super) fn select_bytes(&mut self, span: Span) {
        let ends = [span.start, span.end].map(|at| self.characters_before(at));
        self.select(ends[0], ends[1]);
    }

    /// Has `composed` stand at the caret, or nothing.
    pub(super) fn compose(&mut self, composed: Option<Composition>) {
        self.composed = composed;
    }

    /// The field with what is composed in its text, and the characters of that and of
    /// the part of it that is chosen; `None` while nothing is.
    pub(super) fn with_composed(&self) -> Option<(Self, Range<usize>, Range<usize>)> {
        let composed = self.composed.as_ref()?;
        let own: Vec<char> = composed.text().chars().collect();
        let (chosen, cursor) = composed.places();
        let start = self.caret;
        let mut chars = self.chars.clone();
        chars.splice(start..start, own.iter().copied());
        let field = Self {
            chars,
            caret: start + cursor,
            anchor: start + cursor,
            shown: self.shown,
            ..Self::default()
        };
        let chosen = start + chosen.start..start + chosen.end;
        Some((field, start..start + own.len(), chosen))
    }

    /// The text.
    pub(super) fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Whether the field is empty.
    pub(super) const fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The number of lines, at least one.
    pub(super) fn line_count(&self) -> usize {
        1 + self
            .chars
            .iter()
            .filter(|&&character| character == '\n')
            .count()
    }

    /// The lines, each with the index of its first character.
    pub(super) fn lines(&self) -> Vec<(usize, &[char])> {
        let mut lines = Vec::new();
        let mut start = 0;
        for (index, character) in self.chars.iter().enumerate() {
            if *character == '\n' {
                lines.push((start, &self.chars[start..index]));
                start = index + 1;
            }
        }
        lines.push((start, &self.chars[start..]));
        lines
    }

    /// The caret, in characters from the start.
    pub(super) const fn caret(&self) -> usize {
        self.caret
    }

    /// The other end of the selection, the caret itself without one.
    pub(super) const fn anchor(&self) -> usize {
        self.anchor
    }

    /// Both ends of the selection, the caret last.
    pub(super) const fn ends(&self) -> (usize, usize) {
        (self.anchor, self.caret)
    }

    /// The part of the text that showed last.
    pub(super) const fn shown(&self) -> Shown {
        self.shown
    }

    /// Notes that `shown` is the part that shows.
    pub(super) const fn show(&mut self, shown: Shown) {
        self.shown = shown;
    }

    /// What a press selects by `unit` at the cluster `under` it, whose nearer edge is
    /// `nearest`: nothing, the word or the blanks there and of other signs a single one, or
    /// the line with its line feed. At the end of a line it is the last word of it.
    pub(super) fn unit_at(&self, (nearest, under): (usize, usize), unit: Unit) -> Range<usize> {
        let (line, end) = Places::line(self, under.min(self.chars.len()));
        match unit {
            Unit::Character => nearest..nearest,
            Unit::Line => line.start..end,
            Unit::Word if line.is_empty() => line,
            Unit::Word => {
                let at = if under < line.end {
                    under
                } else {
                    self.boundary_before(line.end)
                };
                let mut runs = words::runs(&self.chars[line.clone()]);
                match runs.find(|(_, run)| run.contains(&(at - line.start))) {
                    Some((CharClass::Other, _)) | None => at..self.boundary_from(at + 1),
                    Some((_, run)) => line.start + run.start..line.start + run.end,
                }
            }
        }
    }

    /// Selects from `anchor` to `caret`, both between clusters, or up to the end of a text that
    /// got shorter meanwhile.
    pub(super) fn select(&mut self, anchor: usize, caret: usize) {
        let last = self.chars.len();
        (self.anchor, self.caret) = (anchor.min(last), caret.min(last));
        self.typing = false;
    }

    /// Sets the mark at the selection or the caret.
    pub(super) fn set_mark(&mut self) {
        self.mark = Some(self.selection());
    }

    /// Where the mark stands by now, if one is set.
    pub(super) fn mark(&self) -> Option<(usize, usize)> {
        let (start, end) = self.mark?;
        Some((self.boundary_from(start), self.boundary_from(end)))
    }

    /// Selects from the mark to the caret, or the mark and the selection with
    /// all between them.
    pub(super) fn select_to_mark(&mut self) {
        if let Some((start, end)) = self.mark() {
            let (from, to) = self.selection();
            self.select(start.min(from), end.max(to));
        }
    }

    /// The start and end of the selection, in characters.
    pub(super) fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    /// The selected text.
    pub(super) fn selected(&self) -> String {
        let (start, end) = self.selection();
        self.chars[start..end].iter().collect()
    }

    /// Replaces the text with `text`, all of it selected, as one change
    /// that undo takes back when the text differs.
    pub(super) fn set(&mut self, text: &str) {
        let chars = clean(text);
        if chars != self.chars {
            self.remember(false);
            self.chars = chars;
        }
        self.select_all();
    }

    /// Selects the whole text.
    pub(super) const fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.chars.len();
        self.typing = false;
    }

    /// Ends the run of typing that further typing would join for undo.
    pub(super) const fn seal(&mut self) {
        self.typing = false;
    }

    /// Files are replaced with this text. As after a change, what undo took
    /// back before is forgotten.
    pub(super) fn note_replacing(&mut self) {
        self.redo.clear();
        self.since_replacing = 0;
    }

    /// Whether the text was changed after the last replacing with it, so
    /// that undo takes that back first.
    pub(super) const fn is_edited_since(&self) -> bool {
        self.since_replacing > 0 && !self.undo.is_empty()
    }

    /// Notes the text before a change for undo; typing joins the typing
    /// before it.
    fn remember(&mut self, typing: bool) {
        if !(typing && self.typing) {
            self.undo.push(self.snapshot());
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
            self.since_replacing += 1;
        }
        self.redo.clear();
        self.typing = typing;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            chars: self.chars.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.chars = snapshot.chars;
        self.caret = snapshot.caret.min(self.chars.len());
        self.anchor = snapshot.anchor.min(self.chars.len());
        self.typing = false;
    }

    /// Replaces the selection with `text`, its line endings as line feeds
    /// and without other control characters than tabs; `typing` joins the
    /// change to the typing before it for undo. Returns whether the text
    /// changed.
    pub(super) fn insert(&mut self, text: &str, typing: bool) -> bool {
        let typed = clean(text);
        let (start, end) = self.selection();
        if typed.is_empty() && start == end {
            return false;
        }
        self.remember(typing && typed.len() == 1 && start == end);
        let count = typed.len();
        self.chars.splice(start..end, typed);
        self.caret = self.boundary_from(start + count);
        self.anchor = self.caret;
        true
    }

    /// The first place from `index` on that is not inside a grapheme
    /// cluster.
    fn boundary_from(&self, index: usize) -> usize {
        let mut starts = unicode::starts(&self.chars);
        let start = starts.find(|&start| start >= index);
        start.unwrap_or(self.chars.len())
    }

    /// Where the grapheme cluster before `index` starts.
    fn boundary_before(&self, index: usize) -> usize {
        let starts = unicode::starts(&self.chars);
        let before = starts.take_while(|&start| start < index);
        before.last().unwrap_or(0)
    }

    /// Removes the selection, or without one the grapheme cluster before the
    /// caret or, `forward`, after it; the whole word there when `by_word`.
    /// Returns whether the text changed.
    fn remove(&mut self, forward: bool, by_word: bool) -> bool {
        let (mut start, mut end) = self.selection();
        if start == end {
            match (forward, by_word) {
                (false, false) => start = self.boundary_before(start),
                (false, true) => start = words::left(&self.chars, start, true),
                (true, false) => end = self.boundary_from(end + 1),
                (true, true) => end = words::right(&self.chars, end, true),
            }
        }
        if start == end {
            return false;
        }
        self.remember(false);
        self.chars.drain(start..end);
        self.caret = self.boundary_from(start);
        self.anchor = self.caret;
        true
    }

    /// Moves the caret to `to`, or behind the grapheme cluster that holds
    /// that place; `extend` keeps the other end of the selection.
    pub(super) fn move_to(&mut self, to: usize, extend: bool) {
        self.caret = self.boundary_from(to);
        if !extend {
            self.anchor = self.caret;
        }
        self.typing = false;
    }

    /// The line and the column of character `index`, both from zero.
    pub(super) fn line_and_column(&self, index: usize) -> (usize, usize) {
        let before = &self.chars[..index.min(self.chars.len())];
        let line = before
            .iter()
            .filter(|&&character| character == '\n')
            .count();
        let start = before
            .iter()
            .rposition(|&character| character == '\n')
            .map_or(0, |at| at + 1);
        (line, index - start)
    }

    /// The character index of `column` on `line`, at most the line's end.
    pub(super) fn index_at(&self, line: usize, column: usize) -> usize {
        let lines = self.lines();
        let (start, characters) = lines[line.min(lines.len() - 1)];
        start + column.min(characters.len())
    }

    /// A key of the field: the arrows, Home and End move the caret, with Shift
    /// the selection, Control with Home and End to the start or end of the
    /// text; Backspace and Delete remove. Control with Left, Right, Backspace
    /// and Delete goes by words. Returns `None` for keys that are not the
    /// field's, such as Up on the first line, and otherwise whether the text
    /// changed.
    pub(super) fn key(&mut self, key: Key, modifiers: Modifiers) -> Option<bool> {
        let (start, end) = self.selection();
        let extend = modifiers.shift;
        let (line, column) = self.line_and_column(self.caret);
        let line_end = self.index_at(line, usize::MAX);
        let by_word = modifiers.control;
        match key {
            Key::Left if by_word => {
                self.move_to(words::left(&self.chars, self.caret, false), extend);
            }
            Key::Right if by_word => {
                self.move_to(words::right(&self.chars, self.caret, false), extend);
            }
            Key::Left if !extend && start != end => self.move_to(start, false),
            Key::Right if !extend && start != end => self.move_to(end, false),
            Key::Left => self.move_to(self.boundary_before(self.caret), extend),
            Key::Right => self.move_to(self.caret + 1, extend),
            Key::Home if modifiers.control => self.move_to(0, extend),
            Key::End if modifiers.control => self.move_to(self.chars.len(), extend),
            Key::Home | Key::LineStart => self.move_to(self.index_at(line, 0), extend),
            Key::End | Key::LineEnd => self.move_to(line_end, extend),
            Key::Up if line > 0 => self.move_to(self.index_at(line - 1, column), extend),
            Key::Down if line + 1 < self.line_count() => {
                self.move_to(self.index_at(line + 1, column), extend);
            }
            Key::Backspace => return Some(self.remove(false, by_word)),
            Key::Delete => return Some(self.remove(true, by_word)),
            _ => return None,
        }
        Some(false)
    }

    /// Takes back the last change; returns whether there was one.
    pub(super) fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        self.since_replacing -= 1;
        true
    }

    /// Brings back the change undo took back last; returns whether there
    /// was one.
    pub(super) fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
        self.since_replacing += 1;
        true
    }
}

impl Places for Input {
    fn before(&self, at: usize) -> usize {
        self.boundary_before(at)
    }

    fn after(&self, at: usize) -> usize {
        self.boundary_from(at + 1)
    }

    /// The lines of a field are not wrapped.
    fn row(&self, at: usize) -> (Range<usize>, usize) {
        self.line(at)
    }

    fn line(&self, at: usize) -> (Range<usize>, usize) {
        let (line, _) = self.line_and_column(at);
        let content = self.index_at(line, 0)..self.index_at(line, usize::MAX);
        let end = (content.end + 1).min(self.chars.len());
        (content, end)
    }

    fn word(&self, at: usize) -> Option<Range<usize>> {
        let (line, _) = self.line(at);
        let mut runs = words::runs(&self.chars[line.clone()]);
        let word = runs.find(|(class, run)| {
            *class == CharClass::Word && (run.start..=run.end).contains(&(at - line.start))
        });
        word.map(|(_, run)| line.start + run.start..line.start + run.end)
    }

    fn text(&self, range: Range<usize>) -> String {
        self.chars[range].iter().collect()
    }
}

/// The characters of `text` for the field: CRLF and lone carriage returns
/// as line feeds, and no control characters but tabs and line feeds.
fn clean(text: &str) -> Vec<char> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Input, Unit};
    use crate::ui::{Key, Modifiers};

    const NONE: Modifiers = Modifiers {
        shift: false,
        control: false,
        alt: false,
    };
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        control: false,
        alt: false,
    };

    #[test]
    fn a_press_takes_nothing_a_word_or_a_line() {
        // Two lines, one of them empty behind them, and an accent of its own.
        let mut input = Input::default();
        input.insert("ab  c--de\u{301}f\nx\n", false);
        let taken = |under: usize, unit: Unit| {
            let range = input.unit_at((under, under), unit);
            (range.start, range.end)
        };
        for (under, word) in [
            (0, (0, 2)),
            (1, (0, 2)),
            (2, (2, 4)),
            (3, (2, 4)),
            (4, (4, 5)),
            // Signs go one by one.
            (5, (5, 6)),
            (6, (6, 7)),
            (7, (7, 11)),
            (8, (7, 11)),
            (10, (7, 11)),
            // Behind the line it is the last word of it.
            (11, (7, 11)),
            (12, (12, 13)),
            (13, (12, 13)),
            (14, (14, 14)),
            (99, (14, 14)),
        ] {
            assert_eq!(taken(under, Unit::Word), word, "{under}");
        }
        for (under, line) in [(0, (0, 12)), (11, (0, 12)), (12, (12, 14)), (14, (14, 14))] {
            assert_eq!(taken(under, Unit::Line), line, "{under}");
        }
        assert_eq!(taken(5, Unit::Character), (5, 5));
    }

    #[test]
    fn typing_replaces_the_selection_and_keys_move_and_remove() {
        let mut input = Input::default();
        input.set("alpha");
        assert_eq!(input.selection(), (0, 5));
        assert!(input.insert("b", true));
        assert!(input.insert("e", true));
        assert_eq!(input.text(), "be");
        assert_eq!(input.key(Key::Left, NONE), Some(false));
        assert_eq!(input.key(Key::Home, SHIFT), Some(false));
        assert_eq!(input.selected(), "b");
        assert_eq!(input.key(Key::Backspace, NONE), Some(true));
        assert_eq!(input.text(), "e");
        assert_eq!(input.key(Key::Delete, NONE), Some(true));
        assert_eq!(input.text(), "");
        assert_eq!(input.key(Key::Backspace, NONE), Some(false));
        // Control characters other than tabs go; line endings become line
        // feeds.
        input.insert("a\u{7}\tb\r\nc\rd", false);
        assert_eq!(input.text(), "a\tb\nc\nd");
    }

    #[test]
    fn lines_have_their_own_home_end_up_and_down() {
        let mut input = Input::default();
        input.insert("first\nsecond line\nx", false);
        assert_eq!(input.line_count(), 3);
        assert_eq!(input.line_and_column(input.caret()), (2, 1));
        // Up keeps the column where the line allows.
        assert_eq!(input.key(Key::Up, NONE), Some(false));
        assert_eq!(input.line_and_column(input.caret()), (1, 1));
        assert_eq!(input.key(Key::End, NONE), Some(false));
        assert_eq!(input.line_and_column(input.caret()), (1, 11));
        assert_eq!(input.key(Key::Up, NONE), Some(false));
        assert_eq!(input.line_and_column(input.caret()), (0, 5));
        // On the first line Up is not the field's: the bar goes back.
        assert_eq!(input.key(Key::Up, NONE), None);
        assert_eq!(input.key(Key::Home, NONE), Some(false));
        assert_eq!(input.caret(), 0);
        // The keys of macOS for a line do the same.
        assert_eq!(input.key(Key::LineEnd, NONE), Some(false));
        assert_eq!(input.caret(), 5);
        assert_eq!(input.key(Key::LineStart, SHIFT), Some(false));
        assert_eq!((input.caret(), input.selected()), (0, "first".into()));
        let lines: Vec<String> = input
            .lines()
            .iter()
            .map(|(_, line)| line.iter().collect())
            .collect();
        assert_eq!(lines, ["first", "second line", "x"]);
        assert_eq!(input.index_at(1, 3), 9);
        assert_eq!(input.index_at(2, 99), 19);
    }

    #[test]
    fn control_goes_by_words() {
        let control = |shift| Modifiers {
            shift,
            control: true,
            alt: false,
        };
        let mut input = Input::default();
        input.insert("one two\n  three", false);
        assert_eq!(input.key(Key::Left, control(false)), Some(false));
        assert_eq!(input.caret(), 10);
        // Over the indentation to the line before.
        assert_eq!(input.key(Key::Left, control(false)), Some(false));
        assert_eq!(input.caret(), 7);
        assert_eq!(input.key(Key::Left, control(true)), Some(false));
        assert_eq!(input.selected(), "two");
        // On from the caret, not to the edge of the selection.
        assert_eq!(input.key(Key::Left, control(false)), Some(false));
        assert_eq!((input.caret(), input.selected().as_str()), (0, ""));
        assert_eq!(input.key(Key::Right, control(false)), Some(false));
        assert_eq!(input.caret(), 3);
        // Delete takes as much, and a line ending alone, also after spaces.
        input.key(Key::End, NONE);
        input.insert("  ", false);
        input.key(Key::Home, NONE);
        input.key(Key::Right, control(false));
        for left in ["one  \n  three", "one\n  three", "one  three", "one"] {
            assert_eq!(input.key(Key::Delete, control(false)), Some(true));
            assert_eq!(input.text(), left);
        }
        assert_eq!(input.key(Key::Delete, control(false)), Some(false));
        assert_eq!(input.key(Key::Backspace, control(false)), Some(true));
        assert_eq!(input.text(), "");
        assert!(input.undo());
        assert_eq!(input.text(), "one");
        // A selection goes alone.
        input.set("one two");
        input.key(Key::Home, NONE);
        input.key(Key::Right, SHIFT);
        assert_eq!(input.key(Key::Backspace, control(false)), Some(true));
        assert_eq!(input.text(), "ne two");
    }

    #[test]
    fn a_cluster_goes_as_a_whole() {
        // A letter with an accent, and an emoji of three characters.
        let text = "ae\u{301}\u{1F469}\u{200D}\u{1F4BB}b";
        let stops = |input: &mut Input, key: Key, modifiers: Modifiers| {
            let stops = (0..4).map(|_| {
                input.key(key, modifiers);
                input.caret()
            });
            stops.collect::<Vec<_>>()
        };
        let mut input = Input::default();
        input.insert(text, false);
        assert_eq!(stops(&mut input, Key::Left, NONE), [6, 3, 1, 0]);
        assert_eq!(stops(&mut input, Key::Right, NONE), [1, 3, 6, 7]);
        assert_eq!(stops(&mut input, Key::Left, SHIFT), [6, 3, 1, 0]);
        assert_eq!(input.selected(), text);
        input.key(Key::End, NONE);
        assert_eq!(stops(&mut input, Key::Backspace, NONE), [6, 3, 1, 0]);
        assert!(input.is_empty());
        input.insert(text, false);
        input.key(Key::Home, NONE);
        for left in [&text[1..], &text[4..], "b", ""] {
            assert_eq!(input.key(Key::Delete, NONE), Some(true));
            assert_eq!((input.text().as_str(), input.caret()), (left, 0));
        }
    }

    #[test]
    fn the_caret_never_stands_inside_a_cluster() {
        // The second column of the line above lies between a letter and its
        // accent.
        let mut input = Input::default();
        input.insert("e\u{301}x\nab", false);
        input.key(Key::Left, NONE);
        input.key(Key::Up, NONE);
        assert_eq!(input.caret(), 2);
        // A letter typed before an accent that stood alone takes it.
        let mut input = Input::default();
        input.insert("\u{301}", false);
        input.key(Key::Home, NONE);
        input.insert("e", true);
        assert_eq!(input.selection(), (2, 2));
        // So does one after what stood between them goes.
        for (key, moves) in [(Key::Backspace, 1), (Key::Delete, 2)] {
            let mut input = Input::default();
            input.insert("e\t\u{301}", false);
            for _ in 0..moves {
                input.key(Key::Left, NONE);
            }
            assert_eq!(input.key(key, NONE), Some(true));
            assert_eq!(input.text(), "e\u{301}");
            assert_eq!(input.selection(), (2, 2));
        }
    }

    #[test]
    fn undo_takes_back_typing_at_once_and_redo_brings_it_back() {
        let mut input = Input::default();
        for character in ["a", "b", "c"] {
            input.insert(character, true);
        }
        input.key(Key::Backspace, NONE);
        assert_eq!(input.text(), "ab");
        assert!(input.undo());
        assert_eq!(input.text(), "abc");
        assert!(input.undo());
        assert_eq!(input.text(), "");
        assert!(!input.undo());
        assert!(input.redo());
        assert_eq!(input.text(), "abc");
        input.set("query");
        assert!(input.undo());
        assert_eq!(input.text(), "abc");
    }

    #[test]
    fn a_field_knows_whether_it_changed_after_a_replacing() {
        let mut input = Input::default();
        input.insert("a", true);
        input.seal();
        input.note_replacing();
        assert!(!input.is_edited_since());
        input.insert("b", true);
        input.insert("c", true);
        assert!(input.is_edited_since());
        input.key(Key::Backspace, NONE);
        input.key(Key::Backspace, NONE);
        assert_eq!(input.text(), "a");
        for text in ["ab", "abc", "a"] {
            assert!(input.is_edited_since());
            assert!(input.undo());
            assert_eq!(input.text(), text);
        }
        assert!(!input.is_edited_since());
        // What undo brings back from before it was not typed after it.
        assert!(input.undo());
        assert_eq!(input.text(), "");
        assert!(!input.is_edited_since());
        assert!(input.redo());
        assert!(!input.is_edited_since());
        assert!(input.redo());
        assert!(input.is_edited_since());
        // Moving the caret changes nothing, and an equal text neither.
        input.note_replacing();
        input.set("abc");
        input.key(Key::Left, NONE);
        assert!(!input.is_edited_since());
    }
}
