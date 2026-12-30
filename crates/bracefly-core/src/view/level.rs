//! Single lines of a text at places that somebody else gives them, as the local
//! history puts the lines of two states of a file beside each other. Each has one
//! row, however long it is. They look as they do in the text: the same cells,
//! colours and ligatures, but with no cursor and no selection.

use std::ops::Range;

use super::TextView;
use super::rows::Row;
use crate::frame::{Color, FontUse, Layer, Quad, Rect, Viewport};
use crate::scroll::Offset;

/// A line and where its row begins.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlacedLine {
    /// The line, counted from zero.
    pub(crate) line: usize,
    /// The top edge of its row, in physical pixels.
    pub(crate) top: f32,
    /// What is marked in it, in bytes from its start.
    pub(crate) marks: Vec<Range<usize>>,
}

impl TextView {
    /// The text of `line` without its line ending.
    pub(crate) fn line_text(&self, line: usize) -> String {
        self.text.slice_to_string(self.content(line))
    }

    /// How many cells the longest of `lines` takes.
    pub(crate) fn longest_of(&self, lines: impl Iterator<Item = usize>) -> usize {
        let cells = lines.map(|line| self.walk(self.content(line), 0).last_cell());
        cells.max().unwrap_or(0)
    }

    /// Draws `lines` into `area`, from top to bottom and scrolled to the right by
    /// `across` cells, with the ground `mark` behind what is marked in them.
    pub(crate) fn draw_level(
        &mut self,
        lines: &[PlacedLine],
        area: Rect,
        across: Offset,
        mark: Color,
        viewport: &Viewport,
    ) -> Layer {
        if let Some(last) = lines.iter().map(|level| level.line).max() {
            self.highlight.prepare(&self.text, last);
        }
        let mut layer = Layer {
            font: FontUse::TEXT,
            has_ligatures: viewport.has_ligatures,
            clip: Some(area),
            ..Layer::default()
        };
        let font = viewport.text;
        if font.cell_width <= 0.0 || area.width <= 0.0 {
            return layer;
        }
        let shown = across.shown_in(area.width / font.cell_width);
        let rows = lines.iter().map(|level| {
            let start = self.text.line_to_byte(level.line);
            let (bytes, end) = self.line_from(level.line, start);
            let row = Row {
                line: level.line,
                line_start: start,
                bytes,
                end,
                ends_line: true,
                cell: 0,
            };
            (row, level.top)
        });
        let shift = (across.place() * f64::from(font.cell_width)).round();
        let left = f64::from(area.x) - shift;
        let grid = self.grid_of(rows, &(shown.start..shown.end + 1), left, viewport);
        for (level, shown) in lines.iter().zip(&grid.rows) {
            for part in &level.marks {
                let start = shown.row.line_start;
                let edges = [start + part.start, start + part.end];
                let cells = self.columns_in(&shown.piece, &edges);
                let (from, to) = (grid.x(cells[0]).round(), grid.x(cells[1]).round());
                let rect = Rect {
                    x: from,
                    y: level.top,
                    width: to - from,
                    height: font.line_height,
                };
                let radius = (3.0 * viewport.scale).round();
                layer.quads.push(Quad::round(rect, mark, radius));
            }
        }
        self.draw_text(&mut layer, &grid, &[], viewport);
        layer
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::PlacedLine;
    use crate::editorconfig::Properties;
    use crate::file::TextFile;
    use crate::frame::{Color, Glyph, Layer, Rect};
    use crate::rope::Rope;
    use crate::scroll::Offset;
    use crate::testing::{unwrapped, viewport};
    use crate::view::TextView;

    const MARK: Color = Color::rgb(1, 2, 3);

    fn placed(line: usize, top: f32) -> PlacedLine {
        PlacedLine {
            line,
            top,
            marks: Vec::new(),
        }
    }

    /// What `layer` shows, line by line, each with its left edge.
    fn shown(layer: &Layer) -> Vec<(f32, f32, String)> {
        let mut lines: Vec<(f32, f32, String)> = Vec::new();
        for Glyph {
            character,
            x,
            baseline,
            ..
        } in &layer.glyphs
        {
            match lines.last_mut() {
                Some((_, line, text)) if line == baseline => text.push(*character),
                _ => lines.push((*x, *baseline, character.to_string())),
            }
        }
        lines
    }

    #[test]
    fn lines_stand_where_they_are_put() {
        let mut view = unwrapped("one\r\n\ttwo\nthree\n");
        let viewport = viewport(600);
        let (cell, ascent) = (viewport.text.cell_width, viewport.text.ascent);
        let area = Rect {
            x: 100.0,
            y: 0.0,
            width: 20.0 * cell,
            height: 400.0,
        };
        let lines = [
            placed(2, 0.0),
            placed(0, 40.0),
            placed(3, 60.0),
            placed(1, 80.0),
        ];
        let layer = view.draw_level(&lines, area, Offset::default(), MARK, &viewport);
        let expected = [
            (100.0, ascent, "three".to_owned()),
            (100.0, 40.0 + ascent, "one".to_owned()),
            (4.0f32.mul_add(cell, 100.0), 80.0 + ascent, "two".to_owned()),
        ];
        assert_eq!(shown(&layer), expected);
        assert_eq!(layer.clip, Some(area));
        // Scrolled to the right, and what is out of sight is not drawn.
        let across = Offset {
            whole: 2,
            part: 0.5,
        };
        let layer = view.draw_level(&lines[..1], area, across, MARK, &viewport);
        let left = 100.0 - (0.5 * cell).round();
        assert_eq!(shown(&layer), [(left, ascent, "ree".to_owned())]);
        // Without room there is nothing.
        let none = Rect { width: 0.0, ..area };
        let layer = view.draw_level(&lines, none, Offset::default(), MARK, &viewport);
        assert!(layer.glyphs.is_empty());
    }

    /// A line has its colours at once, although nobody has looked at the ones above
    /// it.
    #[test]
    fn lines_have_the_colours_of_their_language() {
        let text = format!("/*{}*/\nlet a = 1;", "\n".repeat(400));
        let file = TextFile {
            text: Rope::from(&*text),
            ..TextFile::default()
        };
        let path = PathBuf::from("a.rs");
        let mut view = TextView::of_text(file, Some(path), Properties::default());
        let viewport = viewport(600);
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 100.0,
        };
        let lines = [placed(401, 0.0)];
        let layer = view.draw_level(&lines, area, Offset::default(), MARK, &viewport);
        let palette = viewport.palette();
        let colors = [0, 4, 8].map(|at| {
            let x = (at as f32) * viewport.text.cell_width;
            let own = layer.glyphs.iter().find(|glyph| glyph.x == x);
            own.map(|glyph| glyph.color)
        });
        let expected = [palette.keyword, palette.text, palette.number];
        assert_eq!(colors, expected.map(Some));
    }

    #[test]
    fn what_is_marked_has_a_ground() {
        let mut view = unwrapped("let \u{4F60}a = 1;");
        let viewport = viewport(600);
        let cell = viewport.text.cell_width;
        let area = Rect {
            x: 10.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        };
        let marked = PlacedLine {
            // The wide sign and the letter behind it.
            marks: vec![4..8, 11..12],
            ..placed(0, 20.0)
        };
        let layer = view.draw_level(&[marked], area, Offset::default(), MARK, &viewport);
        let grounds = layer.quads.iter().map(|quad| {
            assert_eq!(quad.color, MARK);
            (quad.rect.x, quad.rect.y, quad.rect.width)
        });
        let place = |from: f32, to: f32| {
            let (from, to) = (from.mul_add(cell, 10.0), to.mul_add(cell, 10.0));
            (from.round(), 20.0, to.round() - from.round())
        };
        assert!(grounds.eq([place(4.0, 7.0), place(10.0, 11.0)]));
    }

    #[test]
    fn the_longest_line_counts_in_cells() {
        let view = unwrapped("ab\n\tc\n\u{4F60}\u{597D}!\n");
        assert_eq!(view.longest_of(0..4), 5);
        assert_eq!(view.longest_of([0, 3].into_iter()), 2);
        assert_eq!(view.longest_of(0..0), 0);
        assert_eq!(view.line_text(1), "\tc");
    }
}
