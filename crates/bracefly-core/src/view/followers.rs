//! The places that move along with a change of the text: those of the other
//! cursors, and the closing brackets that the editor inserted.
//!
//! An action at several cursors goes from the last one in the text to the
//! first, so that each of its changes lies before the cursors that have acted.
//! It moves all of them by the same, which is noted once for all. Only the few
//! places that a change touches are looked at one by one, and an action at very
//! many cursors takes a time that grows with their number.

use std::ops::Range;

use super::cursors::Cursor;

/// The cursors that have acted, while an action goes over all of them.
#[derive(Clone, Debug, Default)]
pub(super) struct Acted {
    /// In the order they acted, so that the last one is the nearest to the
    /// next change. With each goes the first place of it and of all before it
    /// in the list. Every place lacks what `moved` holds.
    cursors: Vec<(Cursor, usize)>,
    /// How far the changes moved all of them. It wraps around, because they
    /// also move towards the start.
    moved: usize,
}

impl Acted {
    /// The first place of any of them.
    fn first(&self) -> Option<usize> {
        let (_, first) = self.cursors.last()?;
        Some(first.wrapping_add(self.moved))
    }

    /// Adds `cursor`, which has acted now.
    pub(super) fn push(&mut self, cursor: Cursor) {
        let start = cursor.start();
        let first = self.first().map_or(start, |first| first.min(start));
        let back = self.moved.wrapping_neg();
        self.cursors
            .push((cursor.moved_by(back), first.wrapping_add(back)));
    }

    /// Takes out the one that acted last.
    pub(super) fn pop(&mut self) -> Option<Cursor> {
        let (cursor, _) = self.cursors.pop()?;
        Some(cursor.moved_by(self.moved))
    }

    /// Takes out the one that acted last, unless all of them lie from `end`
    /// on.
    pub(super) fn pop_before(&mut self, end: usize) -> Option<Cursor> {
        self.first().filter(|first| *first < end)?;
        self.pop()
    }

    /// Moves them along with a change that replaced `range` by `inserted`
    /// bytes, all of them behind it.
    pub(super) const fn follow(&mut self, range: &Range<usize>, inserted: usize) {
        self.moved = difference(self.moved, range, inserted);
    }

    /// Moves them along with a change that replaced `range` by `inserted`
    /// bytes.
    pub(super) fn shift(&mut self, range: &Range<usize>, inserted: usize) {
        let mut touched = Vec::new();
        while let Some(cursor) = self.pop_before(range.end) {
            touched.push(cursor.shifted(range, inserted));
        }
        self.follow(range, inserted);
        while let Some(cursor) = touched.pop() {
            self.push(cursor);
        }
    }
}

/// `moved` after a change that replaced `range` by `inserted` bytes before
/// what moves.
const fn difference(moved: usize, range: &Range<usize>, inserted: usize) -> usize {
    moved
        .wrapping_add(inserted)
        .wrapping_sub(range.end - range.start)
}

/// The places of the closing brackets that the editor inserted, each once, in
/// the order of the text. They are parted at the last place that was asked for
/// or changed.
#[derive(Clone, Debug, Default)]
pub(super) struct Closers {
    /// Those before it, the nearest last.
    before: Vec<usize>,
    /// Those from it on, the nearest last. They lack what `moved` holds.
    behind: Vec<usize>,
    /// How far the changes moved those behind, as in [`Acted`].
    moved: usize,
}

impl Closers {
    /// Parts them at `at`.
    fn part(&mut self, at: usize) {
        while let Some(place) = self.before.pop_if(|place| *place >= at) {
            self.behind.push(place.wrapping_sub(self.moved));
        }
        let moved = self.moved;
        while let Some(place) = self.behind.pop_if(|place| place.wrapping_add(moved) < at) {
            self.before.push(place.wrapping_add(moved));
        }
    }

    /// Whether one is at `at`.
    pub(super) fn has(&mut self, at: usize) -> bool {
        self.part(at);
        self.behind.last() == Some(&at.wrapping_sub(self.moved))
    }

    /// Adds one at `at`.
    pub(super) fn add(&mut self, at: usize) {
        if !self.has(at) {
            self.behind.push(at.wrapping_sub(self.moved));
        }
    }

    /// Takes away the one at `at`; returns whether there was one.
    pub(super) fn take(&mut self, at: usize) -> bool {
        self.has(at) && self.behind.pop().is_some()
    }

    /// Moves them along with a change that replaced `range` by `inserted`
    /// bytes; one inside the range is gone.
    pub(super) fn shift(&mut self, range: &Range<usize>, inserted: usize) {
        self.part(range.end);
        while self.before.pop_if(|at| *at >= range.start).is_some() {}
        self.moved = difference(self.moved, range, inserted);
    }

    /// Forgets all of them.
    pub(super) fn clear(&mut self) {
        self.before.clear();
        self.behind.clear();
    }

    /// Their places, in the order of the text.
    pub(super) fn places(&self) -> impl Iterator<Item = usize> {
        let behind = self.behind.iter().rev();
        let before = self.before.iter().copied();
        before.chain(behind.map(|place| place.wrapping_add(self.moved)))
    }
}

impl FromIterator<usize> for Closers {
    fn from_iter<I: IntoIterator<Item = usize>>(places: I) -> Self {
        let mut before: Vec<usize> = places.into_iter().collect();
        before.sort_unstable();
        before.dedup();
        Self {
            before,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{Acted, Closers};
    use crate::testing::Random;
    use crate::view::TextView;
    use crate::view::cursors::Cursor;

    /// A change somewhere among the first `length` places, now and then an
    /// insertion.
    fn random_change(random: &mut Random, length: usize) -> (Range<usize>, usize) {
        let start = random.below(length);
        let removed = [0, 0, 1, 3, 40][random.below(5)];
        (start..start + removed, [0, 1, 2, 30][random.below(4)])
    }

    #[test]
    fn cursors_that_have_acted_move_as_if_each_was_moved_alone() {
        let mut random = Random(0x9C_0A01);
        let mut touched = 0;
        for _ in 0..200 {
            let (mut acted, mut alone) = (Acted::default(), Vec::new());
            // Each cursor acts somewhere before most of the others, and in
            // some runs anywhere.
            let is_in_order = random.below(4) > 0;
            let mut at = 2_000;
            for stamp in 0..60 {
                at = if is_in_order {
                    at - random.below(30)
                } else {
                    100 + random.below(1_000)
                };
                let anchor = [None, Some(at + 1), Some(at + 9), Some(at - 7)][random.below(4)];
                let cursor = Cursor {
                    goal_column: (stamp % 3 == 0).then_some(at),
                    ..Cursor::at(at, anchor, stamp)
                };
                acted.push(cursor);
                alone.push(cursor);
                let (range, inserted) = match random.below(3) {
                    0 => random_change(&mut random, 3_000),
                    // Right at the cursor.
                    1 => (at - 1..at, random.below(3)),
                    _ => (at..at, 1),
                };
                acted.shift(&range, inserted);
                touched += alone.iter().filter(|c| c.start() < range.end).count();
                for cursor in &mut alone {
                    *cursor = cursor.shifted(&range, inserted);
                }
            }
            let mut copy = acted.clone();
            let popped: Vec<Cursor> = std::iter::from_fn(|| copy.pop()).collect();
            alone.reverse();
            assert_eq!(popped, alone);
            // Those that may lie before a place come out, and no other one
            // lies before it.
            let end = 500 + random.below(1_500);
            while acted.pop_before(end).is_some() {}
            while let Some(cursor) = acted.pop() {
                assert!(cursor.start() >= end);
            }
        }
        assert!(touched > 1_000, "only {touched}");
    }

    #[test]
    fn cursors_that_are_still_to_act_move_as_if_each_was_moved_alone() {
        let mut random = Random(0x9C_0A03);
        let (mut moved, mut right_there) = (0, 0);
        for _ in 0..2_000 {
            // In the order of the text, some with a selection and some of
            // them side by side.
            let mut at = 0;
            let others: Vec<Cursor> = (0..random.below(12))
                .map(|stamp| {
                    at += random.below(4);
                    let start = at;
                    at += 1 + random.below(4);
                    let (cursor, anchor) = match random.below(3) {
                        0 => (start, None),
                        1 => (start, Some(at)),
                        _ => (at, Some(start)),
                    };
                    Cursor::at(cursor, anchor, stamp as u64)
                })
                .collect();
            let (range, inserted) = random_change(&mut random, 60);
            let mut view = TextView::new("".into());
            view.others.clone_from(&others);
            view.shift_followers(&range, inserted);
            let alone: Vec<Cursor> = others
                .iter()
                .map(|other| other.shifted(&range, inserted))
                .collect();
            assert_eq!(view.others, alone, "{range:?}, {inserted}");
            moved += usize::from(alone != others);
            let is_there = |other: &&Cursor| other.end() == range.start;
            let there = others.iter().filter(is_there).count();
            right_there += usize::from(there > 0 && alone != others);
        }
        assert!(moved > 300 && right_there > 50, "{moved}, {right_there}");
    }

    #[test]
    fn closing_brackets_move_as_if_each_was_moved_alone() {
        let mut random = Random(0x9C_0A02);
        let (mut gone, mut found) = (0, 0);
        for _ in 0..200 {
            let start: Vec<usize> = (0..random.below(20)).map(|_| random.below(900)).collect();
            let mut closers: Closers = start.iter().copied().collect();
            let mut alone: std::collections::BTreeSet<usize> = start.into_iter().collect();
            for _ in 0..80 {
                let at = random.below(900);
                match random.below(5) {
                    0 => {
                        closers.add(at);
                        alone.insert(at);
                    }
                    1 => {
                        // Mostly one that is there.
                        let near = alone.range(at..).next().copied();
                        let at = near.filter(|_| random.below(4) > 0).unwrap_or(at);
                        assert_eq!(closers.has(at), alone.contains(&at));
                        found += usize::from(alone.contains(&at));
                        assert_eq!(closers.take(at), alone.remove(&at));
                    }
                    2 if random.below(20) == 0 => {
                        closers.clear();
                        alone.clear();
                    }
                    _ => {
                        let (range, inserted) = random_change(&mut random, 900);
                        closers.shift(&range, inserted);
                        let before = alone.len();
                        alone.retain(|at| !range.contains(at));
                        gone += before - alone.len();
                        let moved = |at: usize| {
                            if at >= range.end {
                                at - range.len() + inserted
                            } else {
                                at
                            }
                        };
                        alone = alone.into_iter().map(moved).collect();
                    }
                }
                assert!(closers.places().eq(alone.iter().copied()));
            }
        }
        assert!(gone > 100 && found > 500, "{gone} gone, {found} found");
    }
}
