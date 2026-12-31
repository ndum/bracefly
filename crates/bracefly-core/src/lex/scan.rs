//! Helpers that several lexers share: classes of bytes, runs, numbers, and
//! quoted strings with their escapes (escapes are keywords).

use super::Tokens;
use crate::theme::TokenKind;

/// How far the lexers look ahead in a line for what decides a token, so
/// that a long line costs time in proportion to its length. A line can ask for
/// it at each of its brackets.
pub(super) const LOOKAHEAD: usize = 128;

/// `count` as a number in the state of a line, which has a few bits for it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a state holds a few frames"
)]
pub(super) const fn few(count: usize) -> u32 {
    count as u32
}

/// The end of the window that a look-ahead from `at` may read.
pub(super) fn ahead(bytes: &[u8], at: usize) -> usize {
    bytes.len().min(at.saturating_add(LOOKAHEAD))
}

/// Where the first `sign`, one of ASCII, stands in the `window` of `bytes`. A search without
/// one goes to the end of the line, and a line can have as many places to begin one as it
/// has characters.
pub(super) fn first(bytes: &[u8], window: std::ops::Range<usize>, sign: u8) -> Option<usize> {
    let start = window.start;
    let found = bytes.get(window)?.iter().position(|byte| *byte == sign)?;
    Some(start + found)
}

/// Whether `byte` may start a name: an ASCII letter, `_`, or a byte of a
/// character outside ASCII, which the lexers take for a letter.
pub(super) const fn is_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80
}

/// Whether `byte` may continue a name.
pub(super) const fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// The end of the run of bytes from `at` on that pass `test`.
pub(super) fn run_end(bytes: &[u8], at: usize, test: impl Fn(u8) -> bool) -> usize {
    bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|&byte| !test(byte)))
        .map_or(bytes.len().max(at), |length| at + length)
}

/// The first byte from `at` on that is neither a space nor a tab.
pub(super) fn skip_blanks(bytes: &[u8], at: usize) -> usize {
    run_end(bytes, at, |byte| byte == b' ' || byte == b'\t')
}

/// `text` up to the blanks at its end. Unicode knows more of them, which names of these
/// languages can hold, so that whoever took those as well could go over them for each name.
pub(super) fn before_blanks(text: &str) -> &str {
    text.trim_end_matches([' ', '\t'])
}

/// The end of the name that starts at `at`.
pub(super) fn name_end(bytes: &[u8], at: usize) -> usize {
    run_end(bytes, at, is_name_byte)
}

/// The end of the entity of HTML whose `&` is at `at`, such as `&amp;`, if one is
/// there.
pub(super) fn entity_end(bytes: &[u8], at: usize) -> Option<usize> {
    let end = run_end(bytes, at + 1, |byte| {
        byte.is_ascii_alphanumeric() || byte == b'#'
    });
    (end > at + 1 && bytes.get(end) == Some(&b';')).then_some(end + 1)
}

/// Whether `word` is a constant in capitals: two characters or more, a capital
/// first, and no small letter.
pub(crate) fn is_constant(word: &str) -> bool {
    word.len() >= 2
        && word.as_bytes()[0].is_ascii_uppercase()
        && word
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

/// The end of the number that starts at `at` with a digit, or with a point
/// before a digit: digits, letters and underscores (prefixes, suffixes and
/// hexadecimal digits), one point before a digit, and a sign after an
/// exponent.
pub(super) fn number_end(bytes: &[u8], at: usize) -> usize {
    let hexadecimal =
        bytes.get(at) == Some(&b'0') && matches!(bytes.get(at + 1), Some(b'x' | b'X'));
    // Only digits, underscores and the point so far: an `e` may start an
    // exponent and a point a fraction.
    let mut plain = true;
    let mut point = false;
    let mut end = at;
    while let Some(&byte) = bytes.get(end) {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            end += 1;
            if plain
                && !hexadecimal
                && matches!(byte, b'e' | b'E')
                && matches!(bytes.get(end), Some(b'+' | b'-'))
                && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
            {
                end += 1;
            }
            plain = plain && (byte.is_ascii_digit() || byte == b'_');
        } else if byte == b'.'
            && plain
            && !point
            && !hexadecimal
            && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
        {
            point = true;
            end += 1;
        } else {
            break;
        }
    }
    end
}

/// The length of the escape that starts with the backslash at `at`: the
/// backslash and the character after it, with the digits of the `\x`, `\u`
/// and `\U` forms.
pub(super) fn escape_len(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let hex_digits = |from: usize, most: usize| {
        bytes.get(from..).map_or(0, |rest| {
            rest.iter()
                .take(most)
                .take_while(|byte| byte.is_ascii_hexdigit())
                .count()
        })
    };
    match bytes.get(at + 1) {
        None => 1,
        Some(b'x') => 2 + hex_digits(at + 2, 2),
        Some(b'u') if bytes.get(at + 2) == Some(&b'{') => {
            first(bytes, at + 3..ahead(bytes, at + 3), b'}').map_or(3, |close| close + 1 - at)
        }
        Some(b'u') => 2 + hex_digits(at + 2, 4),
        Some(b'U') => 2 + hex_digits(at + 2, 8),
        Some(_) => 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8),
    }
}

/// Where the string whose inside starts at `from` ends: after the closing
/// `quote`, or at the end of the text; and whether the quote closed it. A
/// backslash escapes the byte after it when `escapes` is set.
pub(super) fn quoted_end(bytes: &[u8], from: usize, quote: &[u8], escapes: bool) -> (usize, bool) {
    let mut at = from;
    while at < bytes.len() {
        if escapes && bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at..].starts_with(quote) {
            return (at + quote.len(), true);
        } else {
            at += 1;
        }
    }
    (bytes.len(), false)
}

/// Marks `range` of `text`, which starts at byte `base` of its line, as
/// `kind`, and the escapes inside it as keywords when `escapes` is set.
pub(super) fn mark_quoted(
    text: &str,
    base: usize,
    range: std::ops::Range<usize>,
    kind: TokenKind,
    escapes: bool,
    tokens: &mut Tokens,
) {
    if range.is_empty() {
        return;
    }
    tokens.mark(base + range.start, kind);
    if escapes {
        let bytes = text.as_bytes();
        let mut at = range.start;
        while at < range.end {
            if bytes[at] == b'\\' {
                let end = (at + escape_len(text, at)).min(range.end);
                tokens.mark(base + at, TokenKind::Keyword);
                tokens.mark(base + end, kind);
                at = end;
            } else {
                at += 1;
            }
        }
    }
    tokens.mark(base + range.end, TokenKind::Text);
}

/// Marks the signs of a tag from `start` on and the name behind them, which stands in
/// `name`: one that begins with a capital is that of a component, and so of a type.
pub(super) fn mark_tag(
    text: &str,
    base: usize,
    start: usize,
    name: std::ops::Range<usize>,
    tokens: &mut Tokens,
) {
    let is_component = text[name.clone()].starts_with(char::is_uppercase);
    let end = if is_component { name.start } else { name.end };
    tokens.span(base + start..base + end, TokenKind::Keyword);
    if is_component {
        tokens.span(base + name.start..base + name.end, TokenKind::Type);
    }
}

/// The end of the bracket group that opens at `at`, after its closing
/// bracket, if it closes in the line, not too far ahead.
pub(super) fn group_end(bytes: &[u8], at: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0;
    for (index, &byte) in bytes.iter().enumerate().take(ahead(bytes, at)).skip(at) {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(index + 1);
            }
        }
    }
    None
}

/// The 32-bit FNV-1a hash of `bytes`, which the shell lexer keeps of the word
/// that ends a here-document.
pub(super) fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash: u32, &byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// The innermost open bracket, which some lexers keep from line to line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bracket {
    /// None, or not known.
    None,
    /// `{`.
    Brace,
    /// `(`.
    Paren,
    /// `[`.
    Square,
    /// `<` of generic arguments, never kept from line to line.
    Angle,
}

impl Bracket {
    /// The two bits that keep the bracket in a state.
    pub(super) const fn bits(self) -> u32 {
        match self {
            Self::None | Self::Angle => 0,
            Self::Brace => 1,
            Self::Paren => 2,
            Self::Square => 3,
        }
    }

    /// The bracket of two bits of a state.
    pub(super) const fn from_bits(bits: u32) -> Self {
        match bits & 3 {
            1 => Self::Brace,
            2 => Self::Paren,
            3 => Self::Square,
            _ => Self::None,
        }
    }
}

/// How many open brackets of a line have a place without a list of their own.
const USUAL: usize = 16;

/// The open brackets of a line, on top of the innermost one from the lines
/// before; brackets closed beyond that one leave the outer ones unknown.
#[derive(Debug)]
pub(super) struct Brackets {
    /// The outermost ones.
    outer: [Bracket; USUAL],
    /// Those inside them, of a line with more.
    inner: Vec<Bracket>,
    /// How many are open.
    count: usize,
}

impl Brackets {
    /// The brackets of a line whose innermost open bracket from the lines
    /// before is `outer`.
    pub(super) const fn new(outer: Bracket) -> Self {
        Self {
            outer: [outer; USUAL],
            inner: Vec::new(),
            count: match outer {
                Bracket::None => 0,
                _ => 1,
            },
        }
    }

    /// Opens `bracket`.
    pub(super) fn open(&mut self, bracket: Bracket) {
        match self.outer.get_mut(self.count) {
            Some(place) => *place = bracket,
            None => self.inner.push(bracket),
        }
        self.count += 1;
    }

    /// Takes the innermost bracket away.
    fn pop(&mut self) {
        if self.count > USUAL {
            self.inner.pop();
        }
        self.count = self.count.saturating_sub(1);
    }

    /// Closes the innermost bracket, and generic arguments left open inside
    /// it.
    pub(super) fn close(&mut self, bracket: Bracket) {
        if bracket != Bracket::Angle {
            self.drop_angles();
        }
        self.pop();
    }

    /// Closes generic arguments, if they are innermost.
    pub(super) fn close_angle(&mut self) -> bool {
        let is_angle = self.innermost() == Bracket::Angle;
        if is_angle {
            self.pop();
        }
        is_angle
    }

    /// Forgets the generic arguments left open, as at the end of a
    /// statement.
    pub(super) fn drop_angles(&mut self) {
        while self.innermost() == Bracket::Angle {
            self.pop();
        }
    }

    /// The innermost open bracket.
    pub(super) fn innermost(&self) -> Bracket {
        let last = self.inner.last();
        let last = last.or_else(|| self.outer.get(self.count.wrapping_sub(1)));
        last.copied().unwrap_or(Bracket::None)
    }

    /// The innermost bracket to keep for the next line: generic arguments
    /// do not reach it.
    pub(super) fn kept(&self) -> Bracket {
        let outer = &self.outer[..self.count.min(USUAL)];
        let mut all = outer.iter().chain(&self.inner).rev();
        let kept = all.find(|bracket| **bracket != Bracket::Angle);
        kept.copied().unwrap_or(Bracket::None)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bracket, Brackets, USUAL};

    /// A line with more open brackets than there are places for goes on as
    /// one with a few.
    #[test]
    fn brackets_close_in_the_order_in_which_they_opened() {
        for count in [1, USUAL - 1, USUAL, USUAL + 1, 3 * USUAL] {
            let mut brackets = Brackets::new(Bracket::Brace);
            let kinds = [Bracket::Paren, Bracket::Square, Bracket::Brace];
            let opened: Vec<_> = kinds.into_iter().cycle().take(count).collect();
            for bracket in &opened {
                brackets.open(*bracket);
            }
            brackets.open(Bracket::Angle);
            assert_eq!(brackets.innermost(), Bracket::Angle);
            assert_eq!(brackets.kept(), opened[count - 1]);
            for bracket in opened.iter().rev() {
                brackets.drop_angles();
                assert_eq!(brackets.innermost(), *bracket);
                brackets.open(Bracket::Angle);
                brackets.close(*bracket);
            }
            // The one from the lines before, and then nothing is known.
            assert_eq!(brackets.innermost(), Bracket::Brace);
            brackets.close(Bracket::Brace);
            brackets.close(Bracket::Brace);
            assert_eq!(brackets.innermost(), Bracket::None);
            brackets.open(Bracket::Paren);
            assert_eq!(brackets.kept(), Bracket::Paren);
            assert!(!brackets.close_angle());
        }
    }
}
