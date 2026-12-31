//! What two texts have in common and where they differ, by whole lines or by
//! words: so that a formatted text keeps the cursors at their words, and that
//! an older state of a file stands beside the present one with its lines level.
//!
//! The way is that of the patience diff. What is alike at the start and at the
//! end goes together, then every item that stands once in both parts, as many
//! of them as keep their order, and the same again between those. So a function
//! goes with itself, although its braces stand in the file a hundred times.
//! Where nothing stands there once, the fewest changes are looked for by the
//! algorithm of Myers (An O(ND) Difference Algorithm and Its Variations, 1986),
//! up to a limit: parts with more changes than that have nothing to say to each
//! other.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use crate::history::Piece;

/// The most changes among which the fewest are looked for. The time and the
/// memory go with the square of it.
const CHANGES: usize = 500;

/// How often every item is looked at, on average, before what is left counts as
/// changed. Only texts made for it need more than a few looks.
const LOOKS: usize = 64;

/// A part in which two lists differ: the items `old` of the one gave way to
/// `new` of the other. One of the two can be empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Apart {
    pub(crate) old: Range<usize>,
    pub(crate) new: Range<usize>,
}

/// What `old` and `new` have in common, counted in items, in the order of both;
/// two pieces never touch in both.
pub(crate) fn common<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Piece> {
    // Numbers are faster to compare than texts.
    let mut numbers = HashMap::new();
    let mut number = |item| {
        let next = numbers.len();
        *numbers.entry(item).or_insert(next)
    };
    let old: Vec<usize> = old.iter().map(&mut number).collect();
    let new: Vec<usize> = new.iter().map(&mut number).collect();
    let mut finder = Finder {
        looks: LOOKS * (old.len() + new.len()),
        seen: vec![Seen::default(); numbers.len()],
        old: &old,
        new: &new,
        found: Vec::new(),
    };
    finder.find();
    let mut found = finder.found;
    found.sort_unstable_by_key(|piece| piece.old);
    let mut pieces: Vec<Piece> = Vec::with_capacity(found.len());
    for piece in found {
        piece.join(&mut pieces);
    }
    pieces
}

/// The parts in which two lists of `old` and `new` items differ that have
/// `pieces` in common.
pub(crate) fn between(pieces: &[Piece], old: usize, new: usize) -> Vec<Apart> {
    let mut parts = Vec::new();
    let mut at = (0, 0);
    let end = Piece {
        old,
        new,
        length: 0,
    };
    for piece in pieces.iter().chain([&end]) {
        if at != (piece.old, piece.new) {
            parts.push(Apart {
                old: at.0..piece.old,
                new: at.1..piece.new,
            });
        }
        at = (piece.old + piece.length, piece.new + piece.length);
    }
    parts
}

/// How often an item stands in the parts in hand, and where last.
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    old: usize,
    new: usize,
    at: usize,
}

/// Looks for what two lists of numbers have in common.
struct Finder<'a> {
    old: &'a [usize],
    new: &'a [usize],
    /// For every number, all zero between two parts.
    seen: Vec<Seen>,
    /// How many items may still be looked at.
    looks: usize,
    found: Vec<Piece>,
}

/// A part of both lists.
type Part = (Range<usize>, Range<usize>);

impl Finder<'_> {
    fn find(&mut self) {
        let mut parts: Vec<Part> = vec![(0..self.old.len(), 0..self.new.len())];
        while let Some(part) = parts.pop() {
            let (old, new) = self.trimmed(part);
            if old.is_empty() || new.is_empty() {
                continue;
            }
            let count = old.len() + new.len();
            if count > self.looks {
                continue;
            }
            self.looks -= count;
            match self.anchors(&old, &new) {
                None => {}
                Some(anchors) if anchors.is_empty() => self.fewest_changes(&old, &new),
                Some(anchors) => {
                    let mut from = (old.start, new.start);
                    for (one, other) in anchors {
                        self.keep(one, other, 1);
                        parts.push((from.0..one, from.1..other));
                        from = (one + 1, other + 1);
                    }
                    parts.push((from.0..old.end, from.1..new.end));
                }
            }
        }
    }

    fn keep(&mut self, old: usize, new: usize, length: usize) {
        if length > 0 {
            self.found.push(Piece { old, new, length });
        }
    }

    /// `part` without what is alike at its start and at its end.
    fn trimmed(&mut self, (mut old, mut new): Part) -> Part {
        let both = self.old[old.clone()].iter().zip(&self.new[new.clone()]);
        let front = both.take_while(|(one, other)| one == other).count();
        self.keep(old.start, new.start, front);
        (old.start, new.start) = (old.start + front, new.start + front);
        let both = { self.old[old.clone()].iter().rev() }.zip(self.new[new.clone()].iter().rev());
        let back = both.take_while(|(one, other)| one == other).count();
        (old.end, new.end) = (old.end - back, new.end - back);
        self.keep(old.end, new.end, back);
        (old, new)
    }

    /// The places of the items that stand once in both parts, as many as have
    /// the same order there; `None` when the parts have nothing in common.
    fn anchors(&mut self, old: &Range<usize>, new: &Range<usize>) -> Option<Vec<(usize, usize)>> {
        for &number in &self.old[old.clone()] {
            self.seen[number].old += 1;
        }
        let mut is_common = false;
        for (at, &number) in new.clone().zip(&self.new[new.clone()]) {
            let seen = &mut self.seen[number];
            seen.new += 1;
            seen.at = at;
            is_common |= seen.old > 0;
        }
        let once = old.clone().zip(&self.old[old.clone()]);
        let once = once.filter_map(|(at, &number)| match self.seen[number] {
            Seen {
                old: 1,
                new: 1,
                at: other,
            } => Some((at, other)),
            _ => None,
        });
        let pairs = longest_in_order(&once.collect::<Vec<_>>());
        let all = self.old[old.clone()].iter().chain(&self.new[new.clone()]);
        for &number in all {
            self.seen[number] = Seen::default();
        }
        is_common.then_some(pairs)
    }

    /// Keeps what stays when the fewest items go and come. Both parts begin and
    /// end with something else, and have something in common.
    fn fewest_changes(&mut self, old: &Range<usize>, new: &Range<usize>) {
        let (one, other) = (&self.old[old.clone()], &self.new[new.clone()]);
        let grid = Grid {
            across: one.len(),
            down: other.len(),
        };
        // The farthest column on each diagonal, and what of that every number
        // of changes gave, from its first diagonal on, on every second one.
        let mut ends: Vec<Option<usize>> = vec![None; one.len() + other.len() + 3];
        let mut passes: Vec<(usize, Vec<Option<usize>>)> = Vec::new();
        for changes in 0..=CHANGES.min(one.len() + other.len()) {
            // Beyond the edges of the grid there is nothing.
            let first = grid.zero() - as_even(changes, other.len());
            let last = grid.zero() + as_even(changes, one.len());
            for at in (first..=last).step_by(2) {
                let start = if changes == 0 {
                    Some(0)
                } else {
                    grid.step(at, |at| ends[at]).map(|(column, _)| column)
                };
                ends[at] = start.map(|column| {
                    let row = grid.row(column, at);
                    let both = one[column..].iter().zip(&other[row..]);
                    column + both.take_while(|(one, other)| one == other).count()
                });
            }
            if ends[grid.goal()] == Some(one.len()) {
                self.go_back(&grid, &passes, (old.start, new.start));
                return;
            }
            let pass = ends[first..=last].iter().step_by(2).copied();
            passes.push((first, pass.collect()));
        }
    }

    /// Goes back from the end of `grid`, which begins at `origin` in both
    /// lists, to its start, by what every number of changes before the last one
    /// gave, and keeps each step along a diagonal.
    fn go_back(
        &mut self,
        grid: &Grid,
        passes: &[(usize, Vec<Option<usize>>)],
        origin: (usize, usize),
    ) {
        let (mut column, mut at) = (grid.across, grid.goal());
        for (first, ends) in passes.iter().rev() {
            let end = |at: usize| {
                let place = at.checked_sub(*first)?;
                *ends.get(place / 2)?
            };
            let Some((start, from)) = grid.step(at, end) else {
                return;
            };
            let (one, other) = (origin.0 + start, origin.1 + grid.row(start, at));
            self.keep(one, other, column - start);
            column = if from > at { start } else { start - 1 };
            at = from;
        }
        self.keep(origin.0, origin.1, column);
    }
}

/// Two lists, the one across and the other down. An item that goes is a step to
/// the right, one that comes a step down, and one that stays a step along the
/// diagonal, which costs nothing. The points of a diagonal have a column that is
/// more than their row by the same number, negative ones among them; the
/// diagonal stands in a list at that number and [`Self::zero`].
struct Grid {
    across: usize,
    down: usize,
}

impl Grid {
    /// Where the diagonal from the start stands.
    const fn zero(&self) -> usize {
        self.down + 1
    }

    /// Where the one to the end stands.
    const fn goal(&self) -> usize {
        self.across + 1
    }

    /// The row of the point in `column` on the diagonal at `at`.
    const fn row(&self, column: usize, at: usize) -> usize {
        column + self.zero() - at
    }

    /// The column that one more change leads to on the diagonal at `at`, the
    /// farther one of two, and where the diagonal stands that it comes from;
    /// `end` gives the farthest column on that one so far.
    fn step(&self, at: usize, end: impl Fn(usize) -> Option<usize>) -> Option<(usize, usize)> {
        let down = end(at + 1).filter(|&column| self.row(column, at) <= self.down);
        let right = end(at - 1).filter(|&column| column < self.across);
        let right = right.map(|column| column + 1);
        if down >= right {
            down.map(|column| (column, at + 1))
        } else {
            right.map(|column| (column, at - 1))
        }
    }
}

/// `number`, or the largest one up to `limit`, one at the least, that is as even
/// as it is.
const fn as_even(number: usize, limit: usize) -> usize {
    if number <= limit {
        number
    } else {
        limit - (number - limit) % 2
    }
}

/// As many of `pairs` as have both of their numbers in order; the first ones
/// are in order already.
fn longest_in_order(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // For every length the pair that ends the row of that length with the
    // smallest second number, and for every pair the one before it.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (index, (_, second)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&end| pairs[end].1 < *second);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    let last = ends.last().copied();
    let row = std::iter::successors(last, |&index| before[index]);
    let mut row: Vec<_> = row.map(|index| pairs[index]).collect();
    row.reverse();
    row
}

#[cfg(test)]
mod tests;
