//! The frame of the view: the lines of the cursors, the selections, the
//! matching brackets and the cursors as quads; the line numbers in the gutter,
//! the text and, inside the selections, their spaces and tabs as glyphs. The
//! gutter and the text are layers of their own, cut off at the edges of the
//! text area: the first and the last row may show in part, and a text scrolled
//! sideways ends at the gutter. Of a wrapped line only the first row has a
//! number.

use super::TextView;
use super::beside::Beside;
use super::cursors::Cursor;
use super::grid::{Grid, Shown};
use super::search::Marks;
use super::versions::Changes;
use crate::access::{self, Part, Role};
use crate::composition::Composition;
use crate::frame::{Color, FontUse, Frame, Glyph, Layer, Quad, Rect, Viewport};
use crate::settings::Where;
use crate::theme::{Palette, TokenKind};
use crate::unicode::is_invisible_joiner;

/// The glyphs that show a selected space and a selected tab.
const SPACE_MARK: char = '\u{B7}';
const TAB_MARK: char = '\u{2192}';

/// What shows with a text besides what it says.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Extras<'a> {
    /// The marks of the search while it runs.
    pub(crate) marks: Option<&'a Marks<'a>>,
    /// What a debugger puts beside the lines.
    pub(crate) beside: Option<&'a Beside>,
    /// Where the text differs from the last commit.
    pub(crate) changes: Option<Changes<'a>>,
    /// Whether the text lies beside the one with the keys. Its cursors do not
    /// show then, but for the numbers of their lines.
    pub(crate) is_quiet: bool,
    /// What an input method composes at its cursor.
    pub(crate) composed: Option<&'a Composition>,
}

/// The number of digits of the last line of a text with `lines` lines.
pub(crate) fn digits_of(lines: usize) -> usize {
    lines.max(1).ilog10() as usize + 1
}

impl TextView {
    /// The cells of the gutter: the digits of the last line number, at least
    /// two, and two cells of space before the text. Without numbers a cell stays
    /// for what else stands there.
    pub(super) fn gutter_cells(&self) -> usize {
        if self.is_field {
            return 0;
        }
        let digits = if self.properties.settings.numbers {
            digits_of(self.text.len_lines()).max(2)
        } else {
            1
        };
        digits + 2
    }

    /// The left edge of the text, in physical pixels: the margin and the
    /// gutter.
    pub(crate) fn text_left(&self, viewport: &Viewport) -> f32 {
        if self.is_field {
            return 0.0;
        }
        #[expect(clippy::cast_precision_loss, reason = "a few cells")]
        let gutter = self.gutter_cells() as f32;
        (Self::margin(viewport) + gutter * viewport.text.cell_width).round()
    }

    /// Where the last digit of the numbers ends, in physical pixels.
    pub(super) fn numbers_end(&self, viewport: &Viewport) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few cells")]
        let digits = self.gutter_cells().saturating_sub(2) as f32;
        Self::margin(viewport) + digits * viewport.text.cell_width
    }

    /// The frame for `viewport` with the `extras`, once the lines that show have
    /// their colours. The characters of the text go into `glyphs`, an empty list
    /// whose memory may have served before.
    pub(crate) fn frame_with(
        &mut self,
        viewport: &Viewport,
        extras: Extras<'_>,
        glyphs: Vec<Glyph>,
    ) -> Frame {
        let grid = self.grid(viewport);
        if let Some(last) = grid.rows.last() {
            self.highlight.prepare(&self.text, last.row.line);
        }
        self.draw(&grid, viewport, extras, glyphs)
    }

    fn draw(
        &self,
        grid: &Grid,
        viewport: &Viewport,
        extras: Extras<'_>,
        glyphs: Vec<Glyph>,
    ) -> Frame {
        let font = viewport.text;
        let palette = viewport.palette();
        let mut frame = Frame {
            background: palette.background,
            ..Frame::default()
        };
        if font.line_height <= 0.0 || font.cell_width <= 0.0 {
            return frame;
        }
        let (Some(first), Some(last)) = (grid.rows.first(), grid.rows.last()) else {
            return frame;
        };
        let (first, last) = (&first.row, &last.row);
        // The cursors that reach into the rows that show, in the order of
        // the text, and the lines with a cursor, which can be on a row of
        // its line that does not show.
        let lines = first.line_start..=self.line_end_with_ending(last.line);
        let mut cursors = self.cursors_in(&lines);
        let mut cursor_lines: Vec<usize> = cursors
            .iter()
            .filter(|cursor| lines.contains(&cursor.cursor))
            .map(|cursor| self.text.byte_to_line(cursor.cursor))
            .collect();
        cursor_lines.dedup();
        cursors.retain(|cursor| cursor.end() >= first.bytes.start && cursor.start() <= last.end);
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: viewport.area().width,
            height: viewport.area().height,
        };
        let mut gutter = Layer {
            font: FontUse::TEXT,
            clip: Some(area),
            ..Layer::default()
        };
        self.draw_gutter(&mut gutter, grid, &cursor_lines, extras, viewport);
        // A glyph at the start of a line may reach out of its cell a little;
        // it is cut off only where a part of the line is.
        let left = if self.is_shifted() {
            self.text_left(viewport)
        } else {
            0.0
        };
        let mut text = Layer {
            font: FontUse::TEXT,
            has_ligatures: viewport.has_ligatures,
            clip: Some(Rect {
                x: left,
                width: (area.width - left).max(0.0),
                ..area
            }),
            glyphs,
            ..Layer::default()
        };
        self.draw_marks(&mut text, grid, &cursors, extras, viewport);
        let selections: Vec<_> = cursors.iter().filter_map(Cursor::selection).collect();
        self.draw_text(&mut text, grid, &selections, viewport);
        if let Some(beside) = extras.beside {
            beside.draw_values(self, &mut text, grid, area.width, viewport);
        }
        if let Some(composed) = extras.composed {
            let edges = (self.text_left(viewport), area.width);
            composed.put_into(&mut text, edges, palette.background, viewport);
        }
        frame.layers = vec![gutter, text];
        if viewport.describes {
            frame
                .parts
                .push(self.described(grid, area, font.line_height));
        }
        frame
    }

    /// The text for whoever reads it aloud, with the rows of `grid`; it has no name
    /// yet.
    fn described(&self, grid: &Grid, area: Rect, line_height: f32) -> Part {
        let rows = grid.rows.iter().map(|Shown { row, top, piece }| {
            let walk = self.walk(piece.bytes.clone(), piece.cells.start);
            let starts = walk.filter(|(.., starts)| *starts);
            let mut stops: Vec<(usize, f32)> = starts
                .map(|(index, _, cell, _)| (index, grid.x(cell)))
                .collect();
            stops.push((piece.bytes.end, grid.x(piece.cells.end)));
            access::Row {
                bytes: row.bytes.clone(),
                end: row.end,
                rect: Rect {
                    y: *top,
                    height: line_height,
                    ..area
                },
                stops,
            }
        });
        // The one that was added last comes last.
        let cursors = self.others.iter().copied().chain([self.current()]);
        let selected = cursors.map(|own| (own.anchor.unwrap_or(own.cursor), own.cursor));
        let text = access::Text {
            content: self.text.clone(),
            selected: selected.collect(),
            rows: rows.collect(),
            has_lines: true,
            ..access::Text::default()
        };
        let mut part = Part::new(Role::Field, "", area);
        part.text = Some(Box::new(text));
        part
    }

    /// Draws the ground of the lines `cursor_lines`, and the line numbers,
    /// right-aligned in the gutter, with what is beside them.
    fn draw_gutter(
        &self,
        layer: &mut Layer,
        grid: &Grid,
        cursor_lines: &[usize],
        Extras {
            beside,
            changes,
            is_quiet,
            ..
        }: Extras<'_>,
        viewport: &Viewport,
    ) {
        let font = viewport.text;
        let palette = viewport.palette();
        let settings = &self.properties.settings;
        let digits = self.gutter_cells().saturating_sub(2);
        let margin = Self::margin(viewport);
        let right = self.numbers_end(viewport);
        for Shown { row, top, .. } in &grid.rows {
            let has_cursor = cursor_lines.binary_search(&row.line).is_ok();
            let is_here = beside.is_some_and(|beside| beside.here == Some(row.line));
            if has_cursor && !is_quiet && settings.current_line || is_here {
                let ground = Rect {
                    x: 0.0,
                    y: *top,
                    width: viewport.area().width,
                    height: font.line_height,
                };
                let color = if is_here {
                    palette.chosen
                } else {
                    palette.current_line
                };
                layer.quads.push(Quad::new(ground, color));
            }
            if !row.starts_line() {
                continue;
            }
            let is_shown =
                beside.is_none_or(|beside| beside.draw(row.line, (*top, right), layer, viewport));
            if !is_shown || !settings.numbers {
                continue;
            }
            let color = if has_cursor || is_here {
                palette.current_line_number
            } else {
                palette.line_number
            };
            let number = (row.line + 1).to_string();
            for (offset, character) in number.chars().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a few cells")]
                let cell = (digits - number.len() + offset) as f32;
                layer.glyphs.push(Glyph {
                    character,
                    x: margin + cell * font.cell_width,
                    baseline: top + font.ascent,
                    color,
                });
            }
        }
        if let Some(changes) = changes {
            changes.draw(self, layer, grid, right, viewport);
        }
    }

    /// Draws what lies behind the text and the cursors: the marks of the
    /// search, the selections and the brackets.
    fn draw_marks(
        &self,
        layer: &mut Layer,
        grid: &Grid,
        cursors: &[Cursor],
        Extras {
            marks, is_quiet, ..
        }: Extras<'_>,
        viewport: &Viewport,
    ) {
        let line_height = viewport.text.line_height;
        let palette = viewport.palette();
        self.draw_ruler(layer, grid, viewport);
        // The search's scope and matches lie behind the selections, so that the
        // current match shows as selected.
        if let Some(marks) = marks {
            self.push_marks(layer, marks, grid, viewport);
        }
        for selection in cursors.iter().filter_map(Cursor::selection) {
            for rect in self.range_rects(&selection, grid, viewport) {
                layer.quads.push(Quad {
                    rect,
                    color: palette.selection,
                    ..Quad::default()
                });
            }
        }
        // The bracket next to the primary cursor and its match.
        let pair = self.matching_brackets().filter(|_| !is_quiet);
        if let Some(pair) = pair {
            for at in [pair.0, pair.1] {
                if let Some((top, cell)) = self.place_in(grid, at) {
                    let x = grid.x(cell).round();
                    layer.quads.push(Quad {
                        rect: Rect {
                            x,
                            y: top,
                            width: grid.x(cell + 1).round() - x,
                            height: line_height,
                        },
                        color: palette.bracket_match,
                        ..Quad::default()
                    });
                }
            }
        }
        if let Some(marks) = marks {
            self.push_strikes(layer, &marks.excluded, grid, viewport);
        }
        if let Some(current) = marks.and_then(|marks| marks.current.as_ref()) {
            self.push_box(layer, current, grid, viewport);
        }
        let bar = (2.0 * viewport.scale).round().max(1.0);
        // Behind the blank that ends a wrapped line there may be no room for
        // the cursor; it stands at the edge then.
        let edge = if self.wraps() {
            let width = viewport.area().width;
            width - bar
        } else {
            f32::INFINITY
        };
        for cursor in cursors.iter().filter(|_| !is_quiet) {
            if let Some((top, cell)) = self.place_in(grid, cursor.cursor) {
                let rect = Rect {
                    x: grid.x(cell).round().min(edge),
                    y: top,
                    width: bar,
                    height: line_height,
                };
                layer.quads.push(Quad {
                    rect,
                    color: palette.cursor,
                    ..Quad::default()
                });
                if cursor.cursor == self.cursor {
                    layer.caret = Some(rect.into());
                }
            }
        }
    }

    /// Draws the thin line after the column that the settings name, from the first
    /// to the last row.
    fn draw_ruler(&self, layer: &mut Layer, grid: &Grid, viewport: &Viewport) {
        let column = self.properties.settings.ruler;
        if column == 0 {
            return;
        }
        let area = viewport.area();
        let line = Rect {
            x: grid.x(column).round(),
            width: viewport.scale.round().max(1.0),
            ..area
        };
        layer.quads.push(Quad::new(line, viewport.palette().border));
    }

    /// The top edge of the row with byte `at` and the cell there; `None` when
    /// it is out of sight.
    pub(super) fn place_in(&self, grid: &Grid, at: usize) -> Option<(f32, usize)> {
        let after = grid
            .rows
            .partition_point(|shown| shown.row.bytes.start <= at);
        let shown = grid.rows.get(after.checked_sub(1)?)?;
        let piece = &shown.piece.bytes;
        (shown.row.holds(at) && (piece.start..=piece.end).contains(&at))
            .then(|| (shown.top, self.columns_in(&shown.piece, &[at])[0]))
    }

    /// Draws the text of the rows, each character in its cell, with the spaces
    /// and tabs inside the `selections` shown, or all or none of them.
    pub(super) fn draw_text(
        &self,
        layer: &mut Layer,
        grid: &Grid,
        selections: &[std::ops::Range<usize>],
        viewport: &Viewport,
    ) {
        let palette = viewport.palette();
        let blanks = self.properties.settings.blanks;
        layer
            .glyphs
            .reserve(grid.rows.iter().map(|row| row.piece.bytes.len()).sum());
        // The first selection that does not end before the character.
        let mut next_selection = 0;
        // The colours of code: the kind of the token that the character lies
        // in, one of its line, which can have several rows.
        let (mut tokens, mut line) = (Vec::new(), None);
        for Shown { row, top, piece } in &grid.rows {
            if line != Some(row.line) {
                line = Some(row.line);
                tokens.clear();
                self.highlight.tokens(&self.text, row.line, &mut tokens);
            }
            let start = piece.bytes.start - row.line_start;
            let mut next_token = tokens.partition_point(|token| token.start <= start);
            let mut kind = match next_token {
                0 => TokenKind::Text,
                next => tokens[next - 1].kind,
            };
            let walk = self.walk(piece.bytes.clone(), piece.cells.start);
            for (index, character, cell, starts) in walk {
                while tokens
                    .get(next_token)
                    .is_some_and(|token| token.start <= index - row.line_start)
                {
                    kind = tokens[next_token].kind;
                    next_token += 1;
                }
                while selections
                    .get(next_selection)
                    .is_some_and(|range| range.end <= index)
                {
                    next_selection += 1;
                }
                let is_selected = selections
                    .get(next_selection)
                    .is_some_and(|range| range.contains(&index));
                let blank = match blanks {
                    Where::Never => None,
                    _ if is_selected => Some(palette.whitespace),
                    Where::Usual => None,
                    Where::Always => Some(palette.blank),
                };
                if let Some((character, color)) = glyph_of(character, starts, blank, kind, palette)
                {
                    let glyph = Glyph {
                        character,
                        x: grid.x(cell),
                        baseline: top + viewport.text.ascent,
                        color,
                    };
                    glyph.add_to(&mut layer.glyphs, starts);
                }
            }
        }
    }
}

/// What shows for `character` in the text and its colour, if anything does.
/// `starts` says whether it starts a cluster: one that only joins others has
/// something to do in a cluster that another one started. A space and a tab show in
/// the colour `blank`, if there is one.
const fn glyph_of(
    character: char,
    starts: bool,
    blank: Option<Color>,
    kind: TokenKind,
    palette: &Palette,
) -> Option<(char, Color)> {
    match (character, blank) {
        (' ', Some(color)) => return Some((SPACE_MARK, color)),
        ('\t', Some(color)) => return Some((TAB_MARK, color)),
        _ => {}
    }
    match character {
        ' ' => None,
        _ if character.is_control() || (starts && is_invisible_joiner(character)) => None,
        _ => Some((character, palette.token(kind))),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::search::Marks;
    use super::super::tests::{TestPlatform, press_with, viewport};
    use super::{Extras, TextView};
    use crate::editorconfig::Properties;
    use crate::frame::{Color, Rect, Viewport};
    use crate::rope::Rope;
    use crate::testing::{glyphs_of, quads_of, unwrapped};
    use crate::theme::DARK;
    use crate::ui::{App, Event, Key, Wheel, WheelUnit};

    /// Scrolls `down` and `right` by lines, of which one is as high as two
    /// cells are wide, in the window `viewport`.
    fn scroll(view: &mut TextView, down: f32, right: f32, viewport: &Viewport) {
        for (down, right) in [(down, 0.0), (0.0, right)] {
            let wheel = Wheel {
                down,
                right,
                unit: WheelUnit::Notches(1.0),
            };
            let event = Event::Scroll {
                wheel,
                x: 0.0,
                y: 0.0,
            };
            view.handle(&event, viewport, &mut TestPlatform::default());
        }
    }

    /// The places of what `view` draws in `color`, as they are cut off.
    fn rects(view: &mut TextView, color: Color, viewport: &Viewport) -> Vec<(f32, f32, f32, f32)> {
        quads_of(&view.frame(viewport))
            .iter()
            .filter(|quad| quad.color == color)
            .map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width, quad.rect.height))
            .collect()
    }

    #[test]
    fn a_number_has_as_many_digits_as_it_shows() {
        for lines in [1, 9, 10, 99, 100, 101, 999, 1_000, 123_456] {
            assert_eq!(super::digits_of(lines), lines.to_string().len(), "{lines}");
        }
        assert_eq!(super::digits_of(0), 1);
        // The numbers have two at the least, and two cells of space behind them.
        let cells = |lines: usize| {
            TextView::new(crate::rope::Rope::from("\n".repeat(lines - 1).as_str())).gutter_cells()
        };
        assert_eq!([1, 99, 100, 1_000].map(cells), [4, 4, 5, 6]);
    }

    /// Any number of characters can join the one before them, and some show nothing. Whatever
    /// a line has, only so much of it is drawn as there are cells in the window.
    #[test]
    fn a_line_of_anything_has_no_more_glyphs_than_fit() {
        let window = viewport(48);
        for unit in [
            "a",
            "\u{301}",
            "\u{200D}",
            "\u{600}",
            "\r",
            "\u{0}",
            "\u{1F469}\u{200D}",
            "\u{1100}",
        ] {
            let mut view = unwrapped(&format!("a{}", unit.repeat(50_000)));
            for right in [0.0, 1_000_000.0] {
                scroll(&mut view, 0.0, right, &window);
                let frame = view.frame(&window);
                let glyphs = frame.layers.iter().map(|layer| layer.glyphs.len());
                let glyphs = glyphs.sum::<usize>() + frame.glyphs.len();
                // Fifty cells, each with a cluster of 32 characters at the most.
                assert!(glyphs < 60 * 32, "{unit:?} {right}: {glyphs}");
                let grid = view.grid(&window);
                let shown = grid.rows.iter().map(|shown| shown.piece.bytes.len());
                assert!(shown.sum::<usize>() < 60 * 32 * 4, "{unit:?} {right}");
            }
        }
    }

    #[test]
    fn a_scrolled_text_is_drawn_from_the_part_that_shows() {
        // Three rows of 16 pixels and ten cells beside the gutter.
        let window = Viewport {
            width: 120,
            ..viewport(48)
        };
        let text = "0123456789abcdefghijklmnop\nshort\n0123456789ABCDEFGHIJKLMNOP\nx\ny";
        let mut view = unwrapped(text);
        scroll(&mut view, 0.5, 2.25, &window);
        let frame = view.frame(&window);
        // Half a row and four cells and a half are out of sight.
        let edges = |x: f32| {
            Some(Rect {
                x,
                y: 0.0,
                width: 120.0 - x,
                height: 48.0,
            })
        };
        let clips: Vec<_> = frame.layers.iter().map(|layer| layer.clip).collect();
        assert_eq!(clips, [edges(0.0), edges(40.0)]);
        let text = |baseline: f32| -> Vec<(char, f32)> {
            frame.layers[1]
                .glyphs
                .iter()
                .filter(|glyph| glyph.baseline == baseline)
                .map(|glyph| (glyph.character, glyph.x))
                .collect()
        };
        // From the character that is cut on the left to the one that is cut
        // on the right, and at most one more.
        let first = text(4.0);
        assert_eq!(first[0], ('4', 36.0));
        assert_eq!(first[10], ('e', 116.0));
        assert!(first.len() <= 12, "{first:?}");
        assert_eq!(text(20.0), [('t', 36.0)]);
        assert_eq!(text(36.0)[0], ('4', 36.0));
        assert_eq!(text(52.0), []);
        // The line numbers go up and down with the text, not sideways.
        let numbers: Vec<_> = frame.layers[0]
            .glyphs
            .iter()
            .map(|glyph| (glyph.character, glyph.x, glyph.baseline))
            .collect();
        let row = |number: char, baseline: f32| (number, 16.0, baseline);
        assert_eq!(
            numbers,
            [
                row('1', 4.0),
                row('2', 20.0),
                row('3', 36.0),
                row('4', 52.0)
            ]
        );
        // The ground of the cursor's line goes over the whole width.
        assert_eq!(
            rects(&mut view, DARK.current_line, &window),
            [(0.0, 0.0, 120.0, 8.0)]
        );
        // The cursor at the start of its line is out of sight.
        assert_eq!(rects(&mut view, DARK.cursor, &window), []);
        view.cursor = 7;
        assert_eq!(
            rects(&mut view, DARK.cursor, &window),
            [(60.0, 0.0, 2.0, 8.0)]
        );
    }

    #[test]
    fn only_the_text_has_ligatures_where_they_are_switched_on() {
        let mut view = TextView::new(Rope::from("a -> b"));
        for has_ligatures in [false, true] {
            let window = Viewport {
                has_ligatures,
                ..viewport(64)
            };
            let frame = view.frame(&window);
            let layers = frame.layers.iter().map(|layer| layer.has_ligatures);
            assert_eq!(layers.collect::<Vec<_>>(), [false, has_ligatures]);
        }
    }

    #[test]
    fn the_cursor_shows_at_both_ends_of_a_line() {
        let mut view = TextView::new(Rope::from("ab\n\ncd"));
        for (cursor, expected) in [
            (0, (40.0, 0.0)),
            (2, (56.0, 0.0)),
            (3, (40.0, 16.0)),
            (4, (40.0, 32.0)),
            (6, (56.0, 32.0)),
        ] {
            view.cursor = cursor;
            assert_eq!(
                rects(&mut view, DARK.cursor, &viewport(64)),
                [(expected.0, expected.1, 2.0, 16.0)],
                "{cursor}"
            );
        }
    }

    #[test]
    fn a_selection_shows_where_it_is_in_sight() {
        let window = viewport(64);
        let line = "0123456789".repeat(8);
        let text = format!("{line}\nshort\n\n{line}\nend");
        let mut view = unwrapped(&text);
        // From the third character of the first long line to the last but
        // two of the second one.
        view.anchor = Some(2);
        view.cursor = 81 + 6 + 1 + 78;
        // Without scrolling: over the first line to the edge of the window,
        // over the short ones with a cell for the line ending.
        assert_eq!(
            rects(&mut view, DARK.selection, &window),
            [
                (56.0, 0.0, 344.0, 16.0),
                (40.0, 16.0, 48.0, 16.0),
                (40.0, 32.0, 8.0, 16.0),
                (40.0, 48.0, 360.0, 16.0),
            ]
        );
        // Three cells to the right.
        scroll(&mut view, 0.0, 1.5, &window);
        assert_eq!(
            rects(&mut view, DARK.selection, &window),
            [
                (40.0, 0.0, 360.0, 16.0),
                (40.0, 16.0, 24.0, 16.0),
                (40.0, 48.0, 360.0, 16.0),
            ]
        );
        // At the end of the long lines: 39 cells are out of sight, and the
        // first line has its line ending in cell 80.
        scroll(&mut view, 0.0, 99.0, &window);
        assert_eq!(
            rects(&mut view, DARK.selection, &window),
            [(40.0, 0.0, 336.0, 16.0), (40.0, 48.0, 312.0, 16.0)]
        );
        // An empty line that is selected alone.
        view.anchor = Some(87);
        view.cursor = 88;
        assert_eq!(rects(&mut view, DARK.selection, &window), []);
        scroll(&mut view, 0.0, -99.0, &window);
        assert_eq!(
            rects(&mut view, DARK.selection, &window),
            [(40.0, 32.0, 8.0, 16.0)]
        );
        // Of what is out of sight, on the left or on the right, there is
        // nothing that would have to be cut off.
        scroll(&mut view, 0.0, 10.0, &window);
        for (start, end) in [(0, 20), (66, 80), (88, 108)] {
            (view.anchor, view.cursor) = (Some(start), end);
            let frame = view.frame(&window);
            let mut quads = frame.layers.iter().flat_map(|layer| &layer.quads);
            assert!(quads.all(|quad| quad.color != DARK.selection), "{start}");
        }
    }

    #[test]
    fn a_match_at_the_edge_has_no_side_there() {
        let window = viewport(16);
        let mut view = unwrapped(&"0123456789".repeat(8));
        // Of the match in the cells 3 to 7 the cells from 5 on show.
        scroll(&mut view, 0.0, 2.5, &window);
        let matches = std::slice::from_ref(&(3..8));
        let marks = Marks {
            scope: None,
            matches,
            current: Some(3..8),
            excluded: Vec::new(),
        };
        let extras = Extras {
            marks: Some(&marks),
            ..Extras::default()
        };
        let frame = view.frame_with(&window, extras, Vec::new());
        let drawn = |color: Color| -> Vec<(f32, f32, f32, f32)> {
            quads_of(&frame)
                .iter()
                .filter(|quad| quad.color == color)
                .map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width, quad.rect.height))
                .collect()
        };
        assert_eq!(drawn(DARK.search_match), [(40.0, 0.0, 24.0, 16.0)]);
        // Above, below and on the right a line; the cursor is out of sight.
        assert_eq!(
            drawn(DARK.cursor),
            [
                (40.0, 0.0, 24.0, 1.0),
                (40.0, 15.0, 24.0, 1.0),
                (63.0, 0.0, 1.0, 16.0),
            ]
        );
    }

    #[test]
    fn every_row_has_its_colours_also_the_ones_cut_off() {
        let mut view = TextView::new(Rope::from("let a;\n".repeat(40).as_str()));
        view.set_path(PathBuf::from("a.rs"), Properties::default());
        let keyword = DARK.token(crate::theme::TokenKind::Keyword);
        for rows in [4, 5, 4, 5] {
            let glyphs = glyphs_of(&view.frame(&viewport(64)));
            let colours: Vec<_> = glyphs
                .iter()
                .filter(|glyph| glyph.character == 'l')
                .map(|glyph| glyph.color)
                .collect();
            assert_eq!(colours, vec![keyword; rows]);
            scroll(&mut view, 0.5, 0.0, &viewport(64));
        }
    }

    #[test]
    fn a_scrolled_line_keeps_its_colours_and_marks() {
        let window = viewport(16);
        let line = format!("let a = (1); /* {} */ let b = 2;", "c ".repeat(40));
        let mut view = TextView::new(Rope::from(line.as_str()));
        view.set_path(PathBuf::from("a.rs"), Properties::default());
        // The brackets show only while their cells do.
        view.cursor = 8;
        assert_eq!(
            rects(&mut view, DARK.bracket_match, &window),
            [(104.0, 0.0, 8.0, 16.0), (120.0, 0.0, 8.0, 16.0)]
        );
        scroll(&mut view, 0.0, 4.75, &window);
        assert_eq!(
            rects(&mut view, DARK.bracket_match, &window),
            [(44.0, 0.0, 8.0, 16.0)]
        );
        let frame = view.frame(&window);
        let brackets = frame.layers[1]
            .quads
            .iter()
            .filter(|quad| quad.color == DARK.bracket_match);
        assert_eq!(brackets.count(), 1);
        // In the middle of the comment, which begins out of sight.
        let comment = DARK.token(crate::theme::TokenKind::Comment);
        scroll(&mut view, 0.0, 5.0, &window);
        let glyphs = glyphs_of(&view.frame(&window));
        let text: Vec<_> = glyphs.iter().filter(|glyph| glyph.x >= 40.0).collect();
        assert!(!text.is_empty() && text.iter().all(|glyph| glyph.color == comment));
        // And after it, with the spaces of a selection as dots.
        press_with(&mut view, Key::End, true);
        scroll(&mut view, 0.0, 99.0, &window);
        let glyphs = glyphs_of(&view.frame(&window));
        let of = |character: char| glyphs.iter().find(|glyph| glyph.character == character);
        assert_eq!(
            of('2').map(|glyph| glyph.color),
            Some(DARK.token(crate::theme::TokenKind::Number))
        );
        assert_eq!(of('c').map(|glyph| glyph.color), Some(comment));
        assert_eq!(
            of(super::SPACE_MARK).map(|glyph| glyph.color),
            Some(DARK.whitespace)
        );
    }
}
