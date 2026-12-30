//! Making a rope of a text that comes piece by piece, such as that of a file
//! while it is read. Each leaf is made as soon as its text is there, so that
//! the text never stands in memory twice.

use std::sync::Arc;

use super::Rope;
use super::node::{self, MAX_LEAF, MIN_LEAF, Node};

/// How much text a leaf gets, but for the last ones. A cut that goes back to a
/// character boundary takes at most three bytes of it.
const LEAF: usize = MAX_LEAF - 3;

/// The start of a text that a rope is made of.
#[derive(Debug, Default)]
pub(crate) struct Builder {
    /// The leaves of the text so far.
    leaves: Vec<Arc<Node>>,
    /// The text behind them. It is never too short for a leaf of its own once
    /// there are others.
    rest: String,
    /// How many bytes the text has.
    length: usize,
}

impl Builder {
    /// Adds `piece` to the end of the text.
    pub(crate) fn push(&mut self, mut piece: &str) {
        self.length += piece.len();
        while self.rest.len() + piece.len() >= LEAF + MIN_LEAF {
            let missing = LEAF.saturating_sub(self.rest.len());
            let (start, behind) = piece.split_at(piece.floor_char_boundary(missing));
            self.rest.push_str(start);
            piece = behind;
            let cut = self.rest.floor_char_boundary(LEAF);
            let leaf = self.rest[..cut].to_owned();
            self.leaves.push(Arc::new(Node::leaf(leaf)));
            self.rest.drain(..cut);
        }
        self.rest.push_str(piece);
    }

    /// How many bytes the text so far has.
    pub(crate) const fn length(&self) -> usize {
        self.length
    }

    /// The text so far, in pieces.
    pub(crate) fn pieces(&self) -> impl Iterator<Item = &str> {
        let leaves = self.leaves.iter().map(|leaf| leaf.text());
        leaves.chain(std::iter::once(self.rest.as_str()))
    }

    /// Gives the text to `take`, piece by piece, and frees each one after it,
    /// so that another text can take its place in the memory.
    pub(crate) fn pass_on(self, mut take: impl FnMut(&str)) {
        for leaf in self.leaves {
            take(leaf.text());
        }
        take(&self.rest);
    }

    /// The rope that holds the text.
    pub(crate) fn finish(mut self) -> Rope {
        let last = node::split_even(&self.rest).into_iter();
        self.leaves
            .extend(last.map(|text| Arc::new(Node::leaf(text))));
        Rope {
            root: node::above(self.leaves),
        }
    }
}
