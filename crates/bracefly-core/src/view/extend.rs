//! Extend Selection and Shrink Selection. Each cursor's selection grows to the
//! smallest of these that holds more than it: in code the word, the inside of
//! the string, the string, the inside of the brackets, the brackets (and
//! outwards again), the whole lines, the block of lines indented as deep or
//! deeper, the whole text; in prose (plain text and Markdown) the word, the
//! sentence, the line, the paragraph, the whole text. Without tokens, in code
//! above the size limit, the steps are the word, the brackets of every kind,
//! the line, the paragraph and the whole text. Shrink Selection goes back
//! through the steps, as long as the cursors and the text are as the last step
//! left them.

use std::ops::Range;

use super::TextView;
use super::pairs::{MATCH_LIMIT, closing, is_quote, opening};
use crate::frame::Viewport;
use crate::history::{Caret, Carets};
use crate::lex::Token;
use crate::theme::TokenKind;

/// A step of Extend Selection: the count of the text's changes when it was
/// taken, and the cursors before and after it.
#[derive(Clone, Debug, Default)]
pub(super) struct Step {
    version: u64,
    before: Carets,
    after: Carets,
}

/// What a token is to the string that it lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    /// Text of the string, or one of its quotes.
    Text,
    /// A character that a backslash stands before.
    Escape,
    /// What the string takes in from the code: a variable, or a bracket.
    Code,
}

/// Whether a string can begin with `character`: a quote, or in a shell a
/// dollar sign before it.
const fn begins_string(character: char) -> bool {
    is_quote(character) || character == '$'
}

/// The inside of `string`, from its opening quote, which can have a prefix
/// such as `br#`, to its closing one.
fn inside_quotes(string: &str) -> Option<Range<usize>> {
    let is_prefix =
        |character: char| character.is_ascii_alphanumeric() || matches!(character, '#' | '$');
    let open = string.find(|character| !is_prefix(character))?;
    let quote = string[open..].chars().next()?;
    if !is_quote(quote) {
        return None;
    }
    // A raw string of Rust ends with as many `#` as it begins with.
    let hashes = string[..open].matches('#').count();
    let quoted = string.get(open..string.len() - hashes)?;
    // TOML has three quotes around a string of several lines.
    let three = quote.to_string().repeat(3);
    let is_long = quoted.len() >= 6 && quoted.starts_with(&three) && quoted.ends_with(&three);
    let size = if is_long { 3 } else { 1 };
    (quoted.len() >= 2 * size && quoted.ends_with(quote))
        .then(|| open + size..open + quoted.len() - size)
}

impl TextView {
    /// Extend Selection: grows the selection of every cursor by one step.
    /// Returns whether anything changed.
    pub(super) fn extend_selection(&mut self, viewport: &Viewport) -> bool {
        let before = self.carets();
        let changed = self.for_each_cursor(viewport, |view, _| {
            let range = view.selection_or_cursor();
            match view.next_selection(&range) {
                Some(next) => {
                    view.anchor = Some(next.start);
                    view.move_cursor(next.end, viewport);
                    true
                }
                None => false,
            }
        });
        if changed {
            let after = self.carets();
            self.selection_steps.push(Step {
                version: self.changes.count(),
                before,
                after,
            });
        }
        changed
    }

    /// Shrink Selection: takes back the last step of Extend Selection, if the
    /// cursors and the text are as it left them. Returns whether anything
    /// changed.
    pub(super) fn shrink_selection(&mut self, viewport: &Viewport) -> bool {
        let current = self.carets();
        let last = self.selection_steps.pop();
        let step = last.filter(|step| {
            self.is_as_of(step.version) && self.carets_since(&step.after, step.version) == current
        });
        let Some(step) = step else {
            self.selection_steps.clear();
            return false;
        };
        self.set_carets(&self.carets_since(&step.before, step.version));
        self.reveal(viewport);
        true
    }

    /// Where `carets` of the text at version `since` lie now.
    fn carets_since(&self, carets: &Carets, since: u64) -> Carets {
        let place = |at: usize| self.moved(at, since).unwrap_or(at);
        let place = |caret: &Caret| Caret {
            cursor: place(caret.cursor),
            anchor: caret.anchor.map(place),
        };
        carets.iter().map(place).collect()
    }

    /// The next step of Extend Selection for `range`: the smallest one that
    /// holds more than it.
    fn next_selection(&mut self, range: &Range<usize>) -> Option<Range<usize>> {
        let context = self.highlight.context(&self.text, range.start);
        let language = context.map_or(self.highlight.language(), |context| context.region.language);
        let prose = language.is_prose();
        let mut candidates = Vec::new();
        candidates.extend(self.word_at(range.start));
        if prose {
            candidates.extend(self.sentence_around(range));
            candidates.extend(self.paragraph_around(range));
        } else {
            if self.is_in_string(range.start) {
                candidates.extend(self.string_around(range).into_iter().flatten());
            }
            candidates.extend(self.brackets_around(range));
            if context.is_some() {
                candidates.extend(self.block_around(range));
            } else {
                candidates.extend(self.paragraph_around(range));
            }
        }
        candidates.push(self.lines_around(range));
        candidates.push(0..self.text.len_bytes());
        candidates
            .into_iter()
            .filter(|candidate| {
                candidate.start <= range.start
                    && candidate.end >= range.end
                    && candidate.len() > range.len()
            })
            .min_by_key(Range::len)
    }

    /// Whether `at` lies in a string: what is typed there would be a part
    /// of it. Where quotes hold no more than one character, such as in Rust,
    /// they are full, and the tokens tell as well.
    fn is_in_string(&mut self, at: usize) -> bool {
        let Some(context) = self.highlight.context(&self.text, at) else {
            return false;
        };
        context.kind == TokenKind::String
            || (context.region.language.definition().short_characters && self.is_in_quotes(at))
    }

    /// Whether `at` lies within the text of a string or beside one of its
    /// escapes. Two strings of Rust never touch each other.
    fn is_in_quotes(&mut self, at: usize) -> bool {
        let line = self.text.byte_to_line(at);
        let pieces = self.pieces(line).unwrap_or_default();
        pieces.iter().any(|(range, piece)| match piece {
            Piece::Text => range.start < at && at < range.end,
            Piece::Escape => range.start <= at && at <= range.end,
            Piece::Code => false,
        })
    }

    /// The tokens of `line`, which cover all of it, each with its place in
    /// the text and with what it is in a string.
    fn pieces(&mut self, line: usize) -> Option<Vec<(Range<usize>, Piece)>> {
        let mut tokens = self.line_tokens(line)?;
        if tokens.first().is_none_or(|first| first.start > 0) {
            tokens.insert(
                0,
                Token {
                    start: 0,
                    kind: TokenKind::Text,
                },
            );
        }
        let (start, end) = (self.text.line_to_byte(line), self.content_end(line));
        let ends = tokens.iter().skip(1).map(|token| start + token.start);
        let ends: Vec<usize> = ends.chain([end]).collect();
        let pieces = tokens.iter().zip(ends).map(|(token, end)| {
            let begin = start + token.start;
            let piece = match token.kind {
                TokenKind::String => Piece::Text,
                TokenKind::Keyword if self.char_at(begin) == Some('\\') => Piece::Escape,
                _ => Piece::Code,
            };
            (begin..end, piece)
        });
        Some(pieces.collect())
    }

    /// Where the string around `from` begins: back piece by piece, over the
    /// code that it takes in and over lines.
    fn string_start(&mut self, from: usize) -> Option<usize> {
        let mut at = from;
        'lines: loop {
            let line = self.text.byte_to_line(at);
            let pieces = self.pieces(line)?;
            for (index, (range, piece)) in pieces.iter().enumerate().rev() {
                if range.start >= at {
                    continue;
                }
                if *piece == Piece::Code {
                    let last = self.previous_boundary(at);
                    at = match self.char_at(last).and_then(opening) {
                        // `${…}` and `$(…)`, which can be longer than a token.
                        Some(_) => {
                            let open = self.matching_bracket(last)?;
                            (self.char_before(open) == Some('$')).then(|| open - 1)?
                        }
                        None => range.start,
                    };
                    continue 'lines;
                }
                at = range.start;
                // After an escape a string goes on, unless another one
                // begins, which only a look at the place tells.
                let goes_on = index > 0
                    && pieces[index - 1].1 == Piece::Escape
                    && !self.char_at(at).is_some_and(begins_string);
                if !goes_on && !self.is_in_string(at) {
                    return Some(at);
                }
            }
            // The line begins in the string.
            let previous = line.checked_sub(1).map(|line| self.content_end(line));
            match previous {
                Some(end) if from - end > MATCH_LIMIT => return None,
                Some(end) if self.is_in_string(end) => at = end,
                _ => return Some(at),
            }
        }
    }

    /// Where the string around `from` ends, as [`Self::string_start`].
    fn string_end(&mut self, from: usize) -> Option<usize> {
        let mut at = from;
        'lines: loop {
            let line = self.text.byte_to_line(at);
            let pieces = self.pieces(line)?;
            for (index, (range, piece)) in pieces.iter().enumerate() {
                if range.end <= at {
                    continue;
                }
                if *piece == Piece::Code {
                    let bracket = at + usize::from(self.char_at(at) == Some('$'));
                    at = match self.char_at(bracket).and_then(closing) {
                        Some(_) => self.matching_bracket(bracket)? + 1,
                        None => range.end,
                    };
                    continue 'lines;
                }
                at = range.end;
                let next = pieces.get(index + 1);
                let goes_on = next.is_none_or(|(_, next)| *next == Piece::Escape)
                    && !self.char_before(at).is_some_and(is_quote);
                if !goes_on && !self.is_in_string(at) {
                    return Some(at);
                }
            }
            if line + 1 == self.text.len_lines() {
                return Some(at);
            }
            let next = self.text.line_to_byte(line + 1);
            if next - from > MATCH_LIMIT {
                return None;
            }
            if !self.is_in_string(next) {
                return Some(at);
            }
            at = next;
        }
    }

    /// The string that holds `range`, with its quotes, and its inside.
    fn string_around(&mut self, range: &Range<usize>) -> Option<Vec<Range<usize>>> {
        let start = self.string_start(range.start)?;
        let end = self.string_end(range.start)?;
        if end < range.end {
            return None;
        }
        let inside = inside_quotes(&self.text.slice_to_string(start..end));
        let inside = inside.map(|inside| start + inside.start..start + inside.end);
        Some(std::iter::once(start..end).chain(inside).collect())
    }

    /// The inside of the innermost brackets around `range` and the
    /// brackets with it, counting only code with tokens.
    fn brackets_around(&self, range: &Range<usize>) -> Vec<Range<usize>> {
        let mut from = range.start;
        loop {
            if from == 0 {
                return Vec::new();
            }
            let at = self.previous_boundary(from);
            let mut stack: Vec<char> = Vec::new();
            let mut seen = 0;
            let mut open = None;
            self.code_characters_backward(at, false, &mut |index, character, code| {
                seen += 1;
                if seen > MATCH_LIMIT {
                    return true;
                }
                if !code {
                    return false;
                }
                if opening(character).is_some() {
                    stack.push(character);
                } else if closing(character).is_some() && stack.pop().is_none() {
                    open = Some(index);
                    return true;
                }
                false
            });
            let Some(open) = open else {
                return Vec::new();
            };
            match self.matching_bracket(open) {
                Some(close) if close >= range.end => {
                    let close_end = close + self.char_at(close).map_or(1, char::len_utf8);
                    return vec![open + 1..close, open..close_end];
                }
                // Brackets that close inside the range hold it not; look
                // further out.
                _ => from = open,
            }
        }
    }

    /// The whole lines of `range`, without the ending of the last one.
    fn lines_around(&self, range: &Range<usize>) -> Range<usize> {
        let (first, last) = self.text.touched_lines(range);
        self.text.line_to_byte(first)..self.content_end(last)
    }

    /// Whether `line` holds nothing but blanks.
    fn is_blank(&self, line: usize) -> bool {
        let start = self.text.line_to_byte(line);
        let end = self.content_end(line);
        self.blanks_of(line, end).len() == end - start
    }

    /// The lines around `range` indented as deep as its least indented line
    /// or deeper, without blank lines at either end.
    fn block_around(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let lines = self.lines_around(range);
        let first = self.text.byte_to_line(lines.start);
        let last = self.text.byte_to_line(lines.end);
        let depth = (first..=last)
            .filter(|&line| !self.is_blank(line))
            .map(|line| self.blanks_of(line, self.content_end(line)).len())
            .min()?;
        let deep = |line: usize| {
            self.is_blank(line) || self.blanks_of(line, self.content_end(line)).len() >= depth
        };
        let mut top = first;
        while top > 0 && deep(top - 1) {
            top -= 1;
        }
        while top < first && self.is_blank(top) {
            top += 1;
        }
        let mut bottom = last;
        while bottom + 1 < self.text.len_lines() && deep(bottom + 1) {
            bottom += 1;
        }
        while bottom > last && self.is_blank(bottom) {
            bottom -= 1;
        }
        Some(self.text.line_to_byte(top)..self.content_end(bottom))
    }

    /// The paragraph around `range`: the lines up to the blank lines before
    /// and after it.
    fn paragraph_around(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let lines = self.lines_around(range);
        let first = self.text.byte_to_line(lines.start);
        let last = self.text.byte_to_line(lines.end);
        if (first..=last).all(|line| self.is_blank(line)) {
            return None;
        }
        let mut top = first;
        while top > 0 && !self.is_blank(top - 1) {
            top -= 1;
        }
        let mut bottom = last;
        while bottom + 1 < self.text.len_lines() && !self.is_blank(bottom + 1) {
            bottom += 1;
        }
        Some(self.text.line_to_byte(top)..self.content_end(bottom))
    }

    /// The sentence around `range` in its paragraph: from after the end of
    /// the sentence before (a `.`, `!` or `?` and a blank) up to its own end,
    /// the mark included.
    fn sentence_around(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let paragraph = self.paragraph_around(range)?;
        let text = self.text.slice_to_string(paragraph.clone());
        let (from, to) = (range.start - paragraph.start, range.end - paragraph.start);
        let ends = |at: usize| {
            text[..at].ends_with(['.', '!', '?']) && text[at..].starts_with(char::is_whitespace)
        };
        let mut start = from;
        while start > 0 && !ends(start) {
            start -= text[..start].chars().next_back().map_or(1, char::len_utf8);
        }
        start += text[start..].len() - text[start..].trim_start().len();
        let mut end = to;
        while end < text.len() && !ends(end) {
            end += text[end..].chars().next().map_or(1, char::len_utf8);
        }
        (start < end).then(|| paragraph.start + start..paragraph.start + end)
    }
}
