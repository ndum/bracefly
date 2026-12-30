//! Lines and columns as people count them: both from one, the column in code
//! points with a tab to the next stop. Go to Line takes and shows them, and the
//! status bar shows them with what is selected.

use super::TextView;
use crate::rope::Evenness;

impl TextView {
    /// The column after `character` at `column`.
    fn column_after(&self, column: usize, character: char) -> usize {
        if character == '\t' {
            column + self.tab_width() - (column - 1) % self.tab_width()
        } else {
            column + 1
        }
    }

    /// The line and the column of byte `at`.
    pub(crate) fn line_and_column(&self, at: usize) -> (usize, usize) {
        let line = self.text.byte_to_line(at);
        let mut before = self.text.chunks_to_pass(self.text.line_to_byte(line)..at);
        let mut column = 1;
        loop {
            // Without a tab every character has a column of its own. Taking
            // them by their number keeps a very long line from holding up each
            // frame.
            column += before.pass(Evenness::InColumns, usize::MAX).1;
            let Some(chunk) = before.next() else {
                return (line + 1, column);
            };
            if chunk.contains('\t') {
                let characters = chunk.chars();
                column = characters.fold(column, |column, next| self.column_after(column, next));
            } else {
                column += chunk.chars().count();
            }
        }
    }

    /// The characters and the line breaks of the selection with the cursor,
    /// if there is one; a CRLF is one of each.
    pub(crate) fn selected_counts(&self) -> Option<(usize, usize)> {
        let selected = self.selected()?;
        let [(first, above), (last, below)] = [selected.start, selected.end].map(|at| {
            let before = self.text.summary_before(at);
            (before.chars - before.crlfs, before.line_feeds)
        });
        Some((last - first, below - above))
    }

    /// The place at `column` of `line`, both cut to what the text has. A
    /// column inside a tab or a grapheme cluster is at its start.
    pub(crate) fn place_at(&self, line: usize, column: usize) -> usize {
        let line = line.clamp(1, self.text.len_lines()) - 1;
        let bytes = self.content(line);
        let mut chunks = self.text.chunks_to_pass(bytes.clone());
        let (mut at, mut next) = (bytes.start, 1);
        loop {
            let ahead = column.saturating_sub(next);
            let (passed, count) = chunks.pass(Evenness::InColumns, ahead);
            at += passed;
            next += count;
            let Some(chunk) = chunks.next() else {
                return bytes.end;
            };
            for character in chunk.chars() {
                next = self.column_after(next, character);
                at += character.len_utf8();
                if column < next {
                    // The cluster that this character ends or lies in.
                    return self.previous_cluster(at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TextView;
    use crate::testing::Random;
    use crate::unicode::Segmenter;

    #[test]
    fn a_column_counts_code_points_and_a_tab_to_the_next_stop() {
        let view = TextView::new("one\n\ta\tbc\nü\u{6F22}x\n".into());
        // The places of the line `\ta\tbc`: a tab reaches columns 5 and 9.
        for (at, column) in [(4, 1), (5, 5), (6, 6), (7, 9), (8, 10), (9, 11)] {
            assert_eq!(view.line_and_column(at), (2, column), "byte {at}");
            assert_eq!(view.place_at(2, column), at, "column {column}");
        }
        // Inside a tab is at its start.
        assert_eq!(view.place_at(2, 4), 4);
        assert_eq!(view.place_at(2, 8), 6);
        // A letter of two bytes and a wide character are one column each.
        assert_eq!(view.line_and_column(12), (3, 2));
        assert_eq!(view.line_and_column(15), (3, 3));
        assert_eq!(view.place_at(3, 3), 15);
    }

    #[test]
    fn a_column_is_counted_alike_over_many_chunks() {
        // Stretches with and without tabs, each longer than a chunk.
        let plain = "a word, \u{FC}\u{6F22}\u{1F600}; ".repeat(12);
        let tabs = "\tone\t\ttwo \u{FC}".repeat(12);
        let line = format!("{plain}{tabs}{plain}\t{plain}");
        let view = TextView::new(format!("first\n{line}\nlast").as_str().into());
        let mut column = 1;
        for (at, character) in line.char_indices() {
            assert_eq!(view.line_and_column(6 + at), (2, column), "byte {at}");
            column += if character == '\t' {
                4 - (column - 1) % 4
            } else {
                1
            };
        }
        assert_eq!(view.line_and_column(6 + line.len()), (2, column));
    }

    /// Whole nodes of the rope are passed over; here every character of the
    /// line is looked at.
    #[test]
    fn places_and_columns_of_long_lines_are_found_as_by_going_over_them() {
        let parts = [
            "plain characters and \u{FC}ml\u{E4}uts, more than a chunk of them, and then some more",
            "\u{6F22}\u{5B57} between them",
            "e\u{301}\u{302}\u{303}",
            "\u{1F1E8}\u{1F1ED}",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\t",
            "x",
        ];
        let mut random = Random(0x9C_1700);
        for _ in 0..60 {
            let count = random.below(24);
            let line: String = (0..count).map(|_| random.pick(&parts)).collect();
            let view = TextView::new(format!("first\n{line}\nlast").as_str().into());
            // Where the cluster of each column starts.
            let mut places = vec![0];
            let (mut segmenter, mut cluster) = (Segmenter::new(), 0);
            for (at, character) in line.char_indices() {
                assert_eq!(view.line_and_column(6 + at), (2, places.len()), "{line:?}");
                if segmenter.next(character) {
                    cluster = at;
                }
                let next = match character {
                    '\t' => places.len() + 4 - (places.len() - 1) % 4,
                    _ => places.len() + 1,
                };
                places.resize(next, cluster);
            }
            let end = (2, places.len());
            assert_eq!(view.line_and_column(6 + line.len()), end, "{line:?}");
            for (column, &place) in places.iter().enumerate().skip(1) {
                assert_eq!(view.place_at(2, column), 6 + place, "{column} of {line:?}");
            }
            assert_eq!(view.place_at(2, places.len()), 6 + line.len());
        }
    }

    #[test]
    fn a_selection_counts_code_points_and_a_crlf_as_one() {
        let text = "a\u{FC}\r\n\r\nb\nc\r\u{1F600}e\u{301}";
        for (from, to, characters, line_breaks) in [
            (0, 3, 2, 0),
            (0, 5, 3, 1),
            (3, 7, 2, 2),
            (1, 9, 5, 3),
            // A carriage return alone is a character and no line break.
            (9, 11, 2, 0),
            (0, text.len(), 11, 3),
        ] {
            for (anchor, cursor) in [(from, to), (to, from)] {
                let mut view = TextView::new(text.into());
                (view.anchor, view.cursor) = (Some(anchor), cursor);
                let counts = Some((characters, line_breaks));
                assert_eq!(view.selected_counts(), counts, "{anchor} to {cursor}");
            }
        }
        let mut view = TextView::new(text.into());
        assert_eq!(view.selected_counts(), None);
        view.anchor = Some(0);
        assert_eq!(view.selected_counts(), None);
    }

    #[test]
    fn a_place_outside_the_text_is_cut_to_it() {
        let view = TextView::new("one\r\ntwo\r\n".into());
        assert_eq!(view.place_at(0, 0), 0);
        assert_eq!(view.place_at(1, 99), 3);
        assert_eq!(view.place_at(2, usize::MAX), 8);
        // The line after the last line break is one, too.
        assert_eq!(view.place_at(3, 2), 10);
        assert_eq!(view.place_at(usize::MAX, 1), 10);
        assert_eq!(view.line_and_column(10), (3, 1));
        assert_eq!(TextView::new("".into()).place_at(7, 7), 0);
    }

    #[test]
    fn a_column_inside_a_cluster_is_at_its_start() {
        // `e` with an accent of its own, then a family of two joined emoji.
        let view = TextView::new("e\u{301}x\u{1F468}\u{200D}\u{1F469}y".into());
        for (column, at) in [
            (1, 0),
            (2, 0),
            (3, 3),
            (4, 4),
            (5, 4),
            (6, 4),
            (7, 15),
            (8, 16),
        ] {
            assert_eq!(view.place_at(1, column), at, "column {column}");
        }
        assert_eq!(view.line_and_column(4), (1, 4));
        assert_eq!(view.line_and_column(15), (1, 7));
    }
}
