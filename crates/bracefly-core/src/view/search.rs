//! The view's part of the search in the file: the marks of the matches in
//! IntelliJ's colour, the box in the colour of the cursor around the current
//! match, the scope of In Selection, and the selection of a match with the
//! window scrolled to it. The search bar itself and the finding are the
//! workspace's.

use std::ops::Range;

use super::changes::Role;
use super::grid::Grid;
use super::{Spot, TextView};
use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::frame::{Color, Layer, Quad, Rect, Viewport};
use crate::history::State;
use crate::indentation::Indentation;
use crate::lang::Language;

/// What of a text the windows that show it have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    /// The version of the text.
    version: u64,
    language: Language,
    /// Whether long lines are wrapped.
    is_wrapped: bool,
    /// How the text is indented, which is also how wide its tabs show.
    indentation: Indentation,
    /// How the status bar says that new lines end and the file is encoded.
    file: (LineEnding, Encoding),
}

/// What the search marks in the text.
#[derive(Clone, Debug, Default)]
pub(crate) struct Marks<'a> {
    /// The matches, in the order of the text and without overlaps.
    pub(crate) matches: &'a [Range<usize>],
    /// The matches that Replace All leaves out, in the same order; they are
    /// struck through instead of marked.
    pub(crate) excluded: Vec<Range<usize>>,
    /// The current match, which gets a box around it.
    pub(crate) current: Option<Range<usize>>,
    /// The scope of the option In Selection.
    pub(crate) scope: Option<Range<usize>>,
}

impl TextView {
    /// The number of changes the text had, which tells its versions apart;
    /// unlike the state of the history it never comes back after an undo.
    pub(crate) const fn text_version(&self) -> u64 {
        self.changes.count()
    }

    /// The state that Undo and Redo can bring back, with the number of the text: that of
    /// a file which was read anew, because it was no text or was not there, is another one,
    /// though its states count from the same number.
    pub(crate) fn state_of_text(&self) -> (u64, State) {
        (self.changes.text(), self.history_state())
    }

    /// How the text looks now, to every window that shows it.
    pub(crate) fn look(&self) -> Look {
        Look {
            version: self.text_version(),
            language: self.language(),
            is_wrapped: self.wraps(),
            indentation: self.indentation(),
            file: (self.line_ending, self.encoding),
        }
    }

    /// Where `position`, a byte of the text at version `since`, lies now;
    /// `None` when the record of changes does not reach back so far.
    pub(crate) fn position_since(&self, position: usize, since: u64) -> Option<usize> {
        self.changes.map(position, since, Role::Cursor)
    }

    /// Where `range`, a piece of the text at version `since`, lies now: text
    /// typed right before or after it does not become part of it, and one
    /// whose text is gone is empty. `None` as for [`Self::position_since`].
    pub(crate) fn range_since(&self, range: &Range<usize>, since: u64) -> Option<Range<usize>> {
        let end = self.changes.map(range.end, since, Role::End)?;
        if range.is_empty() {
            return Some(end..end);
        }
        let start = self.changes.map(range.start, since, Role::Start)?;
        Some(start.min(end)..end)
    }

    /// `range` widened so that no end lies inside a CRLF.
    pub(crate) fn settled(&self, range: Range<usize>) -> Range<usize> {
        let start = if self.text.is_inside_crlf(range.start) {
            range.start - 1
        } else {
            range.start
        };
        let end = if self.text.is_inside_crlf(range.end) {
            range.end + 1
        } else {
            range.end
        };
        start..end.max(start)
    }

    /// Selects `range`, a match of the search, as the only cursor with the
    /// cursor at its end, and scrolls the window so that it shows: to the
    /// middle when it lay out of sight.
    pub(crate) fn show_match(&mut self, range: Range<usize>, viewport: &Viewport) {
        let range = self.settled(range);
        self.stand_at(range.end, Some(range.start));
        self.center_on(&range, viewport);
    }

    /// Puts the only cursor at `at`, without a selection, and scrolls the
    /// window to it when it lay out of sight.
    pub(crate) fn place_cursor(&mut self, at: usize, viewport: &Viewport) {
        let at = self.settled(at..at).start;
        self.stand_at(at, None);
        self.center_on(&(at..at), viewport);
    }

    /// Goes to `spot`, a place that followed the text up to now, with its
    /// selection, scrolled to as [`Self::place_cursor`] does.
    pub(crate) fn go_to_spot(&mut self, spot: &Spot, viewport: &Viewport) {
        self.stand_at(spot.cursor, spot.anchor);
        self.center_on(&(spot.cursor..spot.cursor), viewport);
    }

    /// Leaves one cursor, at `cursor`, with the selection from `anchor`
    /// unless that is the cursor itself.
    fn stand_at(&mut self, cursor: usize, anchor: Option<usize>) {
        self.history.seal();
        self.auto_closers.clear();
        self.single_cursor();
        self.anchor = anchor.filter(|anchor| *anchor != cursor);
        self.cursor = cursor;
        self.goal_column = None;
    }

    /// The rectangles that mark `range` on the rows of `grid`, one for its
    /// part on each; a line ending in the range shows as one more cell, the
    /// break of a wrapped line as nothing.
    /// Parts that are empty or out of sight have none.
    pub(super) fn range_rects(
        &self,
        range: &Range<usize>,
        grid: &Grid,
        viewport: &Viewport,
    ) -> Vec<Rect> {
        if range.is_empty() {
            return Vec::new();
        }
        grid.rows_with(range)
            .filter_map(|shown| {
                let bytes = shown.bytes();
                if range.end <= bytes.start || range.start >= bytes.end {
                    return None;
                }
                let ([start, end], past_end) = shown.row.part_of(range);
                let cells = self.columns_in(&shown.piece, &[start, end]);
                let after = cells[1] + usize::from(past_end);
                Some(cells_rect(grid, shown.top, cells[0]..after, viewport))
            })
            .collect()
    }

    /// Adds the quads of the scope of In Selection and of the matches on the
    /// rows of `grid`, behind the selections. The matches of a row are laid out
    /// in one pass over it.
    pub(super) fn push_marks(
        &self,
        layer: &mut Layer,
        marks: &Marks<'_>,
        grid: &Grid,
        viewport: &Viewport,
    ) {
        let palette = viewport.palette();
        if let Some(scope) = &marks.scope {
            for rect in self.range_rects(scope, grid, viewport) {
                layer.quads.push(Quad {
                    rect,
                    color: palette.bracket_match,
                    ..Quad::default()
                });
            }
        }
        let matches = marks.matches;
        let mut offsets = Vec::new();
        let mut ends = Vec::new();
        for shown in &grid.rows {
            let bytes = shown.bytes();
            offsets.clear();
            ends.clear();
            let first = matches.partition_point(|found| found.end <= bytes.start);
            for found in matches[first..]
                .iter()
                .take_while(|found| found.start < bytes.end)
            {
                let excluded = marks
                    .excluded
                    .binary_search_by_key(&(found.start, found.end), |range| {
                        (range.start, range.end)
                    })
                    .is_ok();
                if !found.is_empty() && !excluded {
                    let (part, past_end) = shown.row.part_of(found);
                    offsets.extend(part);
                    ends.push(past_end);
                }
            }
            let cells = self.columns_in(&shown.piece, &offsets);
            let (cells, _) = cells.as_chunks();
            for ([start, end], past_end) in cells.iter().zip(&ends) {
                let after = end + usize::from(*past_end);
                layer.quads.push(Quad {
                    rect: cells_rect(grid, shown.top, *start..after, viewport),
                    color: palette.search_match,
                    ..Quad::default()
                });
            }
        }
    }

    /// Adds a line through each excluded match on the rows of `grid`, over the
    /// selection.
    pub(super) fn push_strikes(
        &self,
        layer: &mut Layer,
        excluded: &[Range<usize>],
        grid: &Grid,
        viewport: &Viewport,
    ) {
        let (Some(first), Some(last)) = (grid.rows.first(), grid.rows.last()) else {
            return;
        };
        let from = excluded.partition_point(|range| range.end <= first.row.bytes.start);
        let thick = viewport.scale.round().max(1.0);
        for range in excluded[from..]
            .iter()
            .take_while(|range| range.start < last.row.end)
        {
            for rect in self.range_rects(range, grid, viewport) {
                layer.quads.push(Quad {
                    rect: Rect {
                        y: rect.y + (rect.height / 2.0).round(),
                        height: thick,
                        ..rect
                    },
                    color: viewport.palette().text,
                    ..Quad::default()
                });
            }
        }
    }

    /// Adds the box around the current match, in the colour of the cursor and
    /// one line thick, over the selection.
    pub(super) fn push_box(
        &self,
        layer: &mut Layer,
        current: &Range<usize>,
        grid: &Grid,
        viewport: &Viewport,
    ) {
        let thick = viewport.scale.round().max(1.0);
        let color: Color = viewport.palette().cursor;
        for rect in self.range_rects(current, grid, viewport) {
            let edges = rect.edges(thick).map(|rect| Quad {
                rect,
                color,
                ..Quad::default()
            });
            layer.quads.extend(edges);
        }
    }
}

/// The rectangle of `cells` in the row whose top edge is at `top`.
fn cells_rect(grid: &Grid, top: f32, cells: Range<usize>, viewport: &Viewport) -> Rect {
    let x = grid.x(cells.start).round();
    Rect {
        x,
        y: top,
        width: grid.x(cells.end).round() - x,
        height: viewport.text.line_height,
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::Marks;
    use crate::frame::Color;
    use crate::rope::Rope;
    use crate::testing::{quads_of, unwrapped, viewport};
    use crate::view::{Extras, TextView};

    const MATCH: Color = crate::theme::DARK.search_match;
    const CURSOR: Color = crate::theme::DARK.cursor;

    /// The quads in `color` of a view of `text` with `marks`.
    fn quads(text: &str, marks: &Marks<'_>, color: Color) -> Vec<(f32, f32, f32, f32)> {
        let mut view = unwrapped(text);
        let extras = Extras {
            marks: Some(marks),
            ..Extras::default()
        };
        quads_of(&view.frame_with(&viewport(160), extras, Vec::new()))
            .iter()
            .filter(|quad| quad.color == color)
            .map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width, quad.rect.height))
            .collect()
    }

    /// A list of one range, which clippy takes for a mistake when written
    /// out.
    fn only(range: Range<usize>) -> Vec<Range<usize>> {
        vec![range]
    }

    fn marks_of(text: &str, matches: &[Range<usize>]) -> Vec<(f32, f32, f32)> {
        let marks = Marks {
            matches,
            ..Marks::default()
        };
        quads(text, &marks, MATCH)
            .into_iter()
            .map(|(x, y, width, _)| (x, y, width))
            .collect()
    }

    #[test]
    fn marks_sit_in_the_cells_of_their_matches() {
        // The text starts at 40 pixels, a cell is 8 wide and a line 16 high.
        // A tab reaches its stop and a wide character takes two cells.
        assert_eq!(marks_of("\tab", &only(1..3)), [(72.0, 0.0, 16.0)]);
        assert_eq!(marks_of("\u{65E5}x", &only(3..4)), [(56.0, 0.0, 8.0)]);
        // A match over a line ending takes one more cell.
        assert_eq!(
            marks_of("ab\ncd", &only(1..4)),
            [(48.0, 0.0, 16.0), (40.0, 16.0, 8.0)]
        );
        // Empty matches have no mark.
        assert!(marks_of("ab", &only(1..1)).is_empty());
        // Many matches on a long line, each in its cell, up to the window's
        // right edge at 400 pixels.
        let line = "x ".repeat(500);
        let matches: Vec<_> = (0..500).map(|index| 2 * index..2 * index + 1).collect();
        let marks = marks_of(&line, &matches);
        assert_eq!(marks.len(), 23);
        for (index, mark) in marks.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few marks")]
            let x = 40.0 + 16.0 * index as f32;
            assert_eq!(*mark, (x, 0.0, 8.0));
        }
    }

    #[test]
    fn the_current_match_has_a_box_and_the_scope_lies_behind() {
        let matches = only(2..4);
        let marks = Marks {
            matches: &matches,
            excluded: Vec::new(),
            current: Some(2..4),
            scope: Some(0..6),
        };
        // Four lines one pixel thick around the cells of "cd".
        let mut lines = quads("abcdef", &marks, CURSOR);
        lines.retain(|line| line.2 == 1.0 || line.3 == 1.0);
        assert_eq!(
            lines,
            [
                (56.0, 0.0, 16.0, 1.0),
                (56.0, 15.0, 16.0, 1.0),
                (56.0, 0.0, 1.0, 16.0),
                (71.0, 0.0, 1.0, 16.0),
            ]
        );
        let scope = quads("abcdef", &marks, crate::theme::DARK.bracket_match);
        assert_eq!(scope, [(40.0, 0.0, 48.0, 16.0)]);
    }

    #[test]
    fn an_excluded_match_is_struck_through_and_not_marked() {
        let matches = [0..2, 3..5];
        let marks = Marks {
            matches: &matches,
            excluded: only(3..5),
            ..Marks::default()
        };
        let marked = quads("ab ab", &marks, MATCH);
        assert_eq!(marked, [(40.0, 0.0, 16.0, 16.0)]);
        // A line of one pixel through the middle of the second match.
        let lines = quads("ab ab", &marks, crate::theme::DARK.text);
        assert_eq!(lines, [(64.0, 8.0, 16.0, 1.0)]);
    }

    #[test]
    fn a_match_never_leaves_a_cursor_inside_a_crlf() {
        let view = TextView::new(Rope::from("a\r\nb"));
        assert_eq!(view.settled(1..2), 1..3);
        assert_eq!(view.settled(2..3), 1..3);
        assert_eq!(view.settled(0..1), 0..1);
        assert_eq!(view.settled(3..4), 3..4);
    }
}
