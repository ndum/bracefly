//! New texts for many places of a text at once, as Replace and Replace All of
//! the search put them in: into the text of a tab as one step of undo, or into
//! the text of a file on disk. The list knows where every place lies
//! afterwards, and it can be turned around to take the change back.

use std::ops::Range;

use crate::history::{Change, Piece};
use crate::rope::Rope;

/// Up to this many places each is a change of its own; more of them join
/// where they lie close together.
pub(crate) const SINGLE: usize = 4000;
/// The most bytes between two places that join.
const GAP: usize = 512;
/// The most bytes that a joined change takes from the text, unless a single
/// place is larger.
const JOINED: usize = 32 * 1024;

/// New texts for ranges of a text, all in the coordinates of the text
/// before the change: the ranges in the order of the text and without
/// overlaps.
#[derive(Clone, Debug, Default)]
pub(crate) struct Replacements {
    ranges: Vec<Range<usize>>,
    /// The bytes that the ranges up to each one take, itself included.
    removed: Vec<usize>,
    /// The new texts one after the other.
    text: String,
    /// Where each new text ends in `text`.
    ends: Vec<usize>,
}

impl Replacements {
    /// Adds the place `range`, whose new text `write` appends to what it
    /// is given.
    pub(crate) fn push(&mut self, range: Range<usize>, write: impl FnOnce(&mut String)) {
        debug_assert!(
            self.ranges
                .last()
                .is_none_or(|last| last.end <= range.start),
            "the places come in the order of the text"
        );
        write(&mut self.text);
        self.removed
            .push(self.removed.last().copied().unwrap_or(0) + range.len());
        self.ranges.push(range);
        self.ends.push(self.text.len());
    }

    /// Adds the places of `more`, which lie behind these in the text.
    pub(crate) fn append(&mut self, more: Self) {
        if self.is_empty() {
            *self = more;
            return;
        }
        debug_assert!(
            more.first()
                .is_none_or(|first| self.last().is_some_and(|last| last.end <= first)),
            "the places come in the order of the text"
        );
        let removed = self.removed.last().copied().unwrap_or(0);
        let inserted = self.text.len();
        self.ranges.extend(more.ranges);
        self.removed
            .extend(more.removed.iter().map(|bytes| removed + bytes));
        self.text.push_str(&more.text);
        self.ends.extend(more.ends.iter().map(|end| inserted + end));
    }

    /// The number of places.
    pub(crate) const fn len(&self) -> usize {
        self.ranges.len()
    }

    /// Whether there is no place.
    pub(crate) const fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Where the first place starts.
    pub(crate) fn first(&self) -> Option<usize> {
        self.ranges.first().map(|range| range.start)
    }

    /// The last place.
    pub(crate) fn last(&self) -> Option<&Range<usize>> {
        self.ranges.last()
    }

    /// The new text of place `index`.
    fn new_text(&self, index: usize) -> &str {
        let start = index.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.text[start..self.ends[index]]
    }

    /// Where `at` lies after the change, as a cursor moves with an edit:
    /// unmoved before the first place, after the new text at the end of a
    /// place, and at the start of a place inside it.
    pub(crate) fn moved(&self, at: usize) -> usize {
        // The places that end at or before `at`.
        let passed = self.ranges.partition_point(|range| range.end <= at);
        let at = match self.ranges.get(passed) {
            Some(range) if range.start < at => range.start,
            _ => at,
        };
        match passed.checked_sub(1) {
            Some(last) => at - self.removed[last] + self.ends[last],
            None => at,
        }
    }

    /// Where `range` lies after the change: new text right before or right
    /// after it does not become part of it.
    pub(crate) fn moved_range(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.moved(range.start);
        // The places before the end of the range; one that puts new text in
        // right there comes after it.
        let passed = self
            .ranges
            .partition_point(|place| place.end <= range.end && place.start < range.end);
        let end = match self.ranges.get(passed) {
            Some(place) if place.start < range.end => place.start,
            _ => range.end,
        };
        let end = passed
            .checked_sub(1)
            .map_or(end, |last| end - self.removed[last] + self.ends[last]);
        start..end.max(start)
    }

    /// The places as the changes they become, each a range of places: one by
    /// one, or, when there are very many, joined with the text between them,
    /// which spares a million small changes in a large text.
    pub(crate) fn changes(&self) -> Vec<Range<usize>> {
        let mut changes: Vec<Range<usize>> = Vec::new();
        for (index, range) in self.ranges.iter().enumerate() {
            if self.ranges.len() > SINGLE
                && let Some(last) = changes.last_mut()
                && range.start - self.ranges[last.end - 1].end <= GAP
                && range.end - self.ranges[last.start].start <= JOINED
            {
                last.end = index + 1;
            } else {
                changes.push(index..index + 1);
            }
        }
        changes
    }

    /// The change of `text` that the places `places` become together.
    pub(crate) fn change(&self, places: Range<usize>, text: &Rope) -> Change {
        let at = self.ranges[places.start].start;
        let end = self.ranges[places.end - 1].end;
        let removed = text.slice_to_string(at..end);
        let mut inserted = String::with_capacity(removed.len());
        let mut kept = Vec::with_capacity(places.len());
        for index in places.clone() {
            if index > places.start {
                let between = self.ranges[index - 1].end - at..self.ranges[index].start - at;
                kept.push(Piece {
                    old: between.start,
                    new: inserted.len(),
                    length: between.len(),
                });
                inserted.push_str(&removed[between]);
            }
            inserted.push_str(self.new_text(index));
        }
        if places.len() > 1 {
            // What stands right behind the last place stays behind it.
            kept.push(Piece {
                old: removed.len(),
                new: inserted.len(),
                length: 0,
            });
        }
        Change {
            at,
            removed,
            inserted,
            kept: kept.into(),
        }
    }

    /// `text` with the new texts in their places, in pieces one after the
    /// other.
    pub(crate) fn pieces<'a>(&'a self, text: &'a str) -> impl Iterator<Item = &'a str> {
        (0..=self.len()).flat_map(move |index| {
            let from = index.checked_sub(1).map_or(0, |last| self.ranges[last].end);
            match self.ranges.get(index) {
                Some(place) => [&text[from..place.start], self.new_text(index)],
                None => [&text[from..], ""],
            }
        })
    }

    /// The length of `text` with the new texts in their places.
    pub(crate) fn new_length(&self, text: &str) -> usize {
        text.len() - self.removed.last().copied().unwrap_or(0) + self.text.len()
    }

    /// Appends `text` with the new texts in their places to `out`.
    pub(crate) fn apply(&self, text: &str, out: &mut String) {
        out.reserve(self.new_length(text));
        out.extend(self.pieces(text));
    }

    /// What takes these replacements back: put into the text that they make
    /// of `text`, it gives `text` again.
    pub(crate) fn reversed(&self, text: &str) -> Self {
        let mut back = Self::default();
        for (index, range) in self.ranges.iter().enumerate() {
            let removed = self.removed[index] - range.len();
            let inserted = self.ends[index] - self.new_text(index).len();
            let start = range.start - removed + inserted;
            back.push(start..start + self.new_text(index).len(), |out| {
                out.push_str(&text[range.clone()]);
            });
        }
        back
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::ops::Range;

    use super::{Replacements, SINGLE};
    use crate::rope::Rope;
    use crate::testing::Random;

    /// The replacements that put each text into its place.
    pub(crate) fn replacements(places: &[(Range<usize>, &str)]) -> Replacements {
        let mut all = Replacements::default();
        for (range, text) in places {
            all.push(range.clone(), |out| out.push_str(text));
        }
        all
    }

    fn applied(all: &Replacements, text: &str) -> String {
        let mut out = String::new();
        all.apply(text, &mut out);
        out
    }

    #[test]
    fn a_place_moves_with_the_new_texts_before_it() {
        let moves = replacements(&[(2..4, "xyz"), (6..6, "--"), (8..10, "")]);
        for (at, moved) in [
            (0, 0),
            (2, 2),
            // Inside a place: its start.
            (3, 2),
            // At its end: after the new text.
            (4, 5),
            (5, 6),
            // At an insertion: after it.
            (6, 9),
            (8, 11),
            (9, 11),
            (10, 11),
            (12, 13),
        ] {
            assert_eq!(moves.moved(at), moved, "from {at}");
        }
        // A range takes in no new text beside it, only that inside.
        for (range, moved) in [(0..2, 0..2), (4..6, 5..7), (6..8, 9..11), (0..6, 0..7)] {
            assert_eq!(moves.moved_range(&range), moved, "{range:?}");
        }
    }

    #[test]
    fn the_new_texts_go_in_and_come_out_again() {
        let text = "one two one\nthree \u{E4}one";
        let all = replacements(&[(0..3, "1"), (8..11, "first"), (20..23, ""), (23..23, "!")]);
        let changed = applied(&all, text);
        assert_eq!(changed, "1 two first\nthree \u{E4}!");
        assert_eq!(applied(&all.reversed(text), &changed), text);
        // Places side by side, of which nothing is left, and one that puts
        // text in without taking any.
        let all = replacements(&[(0..1, ""), (1..2, ""), (2..2, "xy"), (2..3, "")]);
        assert_eq!(applied(&all, "abcd"), "xyd");
        assert_eq!(applied(&all.reversed("abcd"), "xyd"), "abcd");
        // None leaves the text as it is.
        assert_eq!(applied(&Replacements::default(), "a"), "a");
        assert!(Replacements::default().reversed("a").is_empty());
        assert_eq!(all.first(), Some(0));
    }

    #[test]
    fn places_that_come_in_parts_are_like_those_in_one_go() {
        let mut random = Random(0x9C_A99E);
        for _ in 0..200 {
            let (text, whole, expected) = random_places(&mut random, 12);
            let mut all = Replacements::default();
            let mut next = 0;
            while next < whole.len() {
                let end = (next + random.below(4)).min(whole.len());
                let mut part = Replacements::default();
                for index in next..end {
                    let new = whole.new_text(index);
                    part.push(whole.ranges[index].clone(), |out| out.push_str(new));
                }
                all.append(part);
                next = end;
            }
            assert_eq!(applied(&all, &text), expected);
            assert_eq!(all.new_length(&text), expected.len());
            assert_eq!(applied(&all.reversed(&text), &expected), text);
            for at in 0..=text.len() {
                assert_eq!(all.moved(at), whole.moved(at), "{at} in {text:?}");
            }
        }
    }

    #[test]
    fn very_many_places_close_together_join() {
        // Every "a" of a text with more places than stay single, some of
        // them far apart.
        let mut text = "ab, ".repeat(SINGLE);
        text.push_str(&"x".repeat(2000));
        text.push_str(&"ab\u{E4}\n".repeat(SINGLE));
        let mut all = Replacements::default();
        for (at, _) in text.match_indices('a') {
            all.push(at..at + 1, |out| out.push_str("\u{F6}!"));
        }
        assert_eq!(all.len(), 2 * SINGLE);
        let changes = all.changes();
        assert!(changes.len() < 10, "{} changes", changes.len());
        // Together they are what one change after the other gives.
        let mut rope = Rope::from(text.as_str());
        for places in changes.into_iter().rev() {
            let change = all.change(places, &rope);
            rope.replace(
                change.at..change.at + change.removed.len(),
                &change.inserted,
            );
        }
        let expected = text.replace('a', "\u{F6}!");
        assert_eq!(rope.to_string(), expected);
        assert_eq!(applied(&all, &text), expected);
        assert_eq!(applied(&all.reversed(&text), &expected), text);
    }

    /// A text of `pieces` random pieces, replacements for it and the text
    /// they make, put together by hand.
    pub(crate) fn random_places(
        random: &mut Random,
        pieces: usize,
    ) -> (String, Replacements, String) {
        const PIECES: &[&str] = &["a", "bc", "\n", "\r\n", "\u{E4}", "\u{1F600}", " ", "x"];
        let text: String = (0..pieces)
            .map(|_| PIECES[random.below(PIECES.len())])
            .collect();
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|&at| text.is_char_boundary(at))
            .collect();
        let mut all = Replacements::default();
        let (mut expected, mut copied, mut next) = (String::new(), 0, 0);
        while next < boundaries.len() {
            let start = boundaries[next];
            let last = (next + random.below(3)).min(boundaries.len() - 1);
            let end = boundaries[last];
            let new: String = (0..random.below(3))
                .map(|_| PIECES[random.below(PIECES.len())])
                .collect();
            all.push(start..end, |out| out.push_str(&new));
            expected.push_str(&text[copied..start]);
            expected.push_str(&new);
            copied = end;
            next = last + 1 + random.below(4);
        }
        expected.push_str(&text[copied..]);
        (text, all, expected)
    }

    #[test]
    fn random_places_go_into_a_string_and_come_back() {
        let mut random = Random(0x7E7E_1234_5678_9ABC);
        for round in 0..2_000 {
            let pieces = random.below(40);
            let (text, all, expected) = random_places(&mut random, pieces);
            assert_eq!(applied(&all, &text), expected, "round {round}");
            let back = all.reversed(&text);
            assert_eq!(applied(&back, &expected), text, "round {round}");
            // Turned around twice it is the same again.
            let forth = back.reversed(&expected);
            assert_eq!(applied(&forth, &text), expected, "round {round}");
        }
    }
}
