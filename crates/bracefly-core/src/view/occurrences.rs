//! The commands that add cursors at the occurrences of a text, after the
//! actions of the IntelliJ Platform: Add Selection for Next Occurrence,
//! Unselect Occurrence and Select All Occurrences. Without a selection the
//! first press selects the word at the cursor, and the search then matches
//! whole words only; with a selection it matches the selected text anywhere.
//! The search tells upper and lower case apart.

use std::ops::Range;

use super::TextView;
use super::cursors::Cursor;
use crate::frame::Viewport;
use crate::words::CharClass;

impl TextView {
    /// The word of letters, digits and underscores at `index`, or the one
    /// that ends there.
    pub(super) fn word_at(&self, index: usize) -> Option<Range<usize>> {
        let line = self.text.byte_to_line(index);
        let (line_start, line_end) = (self.text.line_to_byte(line), self.content_end(line));
        let is_word = |at: usize| self.char_at(at).map(CharClass::of) == Some(CharClass::Word);
        let at = if index < line_end && is_word(index) {
            index
        } else if index > line_start && is_word(self.previous_cluster(index)) {
            self.previous_cluster(index)
        } else {
            return None;
        };
        Some(self.word_of(at))
    }

    /// Whether `range` stands as a whole word: no letter, digit or
    /// underscore right before or right after it.
    fn whole_word(&self, range: &Range<usize>) -> bool {
        let is_word =
            |character: Option<char>| character.map(CharClass::of) == Some(CharClass::Word);
        !is_word(self.char_before(range.start)) && !is_word(self.char_at(range.end))
    }

    /// The first occurrence of `pattern` that starts at or after byte
    /// `from`, as a whole word only if `whole_words`. The text is read a
    /// chunk at a time. Once twice as much is read as the pattern has, it is
    /// searched, and only its last bytes are kept for a match that reaches
    /// into the next: so no byte is searched more often than twice. One that takes
    /// a part of a line ending, such as a line feed in a text that has both kinds,
    /// is none.
    pub(super) fn find(
        &self,
        pattern: &str,
        from: usize,
        whole_words: bool,
    ) -> Option<Range<usize>> {
        if pattern.is_empty() {
            return None;
        }
        let can_part = pattern.starts_with('\n') || pattern.ends_with('\r');
        let is_inside = |at: usize| can_part && self.text.is_inside_crlf(at);
        let mut window = String::new();
        // The byte offset of the window's start in the text.
        let mut window_start = from;
        let mut chunks = self.text.chunks(from..self.text.len_bytes()).peekable();
        while let Some(chunk) = chunks.next() {
            window.push_str(chunk);
            if window.len() < 2 * pattern.len() && chunks.peek().is_some() {
                continue;
            }
            let mut search = 0;
            while let Some(found) = window[search..].find(pattern) {
                let start = window_start + search + found;
                let range = start..start + pattern.len();
                let is_whole = !whole_words || self.whole_word(&range);
                if is_whole && !is_inside(range.start) && !is_inside(range.end) {
                    return Some(range);
                }
                let skip = window[search + found..]
                    .chars()
                    .next()
                    .map_or(1, char::len_utf8);
                search += found + skip;
            }
            // Keep fewer bytes than the pattern has, from a character
            // boundary: a match that starts there must end in a later chunk.
            let mut keep = window.len().saturating_sub(pattern.len() - 1);
            while !window.is_char_boundary(keep) {
                keep -= 1;
            }
            window.drain(..keep);
            window_start += keep;
        }
        None
    }

    /// Selects the word at the primary cursor when nothing is selected;
    /// returns its range, or `None` without a word or when something is
    /// selected.
    fn select_word_for_occurrences(&mut self, viewport: &Viewport) -> Option<Range<usize>> {
        if self.selection().is_some() {
            return None;
        }
        let word = self.word_at(self.cursor)?;
        self.anchor = Some(word.start);
        self.move_cursor(word.end, viewport);
        self.drop_met_cursors();
        Some(word)
    }

    /// Add Selection for Next Occurrence (Alt+J, ⌃ G): without a selection
    /// selects the word at the primary cursor; with one adds the next
    /// occurrence of the primary selection after it as the new primary cursor,
    /// from the start of the text again after the end. Returns whether anything
    /// changed.
    pub(super) fn add_next_occurrence(&mut self, viewport: &Viewport) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        if self.select_word_for_occurrences(viewport).is_some() {
            self.occurrence_words = true;
            return true;
        }
        let Some(selection) = self.selection() else {
            return false;
        };
        let pattern = self.text.slice_to_string(selection.clone());
        let whole_words = self.occurrence_words;
        let found = self
            .find(&pattern, selection.end, whole_words)
            .or_else(|| self.find(&pattern, 0, whole_words));
        let Some(found) = found else {
            return false;
        };
        // An occurrence that a cursor already selects is not added again.
        if self
            .all_cursors()
            .iter()
            .any(|cursor| cursor.start() == found.start && cursor.end() == found.end)
        {
            return false;
        }
        // The new cursor sits at the same end of its selection as the
        // primary cursor does.
        let (cursor, anchor) = if self.cursor == selection.start {
            (found.start, found.end)
        } else {
            (found.end, found.start)
        };
        self.add_cursor(cursor, Some(anchor));
        self.reveal(viewport);
        true
    }

    /// Unselect Occurrence (Alt+Shift+J, ⌃ ⇧ G): removes the cursor that was
    /// added last, or with one cursor its selection. Returns whether anything
    /// changed.
    pub(super) fn remove_last_occurrence(&mut self, viewport: &Viewport) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        let changed = if self.remove_primary() {
            true
        } else if self.selection().is_some() {
            self.anchor = None;
            true
        } else {
            false
        };
        self.reveal(viewport);
        changed
    }

    /// Select All Occurrences (Ctrl+Alt+Shift+J, ⌘ ⌃ G): every occurrence of
    /// the primary selection, or of the word at the primary cursor as a whole
    /// word, gets a cursor that selects it, in place of the cursors before. The
    /// primary cursor stays where the command started. Returns whether anything
    /// changed.
    pub(super) fn select_all_occurrences(&mut self, viewport: &Viewport) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        let word = self.select_word_for_occurrences(viewport);
        let whole_words = word.is_some();
        let Some(selection) = self.selection() else {
            return false;
        };
        let pattern = self.text.slice_to_string(selection.clone());
        let at_start = self.cursor == selection.start;
        let mut changed = self.single_cursor() | word.is_some();
        let mut from = 0;
        while let Some(found) = self.find(&pattern, from, whole_words) {
            from = found.end;
            if found == selection {
                continue;
            }
            let (cursor, anchor) = if at_start {
                (found.start, found.end)
            } else {
                (found.end, found.start)
            };
            let stamp = self.next_stamp();
            self.others.push(Cursor::at(cursor, Some(anchor), stamp));
            changed = true;
        }
        // The primary cursor stays the one the command started from.
        self.stamp = self.next_stamp();
        self.merge_cursors();
        self.reveal(viewport);
        changed
    }
}
