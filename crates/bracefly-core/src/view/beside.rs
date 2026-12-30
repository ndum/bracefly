//! What a debugger adds to a text: the breakpoints over the line numbers, the
//! line at which the program stands, and the values behind the lines that they
//! belong to.

use super::TextView;
use super::grid::{Grid, Shown};
use crate::frame::{Fill, Glyph, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::ui::{Modifiers, MouseAction};
use crate::unicode;

/// How large a breakpoint is and the arrow at the line where the program
/// stands, as parts of the height of a line.
const POINT: f32 = 0.7;
const ARROW: f32 = 0.66;
/// How much a point shows that a press would set, out of 255.
const FAINT: u8 = 0x59;
/// The cells between a line and the values behind it, and the fewest that
/// are worth showing any.
const GAP: usize = 3;
const FEWEST: usize = 4;

/// How a breakpoint stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointState {
    /// It waits, or the debugger has found its line.
    Set,
    /// The debugger that runs knows no code on its line.
    Unfound,
}

/// What shows beside and behind the lines, which count from zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Beside {
    /// The lines with a breakpoint, in their order.
    pub(crate) points: Vec<(usize, PointState)>,
    /// The line whose number the pointer is over, where a press would set one.
    pub(crate) hovered: Option<usize>,
    /// The line at which the program stands, or the call that is chosen.
    pub(crate) here: Option<usize>,
    /// What stands behind lines, in their order.
    pub(crate) values: Vec<(usize, String)>,
}

impl Beside {
    fn point(&self, line: usize) -> Option<PointState> {
        let place = self.points.binary_search_by_key(&line, |(line, _)| *line);
        Some(self.points[place.ok()?].1)
    }

    /// Draws what is over the number of `line`, whose row has its top edge at
    /// `top` and whose last digit ends at `right`; returns whether the number
    /// shows.
    pub(super) fn draw(
        &self,
        line: usize,
        (top, right): (f32, f32),
        layer: &mut Layer,
        viewport: &Viewport,
    ) -> bool {
        let palette = viewport.palette();
        let height = viewport.text.line_height;
        let size = (height * POINT).round();
        // It ends a little behind the number that it stands for.
        let over = ((size - viewport.text.cell_width) / 2.0).round();
        let rect = Rect {
            x: right - size + over,
            y: top + ((height - size) / 2.0).round(),
            width: size,
            height: size,
        };
        let point = Quad::round(rect, palette.point, size / 2.0);
        let state = self.point(line);
        match state {
            Some(PointState::Set) => layer.quads.push(point),
            Some(PointState::Unfound) => {
                let thick = (1.5 * viewport.scale).round().max(1.0);
                layer.quads.push(point.filled(Fill::Edge(thick)));
            }
            None if self.hovered == Some(line) => {
                let color = palette.point.with_alpha(FAINT);
                layer.quads.push(Quad { color, ..point });
            }
            None => {}
        }
        if self.here == Some(line) {
            let size = (height * ARROW).round();
            // The drawing leaves a fourth of its square free on both sides.
            layer.icons.push(Mark {
                icon: Icon::Here,
                x: rect.x + rect.width - (size / 8.0).round(),
                y: top + ((height - size) / 2.0).round(),
                size,
                color: palette.cursor,
            });
        }
        state.is_none()
    }

    /// Draws the values behind the rows of `grid` that end their line, as far
    /// as there is room up to `right`.
    pub(super) fn draw_values(
        &self,
        view: &TextView,
        layer: &mut Layer,
        grid: &Grid,
        right: f32,
        viewport: &Viewport,
    ) {
        let palette: &Palette = viewport.palette();
        let font = viewport.text;
        for Shown { row, top, piece } in &grid.rows {
            let place = self
                .values
                .binary_search_by_key(&row.line, |(line, _)| *line);
            let Some((_, text)) = place.ok().map(|place| &self.values[place]) else {
                continue;
            };
            // The end of the line has to show.
            if !row.ends_line || piece.bytes.end != row.bytes.end {
                continue;
            }
            let end = view.columns_in(piece, &[row.bytes.end])[0];
            let start = end + GAP;
            let room = (right - grid.x(start)) / font.cell_width;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the cells of a window, not below zero"
            )]
            let room = room.max(0.0) as usize;
            if room < FEWEST {
                continue;
            }
            let mut cell = start;
            for (cluster, cells) in fitted(text, room) {
                let mut characters = cluster.chars();
                for (index, character) in characters.by_ref().enumerate() {
                    let glyph = Glyph {
                        character,
                        x: grid.x(cell),
                        baseline: top + font.ascent,
                        color: palette.dim,
                    };
                    if character != ' ' || index > 0 {
                        glyph.add_to(&mut layer.glyphs, index == 0);
                    }
                }
                cell += cells;
            }
        }
    }
}

impl TextView {
    /// The line whose number, or the room for it beside a further row, is at
    /// the point `(x, y)`; `None` right of the numbers and below the text.
    pub(crate) fn numbered_at(&self, (x, y): (f32, f32), viewport: &Viewport) -> Option<usize> {
        if x >= self.text_left(viewport) {
            return None;
        }
        let height = viewport.text.line_height;
        let grid = self.grid(viewport);
        let mut rows = grid.rows.iter();
        let shown = rows.find(|shown| (shown.top..shown.top + height).contains(&y))?;
        Some(shown.row.line)
    }

    /// Selects from the line whose number is at the point `from` to the point `to`,
    /// as a press and a drag do without breakpoints. The drag goes on from there.
    pub(crate) fn drag_from_number(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        viewport: &Viewport,
    ) {
        let press = MouseAction::Press { clicks: 1 };
        for (action, at) in [(press, from), (MouseAction::Drag, to)] {
            self.mouse(action, at, Modifiers::default(), viewport);
        }
    }
}

/// The clusters of `text`, each with its cells, as many as fit into `room`
/// cells; what is left out is a sign of its own.
fn fitted(text: &str, room: usize) -> Vec<(&str, usize)> {
    let mut clusters = Vec::new();
    let mut taken = 0;
    for cluster in unicode::clusters(text) {
        let cells = unicode::cells(cluster);
        if taken + cells > room {
            while taken + 1 > room {
                let Some((_, cells)) = clusters.pop() else {
                    break;
                };
                taken -= cells;
            }
            clusters.push(("\u{2026}", 1));
            break;
        }
        taken += cells;
        clusters.push((cluster, cells));
    }
    clusters
}

#[cfg(test)]
mod tests {
    use super::{Beside, PointState, fitted};
    use crate::frame::{Fill, Frame, Viewport};
    use crate::icons::Icon;
    use crate::rope::Rope;
    use crate::testing::{unwrapped, viewport};
    use crate::theme::DARK;
    use crate::view::{Extras, TextView};

    fn drawn(view: &mut TextView, beside: &Beside, window: &Viewport) -> Frame {
        let extras = Extras {
            beside: Some(beside),
            ..Extras::default()
        };
        view.frame_with(window, extras, Vec::new())
    }

    /// The characters of a layer on the row with `baseline`.
    fn row(frame: &Frame, layer: usize, baseline: f32) -> String {
        let glyphs = frame.layers[layer].glyphs.iter();
        let row = glyphs.filter(|glyph| glyph.baseline == baseline);
        row.map(|glyph| glyph.character).collect()
    }

    #[test]
    fn a_breakpoint_lies_over_the_number_of_its_line() {
        let window = viewport(80);
        let mut view = unwrapped("a\nb\nc\nd\ne");
        let beside = Beside {
            points: vec![(1, PointState::Set), (3, PointState::Unfound)],
            hovered: Some(4),
            here: Some(1),
            values: Vec::new(),
        };
        let frame = drawn(&mut view, &beside, &window);
        // The numbers of the lines without one show.
        let numbers: Vec<String> = (0..5_u8)
            .map(|line| row(&frame, 0, f32::from(line) * 16.0 + 12.0))
            .collect();
        assert_eq!(numbers, ["1", "", "3", "", "5"]);
        let of = |alpha: u8| {
            let color = DARK.point.with_alpha(alpha);
            let quads = frame.layers[0].quads.iter();
            let quads = quads.filter(|quad| quad.color == color);
            quads
                .map(|quad| (quad.rect.y, quad.fill))
                .collect::<Vec<_>>()
        };
        // 11 pixels high in lines of 16.
        assert_eq!(
            of(255),
            [(16.0 + 3.0, Fill::Whole), (48.0 + 3.0, Fill::Edge(2.0))]
        );
        assert_eq!(of(super::FAINT), [(64.0 + 3.0, Fill::Whole)]);
        let points: Vec<_> = frame.layers[0]
            .quads
            .iter()
            .filter(|quad| quad.radius > 0.0)
            .collect();
        assert!(
            points
                .iter()
                .all(|quad| quad.rect.width == 11.0 && quad.radius == 5.5)
        );
        // The number ends at the third cell behind the margin, and the point a
        // little behind that; the text begins right of all of it.
        let edge = points[0].rect.x + points[0].rect.width;
        assert!((24.0..32.0).contains(&edge), "{edge}");
        let arrow = &frame.layers[0].icons;
        assert_eq!(arrow.len(), 1);
        assert_eq!((arrow[0].icon, arrow[0].color), (Icon::Here, DARK.cursor));
        assert!(arrow[0].x >= edge - 2.0 && arrow[0].x + arrow[0].size * 0.75 <= 40.0);
        // The line where the program stands has a ground over the whole width,
        // and the one of the cursor its own.
        let ground = |color| {
            let mut quads = frame.layers[0].quads.iter();
            quads
                .find(|quad| quad.color == color)
                .map(|quad| quad.rect.y)
        };
        assert_eq!(ground(DARK.chosen), Some(16.0));
        assert_eq!(ground(DARK.current_line), Some(0.0));
    }

    #[test]
    fn values_stand_behind_the_end_of_their_line() {
        let window = viewport(64);
        let mut view = unwrapped("one\ntwo words\nthree\nfour");
        let values = |all: &[(usize, &str)]| Beside {
            values: all
                .iter()
                .map(|(line, text)| (*line, (*text).to_owned()))
                .collect(),
            ..Beside::default()
        };
        let beside = values(&[(1, "x = 1  y = 'a'"), (3, "z = 2")]);
        let frame = drawn(&mut view, &beside, &window);
        assert_eq!(row(&frame, 1, 12.0), "one");
        assert_eq!(row(&frame, 1, 28.0), "twowordsx=1y='a'");
        let first = frame.layers[1]
            .glyphs
            .iter()
            .find(|glyph| glyph.character == 'x');
        let first = first.expect("a value");
        // Behind nine cells and a gap of three.
        assert_eq!((first.x, first.color), (40.0 + 12.0 * 8.0, DARK.dim));
        // One that has no room ends with a sign for that. The window has 45
        // cells for the text.
        let long = "v = ".to_owned() + &"9".repeat(80);
        let frame = drawn(&mut view, &values(&[(0, &long)]), &window);
        let shown = row(&frame, 1, 12.0);
        assert!(shown.ends_with("9\u{2026}"), "{shown}");
        let last = frame.layers[1]
            .glyphs
            .iter()
            .map(|glyph| glyph.x)
            .fold(0.0, f32::max);
        assert!(last + 8.0 <= 400.0 && last + 24.0 > 400.0, "{last}");
        // Behind a line whose end is out of sight there are none.
        let mut view = unwrapped(&"0123456789".repeat(8));
        let frame = drawn(&mut view, &values(&[(0, "x = 1")]), &window);
        assert!(!row(&frame, 1, 12.0).contains('='));
    }

    #[test]
    fn a_wrapped_line_has_its_values_behind_its_last_row() {
        let window = viewport(64);
        let mut view = TextView::new(Rope::from("0123456789 ".repeat(5).trim_end()));
        view.set_wrapping(true);
        let beside = Beside {
            points: vec![(0, PointState::Set)],
            here: Some(0),
            values: vec![(0, "x = 1".to_owned())],
            ..Beside::default()
        };
        let frame = drawn(&mut view, &beside, &window);
        assert!(!row(&frame, 1, 12.0).contains('='));
        assert!(row(&frame, 1, 28.0).ends_with("x=1"));
        // One point and one arrow, and the ground of both rows.
        let quads = &frame.layers[0].quads;
        assert_eq!(
            quads.iter().filter(|quad| quad.color == DARK.point).count(),
            1
        );
        assert_eq!(
            quads
                .iter()
                .filter(|quad| quad.color == DARK.chosen)
                .count(),
            2
        );
        assert_eq!(frame.layers[0].icons.len(), 1);
        // Also where a long word leaves room behind the first one.
        let mut view = TextView::new(Rope::from("ab ".to_owned() + &"c".repeat(44)));
        view.set_wrapping(true);
        let frame = drawn(&mut view, &beside, &window);
        assert_eq!(row(&frame, 1, 12.0), "ab");
        assert!(!row(&frame, 1, 28.0).is_empty());
    }

    #[test]
    fn a_text_ends_where_there_is_no_more_room() {
        let shown = |text: &str, room: usize| -> String {
            fitted(text, room)
                .into_iter()
                .map(|(cluster, _)| cluster)
                .collect()
        };
        assert_eq!(shown("x = 1", 5), "x = 1");
        assert_eq!(shown("x = 12", 5), "x = \u{2026}");
        // A wide character takes two cells.
        assert_eq!(
            shown("\u{6F22}\u{5B57}\u{6F22}", 5),
            "\u{6F22}\u{5B57}\u{2026}"
        );
        assert_eq!(shown("\u{6F22}\u{5B57}", 3), "\u{6F22}\u{2026}");
        assert_eq!(shown("abc", 0), "\u{2026}");
    }
}
