//! The counts that every chunk and every node of the rope keeps.

use std::ops::Add;

use crate::unicode;

/// How many bytes are counted together, at most 255, so that each of their
/// numbers fits a byte and the compiler counts many bytes at once.
pub(super) const BLOCK: usize = if cfg!(test) { 8 } else { 64 };

/// How evenly the characters of a piece of text lie in a line. A walk along a
/// very long line passes over whole nodes of the rope by the number of their
/// characters where they lie evenly enough for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Evenness {
    /// There is a tab or a line feed among them.
    Uneven,
    /// Each takes a column as people count them.
    InColumns,
    /// Each takes a cell of its own, too, whatever stands around the text.
    #[default]
    InCells,
}

impl Evenness {
    /// That of `text`, which has no line feed; `is_ascii` says whether every
    /// character is a byte.
    fn of(text: &str, is_ascii: bool) -> Self {
        // Without a way out in the middle, so that the compiler can look at
        // many bytes at once.
        #[expect(clippy::needless_bitwise_bool, reason = "neither side is worth a jump")]
        let is_control = |byte: u8| (byte < b' ') | (byte == 0x7F);
        let bytes = text.bytes();
        if bytes.fold(false, |any, byte| any | is_control(byte)) {
            return if text.contains('\t') {
                Self::Uneven
            } else {
                Self::InColumns
            };
        }
        let mut rest = if is_ascii { "" } else { text };
        while let Some(at) = rest.bytes().position(|byte| !byte.is_ascii()) {
            let mut characters = rest[at..].chars();
            if !characters.next().is_some_and(unicode::is_simple) {
                return Self::InColumns;
            }
            rest = characters.as_str();
        }
        Self::InCells
    }
}

/// What the rope counts for a piece of text.
///
/// Every node of the rope holds the summary of the text below it, so that a
/// position given in one unit can be turned into another one by a walk from
/// the root to a single leaf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextSummary {
    /// The length in bytes of UTF-8.
    pub bytes: usize,
    /// The number of characters (Unicode scalar values).
    pub chars: usize,
    /// The length in UTF-16 code units, which the system text interfaces and
    /// language servers count in.
    pub utf16: usize,
    /// The number of line feeds (`\n`). A CRLF ends its line through its line
    /// feed; a carriage return alone is no line break.
    pub line_feeds: usize,
    /// How many of the line feeds come right after a carriage return.
    pub crlfs: usize,
    /// Whether the text starts with a line feed and whether it ends with a
    /// carriage return, for a CRLF that two pieces share.
    starts_with_feed: bool,
    ends_with_return: bool,
    /// How evenly its characters lie in a line.
    pub(super) evenness: Evenness,
}

impl TextSummary {
    /// Counts `text`.
    #[must_use]
    pub fn of(text: &str) -> Self {
        let bytes = text.as_bytes();
        let ([Some(&first), Some(&last)], Some(rest)) =
            ([bytes.first(), bytes.last()], bytes.get(1..))
        else {
            return Self::default();
        };
        // Every byte that does not continue a UTF-8 sequence starts a
        // character, and the lead byte of a four-byte sequence one outside
        // the Basic Multilingual Plane, which takes two UTF-16 code units.
        #[expect(clippy::needless_bitwise_bool, reason = "neither side is worth a jump")]
        let count = |byte: u8, before: u8| {
            let is_feed = byte == b'\n';
            [
                u8::from(byte & 0xC0 != 0x80),
                u8::from(byte >= 0xF0),
                u8::from(is_feed),
                u8::from(is_feed & (before == b'\r')),
            ]
        };
        let mut counts = count(first, 0).map(usize::from);
        // Each block with the bytes that come before its own.
        for (before, block) in bytes.chunks(BLOCK).zip(rest.chunks(BLOCK)) {
            let mut found = [0_u8; 4];
            for (&before, &byte) in before.iter().zip(block) {
                let [chars, beyond_bmp, line_feeds, crlfs] = count(byte, before);
                found[0] += chars;
                found[1] += beyond_bmp;
                found[2] += line_feeds;
                found[3] += crlfs;
            }
            for (count, found) in counts.iter_mut().zip(found) {
                *count += usize::from(found);
            }
        }
        let [chars, beyond_bmp, line_feeds, crlfs] = counts;
        Self {
            bytes: bytes.len(),
            chars,
            utf16: chars + beyond_bmp,
            line_feeds,
            crlfs,
            starts_with_feed: first == b'\n',
            ends_with_return: last == b'\r',
            // Most chunks have a line feed, and that is all to know then.
            evenness: if line_feeds > 0 {
                Evenness::Uneven
            } else {
                Evenness::of(text, chars == bytes.len())
            },
        }
    }
}

/// The counts of two pieces of text, the second one right after the first.
impl Add for TextSummary {
    type Output = Self;

    fn add(self, next: Self) -> Self {
        let is_shared = self.ends_with_return && next.starts_with_feed;
        Self {
            bytes: self.bytes + next.bytes,
            chars: self.chars + next.chars,
            utf16: self.utf16 + next.utf16,
            line_feeds: self.line_feeds + next.line_feeds,
            crlfs: self.crlfs + next.crlfs + usize::from(is_shared),
            starts_with_feed: if self.bytes == 0 {
                next.starts_with_feed
            } else {
                self.starts_with_feed
            },
            ends_with_return: if next.bytes == 0 {
                self.ends_with_return
            } else {
                next.ends_with_return
            },
            evenness: self.evenness.min(next.evenness),
        }
    }
}
