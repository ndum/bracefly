//! The places in a text as macOS counts them for screen readers, in units of
//! UTF-16.

use bracefly_core::access::{Span, Text, Unit};

/// A stretch of a text by its first unit and the number of its units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Units {
    pub start: usize,
    pub count: usize,
}

impl Units {
    /// The one without a length at the unit `start`.
    pub(crate) const fn at(start: usize) -> Self {
        Self { start, count: 0 }
    }

    /// The units of `span` in `text`, from its start to its end, whichever comes first.
    pub(crate) fn of(text: &Text, span: Span) -> Self {
        let Span { start, end } = text.settled(Span {
            start: span.start.min(span.end),
            end: span.start.max(span.end),
        });
        let [start, end] = [start, end].map(|at| text.content.byte_to_utf16(at));
        Self {
            start,
            count: end - start,
        }
    }

    /// Its bytes in `text`, as far as that goes.
    pub(crate) fn span(self, text: &Text) -> Span {
        let all = text.content.len_utf16();
        let end = self.start.saturating_add(self.count).min(all);
        let [start, end] = [self.start.min(all), end].map(|at| text.content.utf16_to_byte(at));
        Span { start, end }
    }

    /// What is selected in `text` with the cursor that was added last.
    pub(crate) fn selected(text: &Text) -> Self {
        let (start, end) = text.selected.last().copied().unwrap_or_default();
        Self::of(text, Span { start, end })
    }

    /// All that is selected in `text`, from the start to the end.
    pub(crate) fn all_selected(text: &Text) -> Vec<Self> {
        let all = text.selected.iter();
        let all = all.map(|&(start, end)| Self::of(text, Span { start, end }));
        let mut all: Vec<Self> = all.collect();
        all.sort_unstable_by_key(|own| own.start);
        all
    }

    /// What shows of `text`.
    pub(crate) fn shown(text: &Text) -> Self {
        let ends = text.rows.first().zip(text.rows.last());
        ends.map_or_else(Self::default, |(first, last)| {
            let span = Span {
                start: first.bytes.start,
                end: last.end,
            };
            Self::of(text, span)
        })
    }

    /// The line `line` of `text` with its ending, counted from zero; `None` behind the last
    /// one.
    pub(crate) fn line(text: &Text, line: usize) -> Option<Self> {
        let is_there = line < text.content.len_lines();
        let start = is_there.then(|| text.content.line_to_byte(line))?;
        Some(Self::of(text, text.unit_at(start, Unit::Line)))
    }

    /// The line of `text` in which the unit `at` lies.
    pub(crate) fn line_at(text: &Text, at: usize) -> usize {
        text.content.byte_to_line(Self::at(at).span(text).start)
    }

    /// The `unit` of `text` in which the unit `at` lies.
    pub(crate) fn around(text: &Text, at: usize, unit: Unit) -> Self {
        Self::of(text, text.unit_at(Self::at(at).span(text).start, unit))
    }
}

#[cfg(test)]
mod tests {
    use super::Units;
    use bracefly_core::Rope;
    use bracefly_core::access::{Row, Span, Text, Unit};

    const fn units(start: usize, count: usize) -> Units {
        Units { start, count }
    }

    /// Two lines, with a letter of two bytes and a picture of two units and four bytes.
    fn text() -> Text {
        Text {
            content: Rope::from("a\u{E9}\u{1F980}b\nlast"),
            selected: vec![(9, 11), (7, 3)],
            has_lines: true,
            ..Text::default()
        }
    }

    #[test]
    fn every_place_is_counted_in_units_and_back() {
        let own = text();
        let content = own.content.to_string();
        let mut before = 0;
        for (byte, character) in content.char_indices() {
            assert_eq!(Units::of(&own, Span::at(byte)), Units::at(before));
            assert_eq!(Units::at(before).span(&own), Span::at(byte));
            before += character.len_utf16();
        }
        let whole = Span {
            start: 0,
            end: content.len(),
        };
        assert_eq!(Units::of(&own, whole), units(0, before));
        // Somebody can ask for more than there is, and for half a picture.
        assert_eq!(units(2, usize::MAX).span(&own), Span { start: 3, end: 13 });
        assert_eq!(units(99, 1).span(&own), Span::at(13));
        assert_eq!(Units::at(3).span(&own), Span::at(3));
    }

    #[test]
    fn the_selection_is_told_forwards_and_in_the_order_of_the_text() {
        let own = text();
        assert_eq!(Units::selected(&own), units(2, 2));
        assert_eq!(Units::all_selected(&own), [units(2, 2), units(6, 2)]);
        assert_eq!(Units::selected(&Text::default()), Units::default());
    }

    #[test]
    fn lines_are_counted_from_zero_and_have_their_ending() {
        let own = text();
        assert_eq!(Units::line(&own, 0), Some(units(0, 6)));
        assert_eq!(Units::line(&own, 1), Some(units(6, 4)));
        assert_eq!(Units::line(&own, 2), None);
        let lines = [0, 5, 6, 10, 99].map(|at| Units::line_at(&own, at));
        assert_eq!(lines, [0, 0, 1, 1, 1]);
        assert_eq!(Units::around(&own, 3, Unit::Character), units(2, 2));
        assert_eq!(Units::around(&own, 7, Unit::Word), units(6, 4));
    }

    #[test]
    fn what_shows_goes_from_the_first_row_to_the_last_one() {
        let mut own = text();
        assert_eq!(Units::shown(&own), Units::default());
        let row = |bytes: std::ops::Range<usize>, end: usize| Row {
            bytes,
            end,
            ..Row::default()
        };
        own.rows = vec![row(1..8, 9), row(9..11, 13)];
        assert_eq!(Units::shown(&own), units(1, 9));
    }
}
