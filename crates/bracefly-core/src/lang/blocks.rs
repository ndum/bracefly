//! What opens and what ends a block in the languages whose blocks do not stand
//! in brackets alone: the colon of Python and YAML, the words of the shell, of
//! Ruby and of Lua, the parameters behind the brace of a closure, the targets
//! of a Makefile, and the tags of HTML and XML.

use crate::lex::{Token, kind_at};
use crate::theme::TokenKind;

/// What can stand behind the word that ends a block, where the brackets
/// around the block can close behind it.
pub(super) const BEHIND_BRACKETS: &str = " ;),].}";

/// Whether tags open blocks in a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tags {
    /// It has none.
    None,
    /// Those of HTML, some of which have no closing tag.
    Html,
    /// Those of XML, which all have one.
    Xml,
    /// Those of JSX: they all have one too, also where HTML has none, as in
    /// `<Link>`, and one without a name holds several elements.
    Jsx,
}

/// What opens and what ends a block of a language beside the brackets.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blocks {
    /// The signs at the end of a line that open one.
    pub(super) signs: &'static [&'static str],
    /// The keywords at the end of a line that open one.
    pub(super) words: &'static [&'static str],
    /// Whether a line opens one in another way.
    pub(super) opens: fn(&Line) -> bool,
    /// The words that end one or begin its next part, so that they go back a
    /// level.
    pub(super) ends: &'static [&'static str],
    /// The characters that show, typed behind such a word, that it is whole.
    pub(super) behind: &'static str,
    /// Whether the brackets around a block can close behind such a word.
    pub(super) in_brackets: bool,
    /// The words that begin a line with whose statement such a word goes on
    /// at the same level: `else` after a `when`, or after an `if` with its
    /// block in the same line.
    pub(super) goes_on: &'static [&'static str],
    /// Whether the brace of a closure stands before what opens its block, so
    /// that the brace behind the cursor closes it.
    pub(crate) splits_braces: bool,
    pub(crate) tags: Tags,
}

impl Blocks {
    /// Those of a language whose blocks stand in brackets.
    pub(super) const NONE: Self = Self {
        signs: &[],
        words: &[],
        opens: |_| false,
        ends: &[],
        behind: " ;",
        in_brackets: false,
        goes_on: &[],
        splits_braces: true,
        tags: Tags::None,
    };

    /// Whether `code`, a line up to the cursor without the blanks at its end,
    /// with its `tokens`, opens a block without a bracket at the end.
    pub(crate) fn begins(&self, code: &str, tokens: &[Token]) -> bool {
        let line = Line { code, tokens };
        self.signs.iter().any(|sign| code.ends_with(sign))
            || line.ends_with_word(self.words)
            || (self.opens)(&line)
    }

    /// Whether `word`, all that stands on a line before the cursor, ends a
    /// block when `typed` comes behind it, or Enter for `None`; `rest` is what
    /// stands behind the cursor.
    pub(crate) fn ends_with(&self, word: &str, typed: Option<char>, rest: &str) -> bool {
        let closes = |character: char| self.in_brackets && ")]},;".contains(character);
        let word = word.trim_end_matches(closes);
        rest.trim_matches(closes).trim().is_empty()
            && (self.in_brackets || rest.is_empty())
            && self.ends.contains(&word)
            && typed.is_none_or(|typed| self.behind.contains(typed))
    }

    /// Whether a word that ends a block goes on with the statement of the
    /// line `before` it, which lies at the same level.
    pub(crate) fn goes_on_from(&self, before: &str) -> bool {
        let first = before.trim_start().split([' ', ':', '(']).next();
        first.is_some_and(|first| self.goes_on.contains(&first))
    }
}

/// A line up to the cursor, without the blanks at its end.
pub(crate) struct Line<'a> {
    pub(super) code: &'a str,
    tokens: &'a [Token],
}

impl Line<'_> {
    /// Whether the keyword `word` stands at `at`.
    pub(super) fn has_keyword_at(&self, at: usize, word: &str) -> bool {
        let is_part = |character: char| character.is_alphanumeric() || character == '_';
        self.code[at..].starts_with(word)
            && !self.code[..at].ends_with(is_part)
            && !self.code[at + word.len()..].starts_with(is_part)
            && self.kind_at(at) == TokenKind::Keyword
    }

    /// Whether it ends with one of `words` as a keyword.
    pub(super) fn ends_with_word(&self, words: &[&str]) -> bool {
        words.iter().any(|word| {
            self.code
                .strip_suffix(word)
                .is_some_and(|before| self.has_keyword_at(before.len(), word))
        })
    }

    /// The first place from `at` on that is no blank.
    pub(super) fn first_after(&self, at: usize) -> usize {
        self.code.len() - self.code[at..].trim_start().len()
    }

    /// The kind of what stands at `at`.
    pub(super) fn kind_at(&self, at: usize) -> TokenKind {
        kind_at(self.tokens, at)
    }
}
