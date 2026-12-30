//! A quick scan for the places where a match can start: the first bytes of
//! the characters a match can begin with, when there are at most three.
//!
//! While no match is under way, the search jumps from one such byte to the
//! next instead of reading every character. The scan reads eight bytes at a
//! time with plain integer operations, so it needs no unsafe code and no
//! instructions of one processor.

use super::charset::CharSet;
use super::haystack::Haystack;
use super::parse::Node;

/// The bytes a match can start with.
#[derive(Clone, Debug)]
pub(super) struct Prefilter {
    bytes: [u8; 3],
    count: usize,
}

impl Prefilter {
    /// The prefilter of `node`, or `None` when a match can be empty or
    /// start with more than three different bytes.
    pub(super) fn new(node: &Node) -> Option<Self> {
        let (first, nullable) = first_characters(node);
        if nullable {
            return None;
        }
        let leads = lead_bytes(&first, 3)?;
        let mut bytes = [0; 3];
        bytes[..leads.len()].copy_from_slice(&leads);
        Some(Self {
            bytes,
            count: leads.len(),
        })
    }

    /// The first place from `start` up to `end` where a match can start.
    pub(super) fn find(&self, haystack: &Haystack<'_>, start: usize, end: usize) -> Option<usize> {
        let (mut chunk, mut offset) = haystack.locate(start);
        while chunk < haystack.chunk_count() {
            let chunk_start = haystack.chunk_start(chunk);
            if chunk_start >= end || haystack.stopped() {
                return None;
            }
            let bytes = haystack.chunk(chunk);
            let limit = bytes.len().min(end - chunk_start);
            if let Some(found) = self.find_in(&bytes[offset..limit]) {
                return Some(chunk_start + offset + found);
            }
            chunk += 1;
            offset = 0;
        }
        None
    }

    fn find_in(&self, bytes: &[u8]) -> Option<usize> {
        match self.count {
            1 => find_byte::<1>([self.bytes[0]], bytes),
            2 => find_byte::<2>([self.bytes[0], self.bytes[1]], bytes),
            3 => find_byte::<3>(self.bytes, bytes),
            _ => None,
        }
    }
}

const ONES: u64 = 0x0101_0101_0101_0101;
const HIGHS: u64 = 0x8080_8080_8080_8080;

/// The first index of one of `needles` in `bytes`, eight bytes at a time.
fn find_byte<const N: usize>(needles: [u8; N], bytes: &[u8]) -> Option<usize> {
    let splats = needles.map(|needle| ONES * u64::from(needle));
    let mut index = 0;
    while index + 8 <= bytes.len() {
        let mut word = [0; 8];
        word.copy_from_slice(&bytes[index..index + 8]);
        let word = u64::from_le_bytes(word);
        let mut found = 0;
        for splat in splats {
            let difference = word ^ splat;
            // A byte of zero sets its high bit; borrows can mark bytes
            // above a true zero too, so only the lowest mark counts.
            found |= difference.wrapping_sub(ONES) & !difference & HIGHS;
        }
        if found != 0 {
            return Some(index + (found.trailing_zeros() / 8) as usize);
        }
        index += 8;
    }
    bytes[index..]
        .iter()
        .position(|byte| needles.contains(byte))
        .map(|found| index + found)
}

/// The characters a match of `node` can start with, and whether it can be
/// empty.
fn first_characters(node: &Node) -> (CharSet, bool) {
    match node {
        Node::Empty | Node::Look(_) => (CharSet::new(), true),
        Node::Char(character) => (CharSet::from_char(*character), false),
        Node::Set(set) => (set.clone(), false),
        Node::Any => (CharSet::all(), false),
        Node::AnyNotLine => (
            CharSet::from_ranges([('\n', '\n'), ('\r', '\r')]).negated(),
            false,
        ),
        Node::LineBreak => (CharSet::from_ranges([('\n', '\n'), ('\r', '\r')]), false),
        Node::Group { node, .. } => first_characters(node),
        Node::Repeat { node, min, .. } => {
            let (first, nullable) = first_characters(node);
            (first, nullable || *min == 0)
        }
        Node::Concat(nodes) => {
            let mut first = CharSet::new();
            for node in nodes {
                let (more, nullable) = first_characters(node);
                first.union(&more);
                if !nullable {
                    return (first, false);
                }
            }
            (first, true)
        }
        Node::Alternate(nodes) => {
            let mut first = CharSet::new();
            let mut any_nullable = false;
            for node in nodes {
                let (more, nullable) = first_characters(node);
                first.union(&more);
                any_nullable |= nullable;
            }
            (first, any_nullable)
        }
    }
}

/// The first bytes of the UTF-8 forms of the characters of `set`, or
/// `None` when there are more than `limit`.
fn lead_bytes(set: &CharSet, limit: usize) -> Option<Vec<u8>> {
    let mut leads: Vec<u8> = Vec::new();
    // The code points of each length of UTF-8 and how the first byte is
    // made from them.
    let lengths: [(u32, u32, u32, u32); 4] = [
        (0, 0x7F, 0, 0),
        (0x80, 0x7FF, 0xC0, 6),
        (0x800, 0xFFFF, 0xE0, 12),
        (0x1_0000, 0x10_FFFF, 0xF0, 18),
    ];
    for &(start, end) in set.ranges() {
        for &(low, high, mark, shift) in &lengths {
            let from = (start as u32).max(low);
            let to = (end as u32).min(high);
            if from > to {
                continue;
            }
            let (first, last) = (mark | (from >> shift), mark | (to >> shift));
            if (last - first) as usize >= limit {
                return None;
            }
            for byte in first..=last {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "the first byte of a character"
                )]
                let byte = byte as u8;
                if !leads.contains(&byte) {
                    leads.push(byte);
                    if leads.len() > limit {
                        return None;
                    }
                }
            }
        }
    }
    leads.sort_unstable();
    Some(leads)
}
