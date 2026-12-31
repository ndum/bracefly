//! The text a search reads: the chunks of a rope or one string, without a
//! copy.

use std::cell::Cell;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Rope;

/// The size of the chunks of a text that a search can be stopped in.
const PIECE: usize = 64 * 1024;

/// A text to search, held as chunks of UTF-8 in order.
///
/// Positions are byte offsets from the start of the whole text and must lie
/// on character boundaries.
#[derive(Clone, Debug)]
pub struct Haystack<'a> {
    chunks: Vec<&'a str>,
    starts: Vec<usize>,
    /// The length of the whole text, also where only a part of it is here.
    len: usize,
    /// The chunk found last, which the next lookup tries first, since a
    /// search reads on near where the last one stopped. A rope of 20 MB has
    /// some 20,000 chunks, and a binary search over them at every match
    /// made a search through a rope several times slower than through a
    /// string.
    hint: Cell<usize>,
    /// End a search early once one of them is set.
    stops: &'a [&'a AtomicBool],
}

impl<'a> Haystack<'a> {
    /// The text of one string.
    #[must_use]
    pub fn new(text: &'a str) -> Self {
        Self::from_chunks([text])
    }

    /// The text of one string, in which a search ends without a match soon
    /// after another thread sets one of `stops`, also in the middle of a long
    /// text.
    #[must_use]
    pub fn stoppable(text: &'a str, stops: &'a [&'a AtomicBool]) -> Self {
        // The searches look at `stops` once for each chunk.
        let mut rest = text;
        let pieces = std::iter::from_fn(|| {
            let (piece, after) = rest.split_at(rest.floor_char_boundary(PIECE));
            rest = after;
            (!piece.is_empty()).then_some(piece)
        });
        Self {
            stops,
            ..Self::from_chunks(pieces)
        }
    }

    /// The text of `chunks`, one after the other.
    pub fn from_chunks(chunks: impl IntoIterator<Item = &'a str>) -> Self {
        let mut haystack = Self {
            chunks: Vec::new(),
            starts: Vec::new(),
            len: 0,
            hint: Cell::new(0),
            stops: &[],
        };
        for chunk in chunks {
            if !chunk.is_empty() {
                haystack.chunks.push(chunk);
                haystack.starts.push(haystack.len);
                haystack.len += chunk.len();
            }
        }
        haystack
    }

    /// The text of a rope, read through its chunks.
    #[must_use]
    pub fn from_rope(rope: &'a Rope) -> Self {
        Self::around(rope, 0..rope.len_bytes(), &[])
    }

    /// The part `range` of a rope with the character on each side of it, which
    /// the assertions at its ends read. The positions are those of the whole
    /// text, and nothing may look at another part of it. The chunks of a text
    /// of a gigabyte are a million, too many to list them for a few lines. A
    /// search ends as in [`Self::stoppable`].
    ///
    /// # Panics
    ///
    /// When the range does not lie in the text on character boundaries.
    #[must_use]
    pub fn around(rope: &'a Rope, range: Range<usize>, stops: &'a [&'a AtomicBool]) -> Self {
        let len = rope.len_bytes();
        let start = rope.floor_char_boundary(range.start.saturating_sub(1));
        let mut end = len.min(range.end + 1);
        while !rope.is_char_boundary(end) {
            end += 1;
        }
        let mut part = Self::from_chunks(rope.chunks(start..end));
        for chunk in &mut part.starts {
            *chunk += start;
        }
        Self { len, stops, ..part }
    }

    /// The length in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether the text is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether `position`, which lies in the part of the text that is here,
    /// is on a character boundary.
    #[must_use]
    pub fn is_char_boundary(&self, position: usize) -> bool {
        if position >= self.len {
            return position == self.len;
        }
        let (chunk, offset) = self.locate(position);
        self.chunks[chunk].is_char_boundary(offset)
    }

    /// Whether a search in this text is to end now.
    #[inline]
    pub(crate) fn stopped(&self) -> bool {
        self.stops.iter().any(|stop| stop.load(Ordering::Relaxed))
    }

    /// How many chunks there are.
    pub(super) const fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// The bytes of chunk `index`.
    #[inline]
    pub(super) fn chunk(&self, index: usize) -> &'a [u8] {
        self.chunks[index].as_bytes()
    }

    /// Where chunk `index` starts in the text.
    #[inline]
    pub(super) fn chunk_start(&self, index: usize) -> usize {
        self.starts[index]
    }

    /// The chunk that holds the byte at `position` and the offset in it, or
    /// the number of chunks and 0 at the end of the text.
    pub(super) fn locate(&self, position: usize) -> (usize, usize) {
        if position >= self.len {
            return (self.chunks.len(), 0);
        }
        let hint = self.hint.get();
        for index in [hint, hint + 1, hint.wrapping_sub(1)] {
            if let Some(&start) = self.starts.get(index)
                && start <= position
                && position - start < self.chunks[index].len()
            {
                self.hint.set(index);
                return (index, position - start);
            }
        }
        let index = self.starts.partition_point(|&start| start <= position) - 1;
        self.hint.set(index);
        (index, position - self.starts[index])
    }

    /// The text of `range` in pieces, one after the other.
    pub(super) fn pieces(&self, range: Range<usize>) -> impl Iterator<Item = &'a str> {
        let (mut chunk, mut offset) = self.locate(range.start);
        let mut left = range.len();
        std::iter::from_fn(move || {
            if left == 0 {
                return None;
            }
            let rest = &self.chunks.get(chunk)?[offset..];
            let piece = &rest[..rest.len().min(left)];
            left -= piece.len();
            chunk += 1;
            offset = 0;
            Some(piece)
        })
    }

    /// The character that starts at `position`, or `None` at the end.
    pub(super) fn char_at(&self, position: usize) -> Option<char> {
        let (chunk, offset) = self.locate(position);
        self.chunks.get(chunk)?[offset..].chars().next()
    }

    /// The character that ends at `position`, or `None` at the start.
    pub(super) fn char_before(&self, position: usize) -> Option<char> {
        if position == 0 {
            return None;
        }
        let (chunk, offset) = self.locate(position - 1);
        self.chunks.get(chunk)?[..=offset].chars().next_back()
    }
}

/// Reads characters forwards from a place of a haystack.
#[derive(Clone)]
pub(super) struct Cursor<'h, 'a> {
    haystack: &'h Haystack<'a>,
    chunk: usize,
    offset: usize,
}

impl<'h, 'a> Cursor<'h, 'a> {
    /// A cursor at `position`.
    pub(super) fn new(haystack: &'h Haystack<'a>, position: usize) -> Self {
        let (chunk, offset) = haystack.locate(position);
        Self {
            haystack,
            chunk,
            offset,
        }
    }

    /// The character at the cursor and its length, or `None` at the end.
    #[inline]
    pub(super) fn current(&self) -> Option<(char, usize)> {
        let bytes = self.haystack.chunks.get(self.chunk)?.as_bytes();
        Some(decode(bytes, self.offset))
    }

    /// Moves past the character at the cursor, which is `width` bytes long.
    #[inline]
    pub(super) fn advance(&mut self, width: usize) {
        self.offset += width;
        if self.offset >= self.haystack.chunks[self.chunk].len() {
            self.chunk += 1;
            self.offset = 0;
        }
    }
}

/// The character that starts at `index` of valid UTF-8, and its length.
#[inline]
pub(super) fn decode(bytes: &[u8], index: usize) -> (char, usize) {
    let first = u32::from(bytes[index]);
    let continuation = |offset: usize| u32::from(bytes[index + offset]) & 0x3F;
    let (code, width) = if first < 0x80 {
        (first, 1)
    } else if first < 0xE0 {
        (((first & 0x1F) << 6) | continuation(1), 2)
    } else if first < 0xF0 {
        (
            ((first & 0x0F) << 12) | (continuation(1) << 6) | continuation(2),
            3,
        )
    } else {
        (
            ((first & 0x07) << 18)
                | (continuation(1) << 12)
                | (continuation(2) << 6)
                | continuation(3),
            4,
        )
    };
    (
        char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER),
        width,
    )
}

/// Where the character that ends at `end` of valid UTF-8 starts.
#[inline]
pub(super) const fn char_start_before(bytes: &[u8], end: usize) -> usize {
    let mut start = end - 1;
    while bytes[start] & 0xC0 == 0x80 {
        start -= 1;
    }
    start
}
