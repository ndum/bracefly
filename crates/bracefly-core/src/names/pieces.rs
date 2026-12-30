//! A line taken apart into names, words of the language and signs, as far as the
//! names that it defines depend on them.

use crate::lang::Language;
use crate::lex::Token;
use crate::theme::TokenKind;

/// What a piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sort {
    Name,
    /// The name of a function where it is defined.
    Function,
    Keyword,
    /// A string or a part of one.
    Text,
    Number,
    /// A sign, or two that belong together.
    Sign,
}

/// A piece of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Piece<'a> {
    /// Where it begins in the line, in bytes.
    pub(super) at: usize,
    pub(super) text: &'a str,
    pub(super) sort: Sort,
}

impl Piece<'_> {
    pub(super) const fn end(&self) -> usize {
        self.at + self.text.len()
    }

    /// Whether it is this sign or this word of the language.
    pub(super) fn is(&self, text: &str) -> bool {
        self.text == text && matches!(self.sort, Sort::Sign | Sort::Keyword)
    }

    /// Whether it is one of these.
    pub(super) fn is_of(&self, texts: &[&str]) -> bool {
        texts.iter().any(|text| self.is(text))
    }

    pub(super) const fn is_name(&self) -> bool {
        matches!(self.sort, Sort::Name | Sort::Function)
    }
}

/// The signs that belong together.
const PAIRS: [&str; 18] = [
    "::", "->", "<-", "=>", ":=", "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "..", "+=", "-=",
    "*=", "/=",
];

pub(super) fn is_in_name(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

/// The pieces of `line` in `language`, whose `tokens` say what is what. Comments and
/// what stands before a definition to mark it are left out.
pub(super) fn pieces<'a>(line: &'a str, tokens: &[Token], language: Language) -> Vec<Piece<'a>> {
    // A type that the language has of its own is one of its words, and any other a name.
    let kind_of = |token: &Token, end: usize| match token.kind {
        TokenKind::Type if language.definition().reserves(&line[token.start..end]) => {
            TokenKind::Keyword
        }
        kind => kind,
    };
    let mut found = Vec::new();
    let ends = tokens.iter().skip(1).map(|token| token.start);
    let ends = ends.chain([line.len()]);
    // Where a mark ends, and where the brackets behind one begin.
    let (mut marked, mut given_from) = (None, None);
    // What stands before the first token has no colour.
    let first = tokens.first().map_or(line.len(), |token| token.start);
    if first > 0 {
        take_apart(line, 0..first, TokenKind::Text, &mut found);
    }
    for (token, end) in tokens.iter().zip(ends) {
        let begin = found.len();
        take_apart(line, token.start..end, kind_of(token, end), &mut found);
        // What a mark before a definition is given belongs to it.
        let is_given = |piece: &Piece<'_>| piece.at == token.start && piece.is("(");
        if marked == Some(token.start) && found.get(begin).is_some_and(is_given) {
            given_from = Some(begin);
        }
        marked = (token.kind == TokenKind::Metadata).then_some(end);
    }
    if let Some(from) = given_from {
        let end = behind_bracket(&found, from);
        found.drain(from..end);
    }
    found
}

/// Adds the pieces of the stretch `range` of `line`, which has one `kind`.
fn take_apart<'a>(
    line: &'a str,
    range: std::ops::Range<usize>,
    kind: TokenKind,
    found: &mut Vec<Piece<'a>>,
) {
    let stretch = &line[range.clone()];
    let sort = match kind {
        TokenKind::Comment | TokenKind::Metadata => return,
        TokenKind::String => Sort::Text,
        TokenKind::Number => Sort::Number,
        // An escape in a string.
        TokenKind::Keyword if stretch.starts_with('\\') => Sort::Text,
        TokenKind::Keyword => Sort::Keyword,
        TokenKind::Function => Sort::Function,
        TokenKind::Text | TokenKind::Property | TokenKind::Type | TokenKind::Call => Sort::Name,
    };
    if matches!(sort, Sort::Text | Sort::Number) {
        let blanks = stretch.len() - stretch.trim_start().len();
        if blanks < stretch.len() {
            found.push(Piece {
                at: range.start + blanks,
                text: stretch.trim(),
                sort,
            });
        }
        return;
    }
    let mut at = 0;
    while let Some(next) = stretch[at..].chars().next() {
        let rest = &stretch[at..];
        let (length, sort) = if is_in_name(next) {
            let length = rest.find(|own| !is_in_name(own)).unwrap_or(rest.len());
            let is_number = next.is_ascii_digit();
            (length, if is_number { Sort::Number } else { sort })
        } else if next.is_whitespace() {
            at += next.len_utf8();
            continue;
        } else {
            let pair = PAIRS.iter().find(|pair| rest.starts_with(**pair));
            (pair.map_or(next.len_utf8(), |pair| pair.len()), Sort::Sign)
        };
        found.push(Piece {
            at: range.start + at,
            text: &rest[..length],
            sort,
        });
        at += length;
    }
}

/// The place behind the bracket that closes the one at `open` of `pieces`; that
/// of the end when the line has none.
pub(super) fn behind_bracket(pieces: &[Piece<'_>], open: usize) -> usize {
    let mut depth = 0_usize;
    for (index, piece) in pieces.iter().enumerate().skip(open) {
        if piece.sort != Sort::Sign {
            continue;
        }
        match piece.text {
            "(" | "[" | "{" | "<" => depth += 1,
            ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return index + 1;
        }
    }
    pieces.len()
}
