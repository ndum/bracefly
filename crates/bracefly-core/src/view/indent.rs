//! Indentation as the user types. Enter keeps the indentation of the line, and
//! adds one level after an opening bracket at the end of the line, a tag of
//! HTML, XML or JSX left open, and what opens a block without a bracket (see
//! [`Blocks`]): a line of YAML or Python ending in `:`, the shell's `then`,
//! `do`, `else` and `{`, and the like in Ruby and Lua. Enter between a pair
//! puts the closing one on its own line. A closing bracket typed at the start
//! of a line goes back one level, to the indentation of the line with its
//! opening bracket, and so do the words that end a block, such as the shell's
//! `fi`, `done`, `esac` and `else`, as the only word of a line once Enter, a
//! blank or the sign that belongs to them follows, so that a command such as
//! `find` keeps its place. Only code counts: a bracket in a string or a comment
//! opens nothing. Without tokens every bracket counts, also in plain text.
//!
//! A line that gets a level more or less is written the way the text is
//! indented, whatever stood there; one that keeps its indentation gets the same
//! blanks.

use super::TextView;
use super::pairs::{MATCH_LIMIT, closing, opening};
use crate::editorconfig::Properties;
use crate::frame::Viewport;
use crate::history::{Caret, EditKind};
use crate::indentation::{Indentation, Level, split};
use crate::lang::{Blocks, Tags};
use crate::lex::{Token, kind_at};
use crate::theme::TokenKind;

/// The longest line in which a word that ends a block is looked for.
const WORD_LINE: usize = 512;

/// The elements of HTML that have no closing tag.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Whether `code`, a line with `tags` up to the `>` that ends it, ends with
/// an opening tag that is not closed in it: neither self-closing, nor a void
/// element of HTML, nor followed by its closing tag.
fn tag_left_open(code: &str, tokens: &[Token], tags: Tags) -> bool {
    if code.ends_with("/>") {
        return false;
    }
    // The last tag of the line: a keyword token that starts with `<`.
    let Some(open) = tokens
        .iter()
        .rev()
        .find(|token| {
            token.kind == TokenKind::Keyword
                && token.start < code.len()
                && code[token.start..].starts_with('<')
        })
        .map(|token| token.start)
    else {
        return false;
    };
    let tag = &code[open + 1..];
    if tag.starts_with(['/', '!', '?']) {
        return false;
    }
    let name: String = tag
        .chars()
        .take_while(|character| character.is_alphanumeric() || matches!(character, '-' | ':' | '.'))
        .collect();
    let is_void = VOID_ELEMENTS.contains(&name.to_ascii_lowercase().as_str());
    match tags {
        Tags::Html => !name.is_empty() && !is_void,
        Tags::Jsx => !name.is_empty() || tag == ">",
        Tags::Xml | Tags::None => !name.is_empty(),
    }
}

impl TextView {
    /// How the text is indented: as the user chose it for the file, and else
    /// as its `.editorconfig` files, its lines or its language have it.
    pub(crate) fn indentation(&self) -> Indentation {
        let chosen = self.level.filter(|level| level.suits(self.language()));
        chosen.map_or(self.indentation, |level| self.indentation.with(level))
    }

    /// The cells from one tab stop to the next.
    pub(super) fn tab_width(&self) -> usize {
        self.indentation().tab_width()
    }

    /// One level of indentation as the text has it without a choice of the
    /// user.
    pub(crate) const fn own_level(&self) -> Level {
        self.indentation.level()
    }

    /// One level of indentation, while the user has it otherwise.
    pub(crate) const fn chosen_level(&self) -> Option<Level> {
        self.level
    }

    /// Indents with `level` from now on, as the user has it for the file; the
    /// text stays as it is.
    pub(crate) fn choose_level(&mut self, level: Level) {
        self.reindent(|view| view.level = (level != view.own_level()).then_some(level));
    }

    /// What the `.editorconfig` files and the settings say of the file.
    pub(crate) const fn properties(&self) -> &Properties {
        &self.properties
    }

    /// Takes what the `.editorconfig` files and the settings say of the file
    /// now.
    pub(crate) fn set_properties(&mut self, properties: Properties) {
        self.take_properties(properties);
        self.detect_indentation();
    }

    /// Finds out how the text is indented, after its text, its language or what
    /// is said of its file changed.
    pub(super) fn detect_indentation(&mut self) {
        let found = Indentation::of(&self.text, self.language(), &self.properties);
        self.reindent(|view| view.indentation = found);
    }

    /// Runs `change`, after which tabs can show in another width.
    fn reindent(&mut self, change: impl FnOnce(&mut Self)) {
        let width = self.tab_width();
        change(self);
        if self.tab_width() != width {
            self.forget_goals();
        }
    }

    /// The tokens of `line`, its state made known first; `None` without
    /// tokens.
    pub(super) fn line_tokens(&mut self, line: usize) -> Option<Vec<Token>> {
        if !self.highlight.has_tokens(&self.text) {
            return None;
        }
        self.highlight.prepare(&self.text, line);
        let mut state = self.highlight.state_at(line)?;
        Some(self.highlight.lex_from(&self.text, line, &mut state))
    }

    /// Handles Enter for the cursor in the fields: the new line keeps the
    /// indentation of the line where the replaced range starts, one level more
    /// after what opens a block, and the closing half of a pair after the
    /// cursor goes to a line of its own.
    pub(super) fn enter(&mut self, viewport: &Viewport) -> bool {
        self.outdent_word(None, viewport);
        let mut range = self.selection_or_cursor();
        let line = self.text.byte_to_line(range.start);
        let blanks = self.blanks_of(line, range.start);
        let (deeper, split) = self.opens_block(range.start, range.end);
        if split {
            // The closing half begins its line, without blanks before it.
            while self.char_at(range.end).is_some_and(char::is_whitespace) {
                range.end = self.next_cluster(range.end);
            }
        }
        let ending = self.ending();
        let mut text = if deeper {
            format!("{ending}{}", self.indentation().deeper(&blanks))
        } else {
            format!("{ending}{blanks}")
        };
        let cursor = range.start + text.len();
        if split {
            text.push_str(ending);
            text.push_str(&blanks);
        }
        let caret = Caret {
            cursor,
            anchor: None,
        };
        self.replace_with_caret(range, &text, EditKind::Other, caret, viewport);
        true
    }

    /// Whether the code before `at` on its line opens a block, so that the
    /// new line goes one level deeper, and whether the text from `after` on
    /// starts with what closes it, which then goes to a line of its own.
    fn opens_block(&mut self, at: usize, after: usize) -> (bool, bool) {
        let Some(context) = self.highlight.context(&self.text, at) else {
            return self.opens_bracket(at, after);
        };
        let language = context.region.language;
        if language.is_prose() {
            return (false, false);
        }
        let line = self.text.byte_to_line(at);
        let Some(tokens) = self.line_tokens(line) else {
            return (false, false);
        };
        let start = self.text.line_to_byte(line);
        let before = self.text.slice_to_string(start..at);
        // The code before the cursor: without a comment at its end and
        // without blanks.
        let mut code_end = before.len();
        while code_end > 0 {
            let last = before[..code_end].chars().next_back().unwrap_or(' ');
            let at_last = code_end - last.len_utf8();
            if last.is_whitespace() || kind_at(&tokens, at_last) == TokenKind::Comment {
                code_end = at_last;
            } else {
                break;
            }
        }
        let code = &before[..code_end];
        let Some(last) = code.chars().next_back() else {
            return (false, false);
        };
        let last_kind = kind_at(&tokens, code_end - last.len_utf8());
        if matches!(last_kind, TokenKind::String | TokenKind::Comment) {
            return (false, false);
        }
        let rest_end = self.content_end(self.text.byte_to_line(after));
        let rest = self.text.slice_to_string(after..rest_end.max(after));
        let rest = rest.trim_start();
        if let Some(close) = closing(last) {
            return (true, rest.starts_with(close));
        }
        let Blocks { tags, .. } = language.definition().blocks;
        if tags != Tags::None && last == '>' && last_kind == TokenKind::Keyword {
            let open = tag_left_open(code, &tokens, tags);
            return (open, open && rest.starts_with("</"));
        }
        let blocks = &language.definition().blocks;
        let open = blocks.begins(code, &tokens);
        let in_braces = blocks.splits_braces && code.contains('{') && rest.starts_with('}');
        (open, open && in_braces)
    }

    /// As [`Self::opens_block`] without tokens: only a bracket opens a block
    /// there, wherever it stands.
    fn opens_bracket(&self, at: usize, after: usize) -> (bool, bool) {
        let line = self.text.byte_to_line(at);
        // The line can have any length; its blanks at `at` are few.
        let start = at.saturating_sub(MATCH_LIMIT);
        let start = self.text.floor_char_boundary(start);
        let start = start.max(self.text.line_to_byte(line));
        let before = self.text.slice_to_string(start..at);
        let Some(close) = before.trim_end().chars().next_back().and_then(closing) else {
            return (false, false);
        };
        let end = self.content_end(self.text.byte_to_line(after));
        let end = end.min(self.text.floor_char_boundary(after + MATCH_LIMIT));
        let rest = self.text.slice_to_string(after..end);
        (true, rest.trim_start().starts_with(close))
    }

    /// Types the closing bracket `character` at the start of a line one level
    /// back, at the indentation of the line with its opening bracket; returns
    /// whether it did.
    pub(super) fn type_closing_bracket(&mut self, character: char, viewport: &Viewport) -> bool {
        let Some(open) = opening(character) else {
            return false;
        };
        if self.selection().is_some() {
            return false;
        }
        let line = self.text.byte_to_line(self.cursor);
        let start = self.text.line_to_byte(line);
        let blanks = self.blanks_of(line, self.cursor);
        if start + blanks.len() != self.cursor || blanks.is_empty() {
            return false;
        }
        let context = self.highlight.context(&self.text, self.cursor);
        if context.is_some_and(|context| {
            context.in_string_or_comment() || context.region.language.is_prose()
        }) {
            return false;
        }
        let indentation = self.indentation();
        let target = match self.unmatched_opening(self.cursor, open, character) {
            Some(at) => {
                let line = self.text.byte_to_line(at);
                self.blanks_of(line, at)
            }
            None if context.is_some() => indentation.less_deep(&blanks),
            // A character that closes nothing is one like any other.
            None => return false,
        };
        if indentation.cell_after(&target) >= indentation.cell_after(&blanks) {
            return false;
        }
        let text = format!("{target}{character}");
        self.replace(start..self.cursor, &text, EditKind::Typing, viewport);
        true
    }

    /// The opening bracket `open` before `before` that no `close` after it
    /// matches, counting only code.
    fn unmatched_opening(&self, before: usize, open: char, close: char) -> Option<usize> {
        if before == 0 {
            return None;
        }
        let from = self.previous_boundary(before);
        let mut depth = 0_usize;
        let mut seen = 0_usize;
        let mut found = None;
        self.code_characters_backward(from, false, &mut |index, character, code| {
            seen += 1;
            if seen > MATCH_LIMIT {
                return true;
            }
            if !code {
                return false;
            }
            if character == close {
                depth += 1;
            } else if character == open {
                if depth == 0 {
                    found = Some(index);
                    return true;
                }
                depth -= 1;
            }
            false
        });
        found
    }

    /// Takes the line back one level when a word that ends a block, such as the
    /// shell's `fi`, stands before the cursor as the only word of its line,
    /// unless it already lies less deep than the line before. Runs before
    /// `typed` is typed after it, or Enter for `None`.
    pub(super) fn outdent_word(&mut self, typed: Option<char>, viewport: &Viewport) {
        let line = self.text.byte_to_line(self.cursor);
        let start = self.text.line_to_byte(line);
        if self.cursor - start > WORD_LINE || self.selection().is_some() {
            return;
        }
        let content = self.text.slice_to_string(start..self.cursor);
        let (blanks, word) = split(&content);
        if blanks.is_empty() || !word.starts_with(|first: char| first.is_ascii_lowercase()) {
            return;
        }
        let end = self.content_end(line);
        if end - start > WORD_LINE {
            return;
        }
        let Some(context) = self.highlight.context(&self.text, start + blanks.len()) else {
            return;
        };
        let blocks = &context.region.language.definition().blocks;
        let rest = self.text.slice_to_string(self.cursor..end);
        if !blocks.ends_with(word, typed, &rest) {
            return;
        }
        let Some(tokens) = self.line_tokens(line) else {
            return;
        };
        if kind_at(&tokens, blanks.len()) != TokenKind::Keyword {
            return;
        }
        // The line before with text decides whether the word lies at its
        // level still.
        let previous = (0..line).rev().find(|&other| {
            let other_start = self.text.line_to_byte(other);
            self.content_end(other)
                > other_start + self.blanks_of(other, self.content_end(other)).len()
        });
        let indentation = self.indentation();
        let cell = indentation.cell_after(blanks);
        if let Some(previous) = previous {
            let before =
                indentation.cell_after(&self.blanks_of(previous, self.content_end(previous)));
            let from = self.text.line_to_byte(previous);
            let to = self.content_end(previous).min(from + WORD_LINE);
            let to = self.text.floor_char_boundary(to);
            let goes_on = || blocks.goes_on_from(&self.text.slice_to_string(from..to));
            if cell < before || (cell == before && goes_on()) {
                return;
            }
        }
        let text = format!("{}{word}", indentation.less_deep(blanks));
        self.replace(start..self.cursor, &text, EditKind::Typing, viewport);
    }
}

#[cfg(test)]
mod tests;
