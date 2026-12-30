//! The text buffer of Bracefly: an in-house rope.
//!
//! A [`Rope`] is a balanced tree of UTF-8 chunks of about one kilobyte. Every
//! node counts the bytes, characters, UTF-16 code units and line breaks below
//! it ([`TextSummary`]), so that edits and the conversions between these units
//! take time in proportion to the logarithm of the length of the text.
//!
//! Positions are byte offsets that lie on character boundaries. Lines are
//! separated by line feeds only: a CRLF ends its line through its line feed,
//! and its carriage return stays part of the line's text, so that every line
//! ending of a file survives byte for byte.
//!
//! Cloning a rope is cheap and gives a snapshot: the two share their nodes
//! until one of them is edited, and an edit copies only the nodes on its path.
//! Search and the lexers read such snapshots while the user types.

mod builder;
mod node;
mod shared;
mod summary;
#[cfg(test)]
mod tests;

use std::fmt;
use std::hash::{DefaultHasher, Hasher};
use std::ops::Range;
use std::sync::Arc;

pub(crate) use builder::Builder;
pub(crate) use node::Chunks;
use node::Node;
pub use shared::Stretch;
pub(crate) use summary::Evenness;
pub use summary::TextSummary;

/// A text buffer: a balanced tree of UTF-8 chunks.
#[derive(Clone)]
pub struct Rope {
    root: Arc<Node>,
}

impl Rope {
    /// Whether both are the same text because nothing changed since one was made from
    /// the other; two that only read alike are not.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
    }

    /// An empty rope.
    #[must_use]
    pub fn new() -> Self {
        Self {
            root: Arc::new(Node::empty()),
        }
    }

    /// The counts of the whole text.
    #[must_use]
    pub fn summary(&self) -> TextSummary {
        self.root.summary()
    }

    /// The length in bytes.
    #[must_use]
    pub fn len_bytes(&self) -> usize {
        self.summary().bytes
    }

    /// The number of characters (Unicode scalar values).
    #[must_use]
    pub fn len_chars(&self) -> usize {
        self.summary().chars
    }

    /// The length in UTF-16 code units.
    #[must_use]
    pub fn len_utf16(&self) -> usize {
        self.summary().utf16
    }

    /// The number of lines: the number of line feeds plus one. An empty text
    /// has one line, and a text that ends with a line feed has an empty last
    /// line.
    #[must_use]
    pub fn len_lines(&self) -> usize {
        self.summary().line_feeds + 1
    }

    /// Whether the rope holds no text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len_bytes() == 0
    }

    /// A number that differs for texts that differ, however they are cut into
    /// chunks.
    pub(crate) fn digest(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for chunk in self.chunks(0..self.len_bytes()) {
            hasher.write(chunk.as_bytes());
        }
        hasher.finish()
    }

    /// Whether byte `index` lies on a character boundary. The start and the
    /// end of the text count as boundaries; an index beyond the end does not.
    #[must_use]
    pub fn is_char_boundary(&self, index: usize) -> bool {
        index <= self.len_bytes() && node::is_char_boundary(&self.root, index)
    }

    /// Byte `index`, or `None` at the end of the text and beyond it.
    #[must_use]
    pub fn byte(&self, index: usize) -> Option<u8> {
        (index < self.len_bytes()).then(|| node::byte(&self.root, index))
    }

    /// The character boundary at byte `index`, or the last one before it: the
    /// start of the character that `index` lies inside, and the end of the
    /// text for an index beyond it.
    #[must_use]
    pub fn floor_char_boundary(&self, index: usize) -> usize {
        let mut index = index.min(self.len_bytes());
        while !self.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    /// Inserts `text` at byte `index`.
    ///
    /// # Panics
    ///
    /// If `index` lies beyond the end of the text or inside a character.
    pub fn insert(&mut self, index: usize, text: &str) {
        self.assert_boundary(index);
        let mut at = index;
        for piece in node::pieces(text, node::MAX_LEAF) {
            let split = node::insert(&mut self.root, at, piece);
            if !split.is_empty() {
                let mut children = Vec::with_capacity(split.len() + 1);
                children.push(Arc::clone(&self.root));
                children.extend(split);
                self.root = Arc::new(Node::internal(children));
            }
            at += piece.len();
        }
    }

    /// Removes the bytes in `range`.
    ///
    /// # Panics
    ///
    /// If the range is reversed, reaches beyond the end of the text, or one of
    /// its ends lies inside a character.
    pub fn remove(&mut self, range: Range<usize>) {
        assert!(range.start <= range.end, "range {range:?} is reversed");
        self.assert_boundary(range.start);
        self.assert_boundary(range.end);
        if range.is_empty() {
            return;
        }
        node::remove(&mut self.root, range.start, range.end);
        // An internal root with one child hands the root to that child; one
        // without children leaves an empty text.
        while let Node::Internal { children, .. } = &*self.root {
            match children.as_slice() {
                [] => self.root = Arc::new(Node::empty()),
                [only] => {
                    let only = Arc::clone(only);
                    self.root = only;
                }
                _ => break,
            }
        }
    }

    /// Replaces the bytes in `range` with `text`.
    ///
    /// # Panics
    ///
    /// As [`Rope::remove`].
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let start = range.start;
        self.remove(range);
        self.insert(start, text);
    }

    /// The counts of the text before byte `index`.
    ///
    /// # Panics
    ///
    /// If `index` lies beyond the end of the text or inside a character.
    #[must_use]
    pub fn summary_before(&self, index: usize) -> TextSummary {
        self.assert_boundary(index);
        node::prefix(&self.root, index)
    }

    /// The number of characters before byte `index`.
    ///
    /// # Panics
    ///
    /// As [`Rope::summary_before`].
    #[must_use]
    pub fn byte_to_char(&self, index: usize) -> usize {
        self.summary_before(index).chars
    }

    /// The byte offset of character `index`; the number of characters gives
    /// the end of the text.
    ///
    /// # Panics
    ///
    /// If `index` is larger than the number of characters.
    #[must_use]
    pub fn char_to_byte(&self, index: usize) -> usize {
        assert!(
            index <= self.len_chars(),
            "character {index} lies beyond the text of {} characters",
            self.len_chars()
        );
        node::char_to_byte(&self.root, index)
    }

    /// The number of UTF-16 code units before byte `index`.
    ///
    /// # Panics
    ///
    /// As [`Rope::summary_before`].
    #[must_use]
    pub fn byte_to_utf16(&self, index: usize) -> usize {
        self.summary_before(index).utf16
    }

    /// The byte offset of the character that holds UTF-16 code unit `index`.
    /// A unit inside a surrogate pair gives the start of its character; the
    /// number of units gives the end of the text.
    ///
    /// # Panics
    ///
    /// If `index` is larger than the number of UTF-16 code units.
    #[must_use]
    pub fn utf16_to_byte(&self, index: usize) -> usize {
        assert!(
            index <= self.len_utf16(),
            "UTF-16 unit {index} lies beyond the text of {} units",
            self.len_utf16()
        );
        node::utf16_to_byte(&self.root, index)
    }

    /// The line, counted from zero, that byte `index` lies on: the number of
    /// line feeds before it.
    ///
    /// # Panics
    ///
    /// As [`Rope::summary_before`].
    #[must_use]
    pub fn byte_to_line(&self, index: usize) -> usize {
        self.summary_before(index).line_feeds
    }

    /// The first and the last line that `range` touches. One that ends at the
    /// start of a line does not touch that line, unless it is empty.
    pub(crate) fn touched_lines(&self, range: &Range<usize>) -> (usize, usize) {
        let first = self.byte_to_line(range.start);
        let last = self.byte_to_line(range.end);
        let ends_before = last > first && self.line_to_byte(last) == range.end;
        (first, last - usize::from(ends_before))
    }

    /// Whether `at` lies between the carriage return and the line feed of a
    /// CRLF, where no cursor stands.
    pub(crate) fn is_inside_crlf(&self, at: usize) -> bool {
        at > 0 && self.byte(at) == Some(b'\n') && self.byte(at - 1) == Some(b'\r')
    }

    /// The byte offset where line `line` starts, counted from zero. The number
    /// of lines gives the end of the text.
    ///
    /// # Panics
    ///
    /// If `line` is larger than the number of lines.
    #[must_use]
    pub fn line_to_byte(&self, line: usize) -> usize {
        let lines = self.len_lines();
        assert!(
            line <= lines,
            "line {line} lies beyond the text of {lines} lines"
        );
        if line == 0 {
            0
        } else if line == lines {
            self.len_bytes()
        } else {
            node::after_line_feed(&self.root, line)
        }
    }

    /// The byte range of line `line`, without its line feed. A carriage
    /// return before the line feed stays in the range.
    ///
    /// # Panics
    ///
    /// If `line` is not smaller than the number of lines.
    #[must_use]
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let lines = self.len_lines();
        assert!(
            line < lines,
            "line {line} lies beyond the text of {lines} lines"
        );
        let start = self.line_to_byte(line);
        let end = if line + 1 == lines {
            self.len_bytes()
        } else {
            self.line_to_byte(line + 1) - 1
        };
        start..end
    }

    /// The pieces of text in `range`, in order; each is looked for when it is
    /// asked for.
    ///
    /// # Panics
    ///
    /// If `range` is reversed or ends beyond the text. If one of its ends
    /// lies inside a character, reading that piece panics.
    pub fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        self.chunks_to_pass(range)
    }

    /// The same for a walk that passes over many of them at once with
    /// [`Chunks::pass`].
    pub(crate) fn chunks_to_pass(&self, range: Range<usize>) -> Chunks<'_> {
        assert!(range.start <= range.end, "range {range:?} is reversed");
        assert!(
            range.end <= self.len_bytes(),
            "range {range:?} ends beyond the text of {} bytes",
            self.len_bytes()
        );
        // A build with checks says so at once.
        debug_assert!(self.is_char_boundary(range.start) && self.is_char_boundary(range.end));
        Chunks::new(&self.root, &range)
    }

    /// The bytes in `range`, whose ends may lie inside a character, piece by
    /// piece as [`Self::chunks`] gives them.
    pub(crate) fn bytes(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]> {
        let start = self.floor_char_boundary(range.start);
        let mut end = range.end;
        while !self.is_char_boundary(end) {
            end += 1;
        }
        // The first piece has the whole character that the range starts in.
        let (mut skip, mut left) = (range.start - start, range.len());
        self.chunks(start..end).map(move |chunk| {
            let bytes = &chunk.as_bytes()[std::mem::take(&mut skip)..];
            let bytes = &bytes[..bytes.len().min(left)];
            left -= bytes.len();
            bytes
        })
    }

    /// The text in `range`.
    ///
    /// # Panics
    ///
    /// As [`Rope::remove`].
    #[must_use]
    pub fn slice_to_string(&self, range: Range<usize>) -> String {
        let mut text = String::with_capacity(range.len());
        for chunk in self.chunks(range) {
            text.push_str(chunk);
        }
        text
    }

    /// The stretches outside of which this text is the same as `old`, in
    /// their order. They are found by what the two ropes still share since
    /// one was cloned from the other, without reading the texts, so that
    /// they hold text that is the same, too: whole chunks around every edit,
    /// and all of both texts when the ropes have nothing in common.
    #[must_use]
    pub fn stretches_since(&self, old: &Self) -> Vec<Stretch> {
        shared::stretches(&old.root, &self.root)
    }

    fn assert_boundary(&self, index: usize) {
        assert!(
            index <= self.len_bytes(),
            "byte {index} lies beyond the text of {} bytes",
            self.len_bytes()
        );
        assert!(
            node::is_char_boundary(&self.root, index),
            "byte {index} lies inside a character"
        );
    }
}

impl Default for Rope {
    fn default() -> Self {
        Self::new()
    }
}

impl From<&str> for Rope {
    fn from(text: &str) -> Self {
        let mut builder = Builder::default();
        builder.push(text);
        builder.finish()
    }
}

impl From<String> for Rope {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

impl fmt::Display for Rope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.chunks(0..self.len_bytes()) {
            formatter.write_str(chunk)?;
        }
        Ok(())
    }
}

impl fmt::Debug for Rope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let summary = self.summary();
        formatter
            .debug_struct("Rope")
            .field("bytes", &summary.bytes)
            .field("chars", &summary.chars)
            .field("lines", &(summary.line_feeds + 1))
            .finish_non_exhaustive()
    }
}

impl PartialEq for Rope {
    fn eq(&self, other: &Self) -> bool {
        // As long as nobody changes a copy, both lie at one place.
        if self.is_same(other) {
            return true;
        }
        if self.summary() != other.summary() {
            return false;
        }
        let mut left = self.chunks(0..self.len_bytes()).map(str::as_bytes);
        let mut right = other.chunks(0..other.len_bytes()).map(str::as_bytes);
        let (mut a, mut b) = (left.next().unwrap_or(&[]), right.next().unwrap_or(&[]));
        loop {
            let common = a.len().min(b.len());
            if a[..common] != b[..common] {
                return false;
            }
            a = &a[common..];
            b = &b[common..];
            if a.is_empty() {
                match left.next() {
                    Some(next) => a = next,
                    None => return b.is_empty() && right.next().is_none(),
                }
            }
            if b.is_empty() {
                match right.next() {
                    Some(next) => b = next,
                    None => return a.is_empty() && left.next().is_none(),
                }
            }
        }
    }
}

impl Eq for Rope {}
