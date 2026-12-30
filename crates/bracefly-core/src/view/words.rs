//! Words in the text: Ctrl, on the Mac Option, with Left and Right moves the
//! cursor to the start of a word and to its end, with Backspace and Delete it
//! deletes as far, and a double click selects one. What a word is stands in
//! [`crate::words`].

use std::ops::Range;

use super::TextView;
use crate::words::{CharClass, Runs};

/// How much of a long line before a place is read first, in bytes; less in
/// tests, so that short lines count as long there.
const PIECE: usize = if cfg!(test) { 64 } else { 1024 };

impl TextView {
    /// Where a move by a word to the left goes from `index`; `deletes` when
    /// it deletes as far.
    pub(super) fn word_left(&self, index: usize, deletes: bool) -> usize {
        let line = self.text.byte_to_line(index);
        let start = self.text.line_to_byte(line);
        match self.last_run(start..index, |class| class != CharClass::Space) {
            Some(word) => word,
            None if deletes && index > start => start,
            // Over the line ending.
            None => line.checked_sub(1).map_or(0, |line| self.content_end(line)),
        }
    }

    /// Where a move by a word to the right goes from `index`, as
    /// [`Self::word_left`].
    pub(super) fn word_right(&self, index: usize, deletes: bool) -> usize {
        let line = self.text.byte_to_line(index);
        let end = self.content_end(line);
        let word = self
            .runs(index..end)
            .find(|(class, _)| *class != CharClass::Space);
        match word {
            Some((_, word)) => index + word.end,
            None if deletes && index < end => end,
            None => self.line_end_with_ending(line),
        }
    }

    /// What a double click at `index`, a cluster boundary, selects: the word
    /// or the run of spaces there, and of other characters a single one. At
    /// the end of a line it is the last of it.
    pub(super) fn word_of(&self, index: usize) -> Range<usize> {
        let line = self.text.byte_to_line(index);
        let (line_start, line_end) = (self.text.line_to_byte(line), self.content_end(line));
        if line_start == line_end {
            return index..index;
        }
        let at = if index < line_end {
            index
        } else {
            self.previous_cluster(line_end)
        };
        let after = self.next_cluster(at).min(line_end);
        let Some((class, run)) = self.runs(at..line_end).next() else {
            return index..index;
        };
        if class == CharClass::Other {
            return at..after;
        }
        let start = self
            .last_run(line_start..after, |other| other == class)
            .unwrap_or(at);
        start..at + run.end
    }

    /// The runs of the clusters in `range`, counted from its start.
    fn runs(&self, range: Range<usize>) -> impl Iterator<Item = (CharClass, Range<usize>)> {
        Runs::new(self.text.chunks(range).flat_map(str::chars), char::len_utf8)
    }

    /// Where the last run in `range` starts that `wanted` takes. The range
    /// begins with a line; of a long one only the end is read, as far back
    /// as the run needs.
    fn last_run(&self, range: Range<usize>, wanted: impl Fn(CharClass) -> bool) -> Option<usize> {
        let mut length = PIECE;
        loop {
            let from = if range.len() > length {
                self.text.floor_char_boundary(range.end - length)
            } else {
                range.start
            };
            let run = self
                .runs(from..range.end)
                .filter(|(class, _)| wanted(*class))
                .last()
                .map(|(_, run)| run.start);
            // A run near the start of the piece may begin before it, and the
            // piece itself may begin inside a cluster.
            if from == range.start || run.is_some_and(|start| start > length / 2) {
                return run.map(|start| from + start);
            }
            length *= 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::super::tests::{TestPlatform, click, command, press, typed, viewport};
    use super::TextView;
    use crate::rope::Rope;
    use crate::testing::Random;
    use crate::ui::{App, Command, Event, Key, Modifiers};
    use crate::unicode::boundaries;
    use crate::words::CharClass;

    /// Presses `key` with Control, and with Shift when `shift`.
    fn by_word(view: &mut TextView, key: Key, shift: bool) -> bool {
        let modifiers = Modifiers {
            shift,
            control: true,
            alt: false,
        };
        view.handle(
            &Event::Key { key, modifiers },
            &viewport(160),
            &mut TestPlatform::default(),
        )
    }

    /// The places the cursor stops at while `key` is pressed with Control,
    /// until it stays.
    fn stops(view: &mut TextView, key: Key) -> Vec<usize> {
        let mut stops = Vec::new();
        while by_word(view, key, false) && stops.last() != Some(&view.cursor) {
            stops.push(view.cursor);
        }
        stops.dedup();
        stops
    }

    #[test]
    fn the_cursor_goes_from_word_to_word() {
        let text = "fn main() {\r\n    größe_2 += 1;  \r\n}";
        let mut view = TextView::new(Rope::from(text));
        let ends = [
            "fn",
            "main",
            "()",
            "{",
            "    größe_2",
            " +=",
            " 1",
            ";",
            "  \r\n",
            "}",
        ];
        // The first line ending goes with nothing after the brace, the second
        // one with the spaces before it.
        let mut at = 0;
        let mut expected = Vec::new();
        for (index, word) in ends.iter().enumerate() {
            at += word.len();
            if matches!(index, 1 | 3) {
                at += 1;
            }
            if index == 4 {
                expected.push(at - word.len() + 2);
                at += 2;
            }
            expected.push(at);
        }
        assert_eq!(expected.last(), Some(&text.len()));
        assert_eq!(stops(&mut view, Key::Right), expected);
        // To the left the starts of the words, and past the indentation the
        // end of the line before.
        let starts: Vec<usize> = [
            "}", ";  \r", "1;", "+=", "größe", "\r\n    ", "{", "()", "main", "fn",
        ]
        .iter()
        .map(|word| text.rfind(word).expect("the word"))
        .collect();
        let mut starts = starts;
        starts[0] = text.len() - 1;
        starts.insert(1, text.len() - 3);
        assert_eq!(stops(&mut view, Key::Left), starts);
    }

    #[test]
    fn shift_selects_by_words_and_a_move_without_it_goes_on_from_the_cursor() {
        let mut view = TextView::new(Rope::from("one two three four"));
        by_word(&mut view, Key::Right, false);
        by_word(&mut view, Key::Right, true);
        by_word(&mut view, Key::Right, true);
        assert_eq!(view.selected(), Some(3..13));
        // Not to the edge of the selection, but a word on from the cursor.
        by_word(&mut view, Key::Left, false);
        assert_eq!((view.selected(), view.cursor), (None, 8));
        by_word(&mut view, Key::Left, true);
        assert_eq!(view.selected(), Some(4..8));
        by_word(&mut view, Key::Right, false);
        assert_eq!((view.selected(), view.cursor), (None, 7));
    }

    #[test]
    fn a_word_is_deleted_as_far_as_the_cursor_would_go_and_a_line_ending_alone() {
        let mut view = TextView::new(Rope::from("one two  \r\n  three\r\n"));
        let left = |view: &mut TextView| {
            by_word(view, Key::Backspace, false);
            view.text.to_string()
        };
        command(&mut view, Command::SelectAll);
        press(&mut view, Key::Right);
        assert_eq!(left(&mut view), "one two  \r\n  three");
        assert_eq!(left(&mut view), "one two  \r\n  ");
        assert_eq!(left(&mut view), "one two  \r\n");
        assert_eq!(left(&mut view), "one two  ");
        assert_eq!(left(&mut view), "one ");
        assert_eq!(left(&mut view), "");
        assert!(!by_word(&mut view, Key::Backspace, false));
        // Each is a step of undo.
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one ");
        for _ in 0..5 {
            command(&mut view, Command::Undo);
        }
        assert_eq!(view.text.to_string(), "one two  \r\n  three\r\n");
        let right = |view: &mut TextView| {
            by_word(view, Key::Delete, false);
            view.text.to_string()
        };
        view.place_cursor(0, &viewport(160));
        assert_eq!(right(&mut view), " two  \r\n  three\r\n");
        assert_eq!(right(&mut view), "  \r\n  three\r\n");
        assert_eq!(right(&mut view), "\r\n  three\r\n");
        assert_eq!(right(&mut view), "  three\r\n");
        assert_eq!(right(&mut view), "\r\n");
        assert_eq!(right(&mut view), "");
        assert!(!by_word(&mut view, Key::Delete, false));
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "\r\n");
    }

    #[test]
    fn a_selection_goes_alone_and_an_inserted_pair_as_one() {
        let mut view = TextView::new(Rope::from("one two"));
        by_word(&mut view, Key::Right, true);
        by_word(&mut view, Key::Delete, false);
        assert_eq!(view.text.to_string(), " two");
        press(&mut view, Key::End);
        typed(&mut view, "(");
        assert_eq!(view.text.to_string(), " two()");
        by_word(&mut view, Key::Backspace, false);
        assert_eq!(view.text.to_string(), " two");
    }

    #[test]
    fn every_cursor_goes_by_its_own_word() {
        let mut view = TextView::new(Rope::from("a bb\nccc d\n(e)"));
        command(&mut view, Command::AddCursorBelow);
        command(&mut view, Command::AddCursorBelow);
        by_word(&mut view, Key::Right, false);
        let places = |view: &TextView| -> Vec<usize> {
            view.all_cursors()
                .iter()
                .map(|cursor| cursor.cursor)
                .collect()
        };
        assert_eq!(places(&view), [1, 8, 12]);
        by_word(&mut view, Key::Backspace, false);
        assert_eq!(view.text.to_string(), " bb\n d\ne)");
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "a bb\nccc d\n(e)");
    }

    #[test]
    fn a_long_run_is_one_word() {
        // Its start lies many pieces before the cursor.
        let run = "0123456789abcdef".repeat(1000);
        let mut view = TextView::new(Rope::from(format!("x ;{run}; y").as_str()));
        view.place_cursor(run.len(), &viewport(160));
        assert_eq!(view.word_of(view.cursor), 3..3 + run.len());
        by_word(&mut view, Key::Left, false);
        assert_eq!(view.cursor, 3);
        by_word(&mut view, Key::Right, false);
        assert_eq!(view.cursor, 3 + run.len());
        click(&mut view, 2, 5.0, 0.0, false);
        assert_eq!(view.selected(), Some(3..3 + run.len()));
    }

    /// A cluster of a text with its class; `None` for a line ending.
    type Cluster = (Range<usize>, Option<CharClass>);

    /// Where a move by a word goes from the start of cluster `at`, or how far
    /// it deletes, found cluster by cluster.
    fn slow(clusters: &[Cluster], at: usize, right: bool, deletes: bool) -> usize {
        let next = |at: usize| -> Option<(&Cluster, usize)> {
            if right {
                clusters.get(at).map(|cluster| (cluster, at + 1))
            } else {
                let before = at.checked_sub(1)?;
                Some((&clusters[before], before))
            }
        };
        let mut place = at;
        let mut word = None;
        while let Some(((_, class), after)) = next(place) {
            match class {
                None if word.is_none() && !(deletes && place != at) => return after,
                None => break,
                Some(CharClass::Space) if word.is_none() => {}
                class if word.is_none() || word == Some(class) => word = Some(class),
                _ => break,
            }
            place = after;
        }
        place
    }

    #[test]
    fn random_texts_have_the_words_found_cluster_by_cluster() {
        const PARTS: [&str; 18] = [
            "a",
            "bc",
            "_",
            "1",
            "é",
            "e\u{301}",
            "中",
            " ",
            "  ",
            "\t",
            "\u{a0}",
            ".",
            "(",
            "\"",
            "\u{1F468}\u{200D}\u{1F469}",
            "\u{1F1E8}\u{1F1ED}",
            "\r",
            "\u{301}",
        ];
        const RUNS: [&str; 4] = ["a", " ", "-", "e\u{301}"];
        let mut random = Random(0x5EED_0F0A_4D5E_7001);
        for _ in 0..200 {
            let mut text = String::new();
            for _ in 0..random.below(60) {
                match random.below(12) {
                    0 => text.push_str(random.pick(&["\n", "\r\n"])),
                    1 => text.push_str(&random.pick(&RUNS).repeat(random.below(120))),
                    _ => text.push_str(random.pick(&PARTS)),
                }
            }
            let view = TextView::new(Rope::from(text.as_str()));
            let bounds = boundaries(&text);
            let clusters: Vec<Cluster> = bounds
                .windows(2)
                .map(|ends| {
                    let cluster = &text[ends[0]..ends[1]];
                    let first = cluster.chars().next().expect("a character");
                    let class = (!cluster.ends_with('\n')).then(|| CharClass::of(first));
                    (ends[0]..ends[1], class)
                })
                .collect();
            let place = |index: usize| bounds.get(index).copied().unwrap_or(0);
            for at in 0..=clusters.len() {
                let index = place(at);
                for deletes in [false, true] {
                    let left = place(slow(&clusters, at, false, deletes));
                    assert_eq!(view.word_left(index, deletes), left, "{text:?} {index}");
                    let right = place(slow(&clusters, at, true, deletes));
                    assert_eq!(view.word_right(index, deletes), right, "{text:?} {index}");
                }
                // The run around the cluster at the place, or the last one of
                // its line.
                let class = |at: usize| clusters.get(at).and_then(|(_, class)| *class);
                let inside = if class(at).is_some() {
                    Some(at)
                } else {
                    at.checked_sub(1).filter(|&at| class(at).is_some())
                };
                let expected = inside.map_or(index..index, |inside| {
                    let (mut first, mut last) = (inside, inside);
                    if class(inside) != Some(CharClass::Other) {
                        while first > 0 && class(first - 1) == class(inside) {
                            first -= 1;
                        }
                        while class(last + 1) == class(inside) {
                            last += 1;
                        }
                    }
                    clusters[first].0.start..clusters[last].0.end
                });
                assert_eq!(view.word_of(index), expected, "{text:?} {index}");
            }
        }
    }
}
