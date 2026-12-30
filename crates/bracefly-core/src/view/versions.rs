//! The bars beside the lines that the last commit has otherwise: between the numbers
//! and the text, green beside lines that came, blue beside others, and a red mark at
//! the edge between two lines where some went.

use std::ops::Range;

use super::TextView;
use super::grid::{Grid, Shown};
use crate::diff::Apart;
use crate::frame::{Layer, Quad, Rect, Viewport};

/// How wide a bar is, also under the pointer, in pixels at 100 %.
const WIDTH: f32 = 3.0;
const WIDE: f32 = 5.0;
/// Where the middle of the bars is, in cells behind the last digit of the numbers.
const PLACE: f32 = 1.2;
/// How far the pointer can be from the middle, in cells.
const REACH: f32 = 0.75;
/// How high the mark for lines that went is, as a part of the height of a line.
const MARK: f32 = 0.45;

/// Where a text differs from the last commit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Changes<'a> {
    /// The places in their order.
    pub(crate) places: &'a [Apart],
    /// The one that the pointer is over.
    pub(crate) hovered: Option<usize>,
}

/// The place that `line` belongs to, if it has any.
pub(crate) fn place_with(places: &[Apart], line: usize) -> Option<usize> {
    let place = places.partition_point(|place| place.new.end <= line);
    let is_in = places
        .get(place)
        .is_some_and(|place| place.new.contains(&line));
    is_in.then_some(place)
}

/// The place where lines went right before `line`.
fn gone_before(places: &[Apart], line: usize) -> Option<usize> {
    let place = places.partition_point(|place| place.new.start < line);
    let is_it = places
        .get(place)
        .is_some_and(|place| place.new == (line..line));
    is_it.then_some(place)
}

impl Changes<'_> {
    /// Draws the bars beside the rows of `grid`, whose numbers end at `right`.
    pub(super) fn draw(
        &self,
        view: &TextView,
        layer: &mut Layer,
        grid: &Grid,
        right: f32,
        viewport: &Viewport,
    ) {
        let height = viewport.text.line_height;
        let palette = viewport.palette();
        let bar = |place: usize, top: f32, bottom: f32| {
            let is_wide = self.hovered == Some(place);
            let width = if is_wide { WIDE } else { WIDTH };
            let width = (width * viewport.scale).round().max(1.0);
            let middle = PLACE.mul_add(viewport.text.cell_width, right);
            Rect {
                x: (middle - width / 2.0).round(),
                y: top,
                width,
                height: bottom - top,
            }
        };
        let round = |area: Rect, color| Quad::round(area, color, (area.width / 2.0).min(3.0));
        // Rows of one place that touch have one bar.
        let mut open: Option<(usize, Range<f32>)> = None;
        let mut bars = Vec::new();
        for Shown { row, top, .. } in &grid.rows {
            let place = place_with(self.places, row.line);
            match (&mut open, place) {
                (Some((own, rows)), Some(place)) if *own == place => rows.end = top + height,
                _ => {
                    bars.extend(open.take());
                    open = place.map(|place| (place, *top..top + height));
                }
            }
        }
        bars.extend(open);
        for (place, rows) in bars {
            let is_new = self.places[place].old.is_empty();
            let color = if is_new {
                palette.added
            } else {
                palette.modified
            };
            layer
                .quads
                .push(round(bar(place, rows.start, rows.end), color));
        }
        let half = (height * MARK / 2.0).round();
        let mut mark = |place: usize, edge: f32| {
            let top = (edge - half).max(0.0);
            layer
                .quads
                .push(round(bar(place, top, edge + half), palette.failed));
        };
        for Shown { row, top, .. } in &grid.rows {
            if row.starts_line()
                && let Some(place) = gone_before(self.places, row.line)
            {
                mark(place, *top);
            }
        }
        // Lines that went from the end of the text.
        if let Some(Shown { row, top, .. }) = grid.rows.last()
            && row.ends_line
            && row.line + 1 == view.text.len_lines()
            && let Some(place) = gone_before(self.places, row.line + 1)
        {
            mark(place, top + height);
        }
    }

    /// The place whose bar is at the point `at`.
    pub(crate) fn at(
        &self,
        view: &TextView,
        (x, y): (f32, f32),
        viewport: &Viewport,
    ) -> Option<usize> {
        let (cell, height) = (viewport.text.cell_width, viewport.text.line_height);
        let middle = view.numbers_end(viewport) + PLACE * cell;
        if self.places.is_empty() || (x - middle).abs() > REACH * cell {
            return None;
        }
        let grid = view.grid(viewport);
        let shown = { grid.rows.iter() }.find(|shown| (shown.top..shown.top + height).contains(&y));
        let Shown { row, top, .. } = shown?;
        let is_upper = y - top < height * MARK / 2.0;
        let is_lower = top + height - y < height * MARK / 2.0;
        let above = (is_upper && row.starts_line()).then(|| gone_before(self.places, row.line));
        let below = (is_lower && row.ends_line).then(|| gone_before(self.places, row.line + 1));
        { above.flatten().or_else(|| below.flatten()) }
            .or_else(|| place_with(self.places, row.line))
    }
}

#[cfg(test)]
mod tests {
    use super::{Changes, gone_before, place_with};
    use crate::diff::Apart;
    use crate::frame::{Rect, Viewport};
    use crate::testing::{unwrapped, viewport};
    use crate::theme::DARK;
    use crate::view::{Extras, TextView};

    fn apart(old: std::ops::Range<usize>, new: std::ops::Range<usize>) -> Apart {
        Apart { old, new }
    }

    /// The bars with their colour, from the top down.
    fn bars(view: &mut TextView, changes: Changes<'_>, window: &Viewport) -> Vec<(char, Rect)> {
        let extras = Extras {
            changes: Some(changes),
            ..Extras::default()
        };
        let frame = view.frame_with(window, extras, Vec::new());
        let colors = [('n', DARK.added), ('m', DARK.modified), ('g', DARK.failed)];
        let quads = frame.layers[0].quads.iter();
        let bars = quads.filter_map(|quad| {
            let kind = colors.iter().find(|(_, color)| *color == quad.color)?;
            Some((kind.0, quad.rect))
        });
        bars.collect()
    }

    #[test]
    fn a_line_belongs_to_one_place() {
        let places = [apart(1..2, 1..3), apart(5..6, 6..6), apart(8..8, 8..9)];
        let found: Vec<_> = (0..10).map(|line| place_with(&places, line)).collect();
        assert_eq!(
            found,
            [
                None,
                Some(0),
                Some(0),
                None,
                None,
                None,
                None,
                None,
                Some(2),
                None
            ]
        );
        let gone: Vec<_> = (0..10).map(|line| gone_before(&places, line)).collect();
        assert_eq!(gone.iter().flatten().collect::<Vec<_>>(), [&1]);
        assert_eq!(gone[6], Some(1));
    }

    #[test]
    fn each_place_has_one_bar_between_the_numbers_and_the_text() {
        let window = viewport(160);
        let mut view = unwrapped("a\nb\nc\nd\ne\nf");
        let places = [apart(1..2, 1..3), apart(4..6, 4..4), apart(9..9, 5..6)];
        let changes = Changes {
            places: &places,
            hovered: None,
        };
        let drawn = bars(&mut view, changes, &window);
        let kinds: Vec<_> = { drawn.iter() }
            .map(|(kind, rect)| (*kind, rect.y, rect.height))
            .collect();
        // Rows of 16 pixels; the mark lies across the edge of two.
        assert_eq!(
            kinds,
            [('m', 16.0, 32.0), ('n', 80.0, 16.0), ('g', 60.0, 8.0)]
        );
        // Two digits of 8 pixels end at 24 and the text begins at 40.
        for (_, rect) in &drawn {
            assert!(rect.x > 26.0 && rect.x + rect.width < 38.0, "{rect:?}");
            assert_eq!(rect.width, 3.0);
        }
        // Under the pointer it is wider.
        let hovered = Changes {
            hovered: Some(0),
            ..changes
        };
        let drawn = bars(&mut view, hovered, &window);
        assert_eq!([drawn[0].1.width, drawn[1].1.width], [5.0, 3.0]);
    }

    #[test]
    fn lines_that_went_at_an_end_have_their_mark_inside() {
        let window = viewport(160);
        let mut view = unwrapped("a\nb");
        let places = [apart(0..1, 0..0), apart(3..4, 2..2)];
        let changes = Changes {
            places: &places,
            hovered: None,
        };
        let drawn = bars(&mut view, changes, &window);
        let kinds: Vec<_> = { drawn.iter() }
            .map(|(kind, rect)| (*kind, rect.y, rect.height))
            .collect();
        assert_eq!(kinds, [('g', 0.0, 4.0), ('g', 28.0, 8.0)]);
    }

    #[test]
    fn the_pointer_finds_the_bar_and_nothing_beside_it() {
        let window = viewport(160);
        let view = unwrapped("a\nb\nc\nd\ne\nf");
        let places = [apart(1..2, 1..3), apart(4..6, 4..4)];
        let changes = Changes {
            places: &places,
            hovered: None,
        };
        let at = |x: f32, y: f32| changes.at(&view, (x, y), &window);
        assert_eq!([at(33.0, 20.0), at(33.0, 47.0)], [Some(0), Some(0)]);
        assert_eq!([at(20.0, 20.0), at(41.0, 20.0)], [None, None]);
        assert_eq!([at(33.0, 5.0), at(33.0, 55.0)], [None, None]);
        // The mark is found on both sides of its edge.
        assert_eq!([at(33.0, 62.0), at(33.0, 66.0)], [Some(1), Some(1)]);
        assert_eq!(at(33.0, 72.0), None);
    }

    #[test]
    fn a_wrapped_line_has_its_bar_beside_all_of_its_rows() {
        let window = viewport(160);
        let mut view = TextView::new(crate::rope::Rope::from("0123456789 ".repeat(9).as_str()));
        view.set_wrapping(true);
        let places = [apart(0..1, 0..1)];
        let changes = Changes {
            places: &places,
            hovered: None,
        };
        let drawn = bars(&mut view, changes, &window);
        assert_eq!(drawn.len(), 1);
        assert!(drawn[0].1.height > 16.0);
    }
}
