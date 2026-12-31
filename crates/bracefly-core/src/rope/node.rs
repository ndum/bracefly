//! The B-tree behind the rope.
//!
//! Leaves hold chunks of UTF-8 text, internal nodes hold their children, and
//! every node keeps the [`TextSummary`] of the text below it. All leaves sit
//! at the same depth. Nodes are shared through [`Arc`] and changed with
//! [`Arc::make_mut`], so an edit copies only the nodes on its path that a
//! snapshot still shares.

use std::ops::Range;
use std::slice;
use std::sync::Arc;

use super::summary::{BLOCK, Evenness, TextSummary};

/// The largest chunk of a leaf, in bytes (about one kilobyte).
#[cfg(not(test))]
pub(super) const MAX_LEAF: usize = 1024;
/// The smallest chunk of a leaf that is not the root.
#[cfg(not(test))]
pub(super) const MIN_LEAF: usize = 256;
/// The most children of an internal node.
#[cfg(not(test))]
const MAX_CHILDREN: usize = 16;
/// The fewest children of an internal node that is not the root.
#[cfg(not(test))]
const MIN_CHILDREN: usize = 4;

// Small sizes under test build deep trees from short texts, so that the tests
// reach every path that splits and merges nodes.
#[cfg(test)]
pub(super) const MAX_LEAF: usize = 64;
#[cfg(test)]
pub(super) const MIN_LEAF: usize = 16;
#[cfg(test)]
pub(super) const MAX_CHILDREN: usize = 4;
#[cfg(test)]
pub(super) const MIN_CHILDREN: usize = 2;

/// A node of the rope.
#[derive(Clone, Debug)]
pub(super) enum Node {
    /// A chunk of text of at most [`MAX_LEAF`] bytes.
    Leaf { text: String, summary: TextSummary },
    /// The children of an internal node, all of the same height.
    Internal {
        children: Vec<Arc<Self>>,
        summary: TextSummary,
    },
}

impl Node {
    /// An empty leaf, the root of an empty rope.
    pub(super) fn empty() -> Self {
        Self::Leaf {
            text: String::new(),
            summary: TextSummary::default(),
        }
    }

    pub(super) fn leaf(text: String) -> Self {
        let summary = TextSummary::of(&text);
        Self::Leaf { text, summary }
    }

    pub(super) fn internal(children: Vec<Arc<Self>>) -> Self {
        let summary = sum(&children);
        Self::Internal { children, summary }
    }

    /// The counts of the text below this node.
    pub(super) const fn summary(&self) -> TextSummary {
        match self {
            Self::Leaf { summary, .. } | Self::Internal { summary, .. } => *summary,
        }
    }

    /// The text of this node itself, which only a leaf has.
    pub(super) fn text(&self) -> &str {
        match self {
            Self::Leaf { text, .. } => text,
            Self::Internal { .. } => "",
        }
    }

    const fn is_underfull(&self) -> bool {
        match self {
            Self::Leaf { text, .. } => text.len() < MIN_LEAF,
            Self::Internal { children, .. } => children.len() < MIN_CHILDREN,
        }
    }
}

fn sum(children: &[Arc<Node>]) -> TextSummary {
    children
        .iter()
        .fold(TextSummary::default(), |total, child| {
            total + child.summary()
        })
}

/// Builds a balanced tree over the nodes `level`, which are of the same height.
pub(super) fn above(mut level: Vec<Arc<Node>>) -> Arc<Node> {
    while level.len() > 1 {
        level = group(level);
    }
    level.pop().unwrap_or_else(|| Arc::new(Node::empty()))
}

/// Splits `text` into pieces of at most `max` bytes at character boundaries,
/// for inserts that are larger than one leaf.
pub(super) fn pieces(text: &str, max: usize) -> Vec<&str> {
    let mut pieces = Vec::with_capacity(text.len() / max + 1);
    let mut rest = text;
    while rest.len() > max {
        let mut cut = max;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let (piece, tail) = rest.split_at(cut);
        pieces.push(piece);
        rest = tail;
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

/// Splits `text` into chunks of nearly the same size, each at most
/// [`MAX_LEAF`] bytes and, if there is more than one, more than a third of
/// it; every cut lies on a character boundary.
///
/// The chunks aim at three bytes less than the largest size, since moving a
/// cut back to a character boundary takes at most three bytes from one chunk
/// and gives them to the next; so one pass always fits. With the largest size
/// as the aim a text full of characters of two or three bytes would need more
/// tries the longer it is.
pub(super) fn split_even(text: &str) -> Vec<String> {
    if text.len() <= MAX_LEAF {
        return vec![text.to_owned()];
    }
    let count = text.len().div_ceil(MAX_LEAF - 3);
    let mut chunks = Vec::with_capacity(count);
    let mut start = 0;
    for i in 1..count {
        let mut cut = text.len() * i / count;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        chunks.push(text[start..cut].to_owned());
        start = cut;
    }
    chunks.push(text[start..].to_owned());
    debug_assert!(chunks.iter().all(|chunk| chunk.len() <= MAX_LEAF));
    chunks
}

/// Groups nodes of the same height under new internal nodes of nearly the
/// same size, each with at most [`MAX_CHILDREN`] children.
fn group(nodes: Vec<Arc<Node>>) -> Vec<Arc<Node>> {
    let count = nodes.len().div_ceil(MAX_CHILDREN);
    let base = nodes.len() / count;
    let extra = nodes.len() % count;
    let mut nodes = nodes.into_iter();
    (0..count)
        .map(|i| {
            let size = base + usize::from(i < extra);
            Arc::new(Node::internal(nodes.by_ref().take(size).collect()))
        })
        .collect()
}

/// The child that holds byte `index` of an internal node, and the offset of
/// that child. An index on the border of two children goes to the left one.
fn child_at(children: &[Arc<Node>], index: usize) -> (usize, usize) {
    let mut offset = 0;
    for (i, child) in children.iter().enumerate() {
        let len = child.summary().bytes;
        if index <= offset + len {
            return (i, offset);
        }
        offset += len;
    }
    unreachable!("byte {index} lies beyond the node, which holds {offset} bytes")
}

/// Inserts `text`, which is at most [`MAX_LEAF`] bytes long, at byte `index`
/// of `node`. Returns the nodes of the same height that split off to the
/// right of `node`.
pub(super) fn insert(node: &mut Arc<Node>, index: usize, text: &str) -> Vec<Arc<Node>> {
    match Arc::make_mut(node) {
        Node::Leaf {
            text: chunk,
            summary,
        } => {
            chunk.insert_str(index, text);
            if chunk.len() <= MAX_LEAF {
                *summary = TextSummary::of(chunk);
                return Vec::new();
            }
            let mut chunks = split_even(chunk).into_iter();
            let first = chunks.next().unwrap_or_default();
            *summary = TextSummary::of(&first);
            *chunk = first;
            chunks.map(|rest| Arc::new(Node::leaf(rest))).collect()
        }
        Node::Internal { children, summary } => {
            let (i, offset) = child_at(children, index);
            let split = insert(&mut children[i], index - offset, text);
            let behind = i + 1;
            children.splice(behind..behind, split);
            if children.len() <= MAX_CHILDREN {
                *summary = sum(children);
                return Vec::new();
            }
            let mut groups = group(std::mem::take(children)).into_iter();
            let Some(first) = groups.next() else {
                return Vec::new();
            };
            *node = first;
            groups.collect()
        }
    }
}

/// Removes the bytes `start..end` of `node`, where `start < end` and `end`
/// is at most the length of `node`. Children that become too small are
/// merged with a neighbour; `node` itself may become too small, which its
/// parent repairs.
pub(super) fn remove(node: &mut Arc<Node>, start: usize, end: usize) {
    match Arc::make_mut(node) {
        Node::Leaf { text, summary } => {
            text.replace_range(start..end, "");
            *summary = TextSummary::of(text);
        }
        Node::Internal { children, summary } => {
            let mut offset = 0;
            for child in children.iter_mut() {
                let len = child.summary().bytes;
                let (child_start, child_end) = (offset, offset + len);
                offset = child_end;
                if child_end <= start {
                    continue;
                }
                if child_start >= end {
                    break;
                }
                let from = start.max(child_start) - child_start;
                let to = end.min(child_end) - child_start;
                if from == 0 && to == len {
                    *child = Arc::new(Node::empty());
                } else {
                    remove(child, from, to);
                }
            }
            children.retain(|child| child.summary().bytes > 0);
            merge_underfull(children);
            *summary = sum(children);
        }
    }
}

/// Merges every child that is too small with a neighbour, until no child is
/// too small or only one child is left.
fn merge_underfull(children: &mut Vec<Arc<Node>>) {
    while children.len() > 1 {
        let Some(i) = children.iter().position(|child| child.is_underfull()) else {
            break;
        };
        let left = if i + 1 < children.len() { i } else { i - 1 };
        let right = children.remove(left + 1);
        let merged = merge(&children[left], &right);
        children.splice(left..=left, merged);
    }
}

/// Merges two neighbouring nodes of the same height into one node, or into
/// two of nearly the same size when one would be too large.
fn merge(left: &Node, right: &Node) -> Vec<Arc<Node>> {
    match (left, right) {
        (Node::Leaf { text: a, .. }, Node::Leaf { text: b, .. }) => {
            let mut joined = String::with_capacity(a.len() + b.len());
            joined.push_str(a);
            joined.push_str(b);
            split_even(&joined)
                .into_iter()
                .map(|chunk| Arc::new(Node::leaf(chunk)))
                .collect()
        }
        (Node::Internal { children: a, .. }, Node::Internal { children: b, .. }) => {
            let mut joined: Vec<Arc<Node>> = a.iter().chain(b).cloned().collect();
            // A node that was too small may have left a child that is too small
            // for its parent to repair; the joined children repair it now.
            merge_underfull(&mut joined);
            if joined.len() <= MAX_CHILDREN {
                vec![Arc::new(Node::internal(joined))]
            } else {
                group(joined)
            }
        }
        _ => unreachable!("neighbouring nodes have the same height"),
    }
}

/// The counts of the bytes `0..index` of `node`; `index` lies on a character
/// boundary.
pub(super) fn prefix(node: &Node, index: usize) -> TextSummary {
    match node {
        Node::Leaf { text, .. } => TextSummary::of(&text[..index]),
        Node::Internal { children, .. } => {
            let (i, offset) = child_at(children, index);
            sum(&children[..i]) + prefix(&children[i], index - offset)
        }
    }
}

/// Whether byte `index` of `node` lies on a character boundary.
pub(super) fn is_char_boundary(node: &Node, index: usize) -> bool {
    match node {
        Node::Leaf { text, .. } => text.is_char_boundary(index),
        Node::Internal { children, .. } => {
            let (i, offset) = child_at(children, index);
            is_char_boundary(&children[i], index - offset)
        }
    }
}

/// Byte `index` of `node`, which is longer than that.
pub(super) fn byte(node: &Node, index: usize) -> u8 {
    match node {
        Node::Leaf { text, .. } => text.as_bytes()[index],
        Node::Internal { children, .. } => {
            let (i, offset) = child_at(children, index + 1);
            byte(&children[i], index - offset)
        }
    }
}

/// The byte offset of character `target` of `node`, or the length of `node`
/// if `target` equals its number of characters.
pub(super) fn char_to_byte(node: &Node, target: usize) -> usize {
    match node {
        Node::Leaf { text, .. } => text
            .char_indices()
            .nth(target)
            .map_or(text.len(), |(index, _)| index),
        Node::Internal { children, .. } => {
            let (mut chars, mut bytes) = (0, 0);
            for child in children {
                let summary = child.summary();
                if target < chars + summary.chars {
                    return bytes + char_to_byte(child, target - chars);
                }
                chars += summary.chars;
                bytes += summary.bytes;
            }
            bytes
        }
    }
}

/// The byte offset of the character that holds UTF-16 unit `target` of
/// `node`, or the length of `node` if `target` equals its number of units.
pub(super) fn utf16_to_byte(node: &Node, target: usize) -> usize {
    match node {
        Node::Leaf { text, .. } => {
            let mut units = 0;
            for (index, character) in text.char_indices() {
                let next = units + character.len_utf16();
                if target < next {
                    return index;
                }
                units = next;
            }
            text.len()
        }
        Node::Internal { children, .. } => {
            let (mut units, mut bytes) = (0, 0);
            for child in children {
                let summary = child.summary();
                if target < units + summary.utf16 {
                    return bytes + utf16_to_byte(child, target - units);
                }
                units += summary.utf16;
                bytes += summary.bytes;
            }
            bytes
        }
    }
}

/// The byte offset just after line feed number `target` of `node`, counted
/// from one; `target` is at least one and at most the number of line feeds.
pub(super) fn after_line_feed(node: &Node, target: usize) -> usize {
    match node {
        Node::Leaf { text, .. } => {
            // Whole blocks are passed over by the number of their line feeds,
            // which the compiler counts for many bytes at once.
            let bytes = text.as_bytes();
            let (blocks, _) = bytes.as_chunks::<BLOCK>();
            let (mut from, mut left) = (0, target);
            for block in blocks {
                let line_feeds: u8 = block.iter().map(|byte| u8::from(*byte == b'\n')).sum();
                if left <= usize::from(line_feeds) {
                    break;
                }
                left -= usize::from(line_feeds);
                from += BLOCK;
            }
            bytes[from..]
                .iter()
                .enumerate()
                .filter(|&(_, byte)| *byte == b'\n')
                .nth(left - 1)
                .map_or(text.len(), |(index, _)| from + index + 1)
        }
        Node::Internal { children, .. } => {
            let (mut line_feeds, mut bytes) = (0, 0);
            for child in children {
                let summary = child.summary();
                if target <= line_feeds + summary.line_feeds {
                    return bytes + after_line_feed(child, target - line_feeds);
                }
                line_feeds += summary.line_feeds;
                bytes += summary.bytes;
            }
            bytes
        }
    }
}

/// The pieces of the chunks below a node that lie in a range, in their order.
/// Each is looked for when it is asked for, so that reading the start of a
/// long range costs nothing for the rest of it.
#[derive(Clone, Debug)]
pub(crate) struct Chunks<'a> {
    /// The children still to come on each level of the tree, the lowest level
    /// last.
    levels: Vec<slice::Iter<'a, Arc<Node>>>,
    /// The text of a tree that is a single leaf.
    leaf: Option<&'a str>,
    /// How many bytes still lie before the range.
    skip: usize,
    /// How many bytes of the range are still to come.
    left: usize,
}

impl<'a> Chunks<'a> {
    /// The pieces of the text below `root` in `range`, whose ends are
    /// character boundaries.
    pub(super) fn new(root: &'a Node, range: &Range<usize>) -> Self {
        let (levels, leaf) = match root {
            Node::Leaf { text, .. } => (Vec::new(), Some(text.as_str())),
            Node::Internal { children, .. } => (vec![children.iter()], None),
        };
        Self {
            levels,
            leaf,
            skip: range.start,
            left: range.len(),
        }
    }

    /// Passes over whole nodes that come next, as long as their characters
    /// lie at least as evenly as `least` and are fewer than `most` in all.
    /// Returns how many bytes and characters it passed over. A chunk that the
    /// range starts in has to come first.
    pub(crate) fn pass(&mut self, least: Evenness, most: usize) -> (usize, usize) {
        let (mut bytes, mut characters) = (0, 0);
        while self.skip == 0
            && self.left > 0
            && let Some(level) = self.levels.last_mut()
        {
            let Some(child) = level.as_slice().first() else {
                self.levels.pop();
                continue;
            };
            let summary = child.summary();
            let is_even = summary.evenness >= least;
            if is_even && summary.bytes <= self.left && summary.chars < most - characters {
                self.left -= summary.bytes;
                bytes += summary.bytes;
                characters += summary.chars;
                level.next();
            } else if let Node::Internal { children, .. } = &**child {
                level.next();
                self.levels.push(children.iter());
            } else {
                break;
            }
        }
        (bytes, characters)
    }

    /// The piece of the leaf `text` that lies in the range.
    fn piece_of(&mut self, text: &'a str) -> &'a str {
        let piece = &text[self.skip..text.len().min(self.skip + self.left)];
        self.skip = 0;
        self.left -= piece.len();
        piece
    }
}

impl<'a> Iterator for Chunks<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.left == 0 {
            return None;
        }
        if let Some(text) = self.leaf.take() {
            return Some(self.piece_of(text));
        }
        while let Some(level) = self.levels.last_mut() {
            let Some(child) = level.next() else {
                self.levels.pop();
                continue;
            };
            let bytes = child.summary().bytes;
            if bytes <= self.skip {
                self.skip -= bytes;
                continue;
            }
            match &**child {
                Node::Leaf { text, .. } => return Some(self.piece_of(text)),
                Node::Internal { children, .. } => self.levels.push(children.iter()),
            }
        }
        None
    }
}

/// Checks the shape of the tree below `node` and returns its height, for the
/// tests: correct summaries, chunk sizes, numbers of children and the same
/// depth for every leaf.
#[cfg(test)]
pub(super) fn check(node: &Node, is_root: bool) -> usize {
    match node {
        Node::Leaf { text, summary } => {
            assert_eq!(*summary, TextSummary::of(text), "leaf summary");
            assert!(text.len() <= MAX_LEAF, "leaf of {} bytes", text.len());
            if !is_root {
                assert!(text.len() >= MIN_LEAF, "leaf of {} bytes", text.len());
            }
            0
        }
        Node::Internal { children, summary } => {
            assert_eq!(*summary, sum(children), "internal summary");
            assert!(
                children.len() <= MAX_CHILDREN,
                "{} children",
                children.len()
            );
            let least = if is_root { 2 } else { MIN_CHILDREN };
            assert!(children.len() >= least, "{} children", children.len());
            let heights: Vec<usize> = children.iter().map(|child| check(child, false)).collect();
            assert!(
                heights.windows(2).all(|pair| pair[0] == pair[1]),
                "uneven heights"
            );
            heights[0] + 1
        }
    }
}
