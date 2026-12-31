//! Brackets and quotes. An opening bracket, or a quote that the language of the
//! cursor's region closes, inserts its partner as the user types; over a
//! selection every opening bracket and every quote surrounds it, in every file;
//! the settings can switch off the first of both; a typed closing character
//! steps over one the editor inserted; Backspace removes an empty pair the
//! editor inserted; and the bracket next to the cursor shows its match. Quotes
//! do not close inside strings and comments, brackets do, and a bracket in a
//! string or a comment is no bracket for the match. Without tokens, in plain
//! text and above the size limit, the characters decide.

use std::ops::Range;

use super::TextView;
use crate::frame::Viewport;
use crate::history::{Caret, EditKind};
use crate::lex::State;
use crate::theme::TokenKind;

/// How many characters the search for a matching bracket reads at most.
pub(super) const MATCH_LIMIT: usize = 20_000;

/// The closing bracket of an opening one.
pub(super) const fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// The opening bracket of a closing one.
pub(super) const fn opening(close: char) -> Option<char> {
    match close {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}

/// Whether `character` is a quote that some language closes.
pub(super) const fn is_quote(character: char) -> bool {
    matches!(character, '"' | '\'' | '`')
}

/// Whether `index` lies in one of `ranges`, which stand in their order. It is
/// asked for every character of a line, which can have many of them.
fn is_in(ranges: &[Range<usize>], index: usize) -> bool {
    let next = ranges.partition_point(|range| range.end <= index);
    ranges.get(next).is_some_and(|range| range.start <= index)
}

impl TextView {
    /// Whether a pair may be inserted before the character at `index`: at the
    /// end of a line or of the text, or before whitespace, a closing bracket or
    /// punctuation.
    fn pair_fits(&self, index: usize) -> bool {
        self.char_at(index).is_none_or(|next| {
            next.is_whitespace()
                || matches!(next, ')' | ']' | '}' | '>' | ';' | ':' | '.' | ',' | '=')
        })
    }

    /// Types `character` if it is a bracket or a quote that closes; returns
    /// whether the view changed, or `None` for a character to type as it is.
    pub(super) fn type_pair(&mut self, character: char, viewport: &Viewport) -> Option<bool> {
        let quote = is_quote(character);
        if closing(character).is_none() && opening(character).is_none() && !quote {
            return None;
        }
        // A closing character steps over one the editor inserted.
        if (opening(character).is_some() || quote)
            && self.selection().is_none()
            && self.char_at(self.cursor) == Some(character)
            && self.auto_closers.take(self.cursor)
        {
            self.history.seal();
            self.move_cursor(self.cursor + character.len_utf8(), viewport);
            return Some(true);
        }
        if opening(character).is_some() {
            return None;
        }
        let start = self.selection_or_cursor().start;
        let context = self.highlight.context(&self.text, start);
        let close = if quote {
            // Quotes close in the language of the region, or of the file where
            // the text has no tokens. A selection takes every one.
            let language =
                context.map_or(self.highlight.language(), |context| context.region.language);
            let is_third = || {
                language.has_long_strings()
                    && self.char_before(start) == Some(character)
                    && self.char_before(start - 1) == Some(character)
            };
            if self.selection().is_none()
                && (!language.closing_quotes().contains(&character) || is_third())
            {
                return None;
            }
            character
        } else {
            closing(character)?
        };
        if let Some(range) = self.selection() {
            // With a selection, the pair surrounds it, which stays selected.
            // Only its two signs come in, so that whatever stands in it goes with its
            // letters; the end first, which moves nothing.
            let (open, close) = (character.to_string(), close.to_string());
            let caret = Caret {
                cursor: range.end + open.len(),
                anchor: Some(range.start + open.len()),
            };
            let Range { start, end } = range;
            self.replace(end..end, &close, EditKind::Other, viewport);
            self.replace_with_caret(start..start, &open, EditKind::Other, caret, viewport);
            return Some(true);
        }
        if !self.properties.settings.closes_brackets {
            return None;
        }
        if quote
            && (context.is_some_and(|context| context.in_string_or_comment())
                || self
                    .char_before(self.cursor)
                    .is_some_and(char::is_alphanumeric))
        {
            // No closing quote inside a string or a comment, nor right after a
            // letter or digit.
            return None;
        }
        if !self.pair_fits(self.cursor) {
            return None;
        }
        let at = self.cursor;
        self.replace_to(
            at..at,
            &format!("{character}{close}"),
            EditKind::Typing,
            at + character.len_utf8(),
            viewport,
        );
        self.auto_closers.add(at + character.len_utf8());
        Some(true)
    }

    /// Removes both characters when Backspace falls between an empty pair
    /// that the editor inserted; returns whether it did.
    pub(super) fn delete_pair(&mut self, viewport: &Viewport) -> bool {
        if self.selection().is_some() || self.cursor == 0 || !self.auto_closers.has(self.cursor) {
            return false;
        }
        let Some(close) = self.char_at(self.cursor) else {
            return false;
        };
        let open = if is_quote(close) {
            close
        } else if let Some(open) = opening(close) {
            open
        } else {
            return false;
        };
        if self.char_before(self.cursor) != Some(open) {
            return false;
        }
        self.replace(
            self.cursor - open.len_utf8()..self.cursor + close.len_utf8(),
            "",
            EditKind::DeleteBackward,
            viewport,
        );
        true
    }

    /// The bracket right after the cursor, or else right before it, and its
    /// match, when both exist.
    pub(super) fn matching_brackets(&self) -> Option<(usize, usize)> {
        let before = (self.cursor > 0).then(|| self.previous_boundary(self.cursor));
        [Some(self.cursor), before]
            .into_iter()
            .flatten()
            .find_map(|at| {
                let found = self.matching_bracket(at)?;
                Some((at, found))
            })
    }

    /// The bracket that matches the one at `at`, counting the nesting of its
    /// kind, within [`MATCH_LIMIT`] characters. With tokens, brackets in
    /// strings and comments do not count, and one at `at` in a string or a
    /// comment has no match.
    pub(super) fn matching_bracket(&self, at: usize) -> Option<usize> {
        let bracket = self.char_at(at)?;
        let forward = closing(bracket).is_some();
        if !forward && opening(bracket).is_none() {
            return None;
        }
        let mut depth = 0_usize;
        let mut seen = 0_usize;
        let mut result = None;
        let partner = closing(bracket).or_else(|| opening(bracket))?;
        // Every character read counts towards the limit, code or not.
        let mut visit = |index: usize, character: char, code: bool| -> bool {
            seen += 1;
            if seen > MATCH_LIMIT {
                return true;
            }
            if !code {
                return false;
            }
            if character == bracket {
                depth += 1;
            } else if character == partner {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    result = Some(index);
                    return true;
                }
            }
            false
        };
        if forward {
            self.code_characters_forward(at, &mut visit)?;
        } else {
            self.code_characters_backward(at, true, &mut visit)?;
        }
        result
    }

    /// The byte ranges that strings and comments take in `line`, lexed from
    /// `state`, which moves on to the start of the next line.
    fn masked_ranges(&self, line: usize, state: &mut State) -> Vec<Range<usize>> {
        let tokens = self.highlight.lex_from(&self.text, line, state);
        let start = self.text.line_to_byte(line);
        let end = self.content_end(line);
        let mut masked = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            if matches!(token.kind, TokenKind::String | TokenKind::Comment) {
                let until = tokens.get(index + 1).map_or(end, |next| start + next.start);
                masked.push(start + token.start..until);
            }
        }
        masked
    }

    /// Calls `visit` with every character from `at` on, in the order of the
    /// text, and whether it is code, until it returns true; `None` when the
    /// character at `at` lies in a string or a comment. Without tokens every
    /// character is code.
    fn code_characters_forward(
        &self,
        at: usize,
        visit: &mut impl FnMut(usize, char, bool) -> bool,
    ) -> Option<()> {
        let first = self.text.byte_to_line(at);
        let state = if self.highlight.has_tokens(&self.text) {
            self.highlight.state_at(first)
        } else {
            None
        };
        let Some(mut state) = state else {
            let mut index = at;
            for character in self
                .text
                .chunks(at..self.text.len_bytes())
                .flat_map(str::chars)
            {
                if visit(index, character, true) {
                    break;
                }
                index += character.len_utf8();
            }
            return Some(());
        };
        for line in first..self.text.len_lines() {
            let masked = self.masked_ranges(line, &mut state);
            let from = if line == first {
                at
            } else {
                self.text.line_to_byte(line)
            };
            if line == first && is_in(&masked, at) {
                return None;
            }
            let mut index = from;
            for character in self
                .text
                .chunks(from..self.line_end_with_ending(line))
                .flat_map(str::chars)
            {
                let code = !is_in(&masked, index);
                if visit(index, character, code) {
                    return Some(());
                }
                index += character.len_utf8();
            }
        }
        Some(())
    }

    /// Calls `visit` with every character from `at` back to the start of
    /// the text, the one at `at` first, and whether it is code, until it
    /// returns true; `None` when `first_code` asks for the character at `at`
    /// to be code and it lies in a string or a comment.
    pub(super) fn code_characters_backward(
        &self,
        at: usize,
        first_code: bool,
        visit: &mut impl FnMut(usize, char, bool) -> bool,
    ) -> Option<()> {
        let last = self.text.byte_to_line(at);
        let end = at + self.char_at(at).map_or(0, char::len_utf8);
        let tokens =
            self.highlight.has_tokens(&self.text) && self.highlight.state_at(last).is_some();
        if !tokens {
            // Backwards: the text before the bracket, as far as the limit
            // reaches in bytes, from a character boundary.
            let start = self
                .text
                .floor_char_boundary(at.saturating_sub(MATCH_LIMIT * 4));
            let before = self.text.slice_to_string(start..end);
            let mut index = end;
            for character in before.chars().rev() {
                index -= character.len_utf8();
                if visit(index, character, true) {
                    break;
                }
            }
            return Some(());
        }
        for line in (0..=last).rev() {
            let mut state = self.highlight.state_at(line)?;
            let masked = self.masked_ranges(line, &mut state);
            if first_code && line == last && is_in(&masked, at) {
                return None;
            }
            let start = self.text.line_to_byte(line);
            let until = if line == last {
                end
            } else {
                self.line_end_with_ending(line)
            };
            let text = self.text.slice_to_string(start..until);
            let mut index = until;
            for character in text.chars().rev() {
                index -= character.len_utf8();
                let code = !is_in(&masked, index);
                if visit(index, character, code) {
                    return Some(());
                }
            }
        }
        Some(())
    }
}
