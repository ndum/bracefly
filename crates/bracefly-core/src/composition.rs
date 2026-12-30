//! What an input method composes before it is typed, such as Japanese out of the letters
//! for its sounds. It is no part of a text yet: as long as it goes on, it stands in the
//! frame, underlined, at the cursor that typing goes to. What it comes to arrives as
//! typed text, for every cursor.

use std::ops::Range;

use crate::frame::{Caret, Color, FontMetrics, Glyph, Layer, Quad, Rect, Viewport};
use crate::unicode;

/// What is composed so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Composition {
    text: String,
    /// The part for which the user is choosing another form, in bytes; empty without one.
    chosen: Range<usize>,
    /// Where the next letter goes, in bytes.
    cursor: usize,
}

impl Composition {
    /// `text` with the part that is `chosen` and its `cursor`, both counted in units of
    /// UTF-16 as the systems do; `None` for one without a text.
    #[must_use]
    pub fn new(text: &str, chosen: Range<usize>, cursor: usize) -> Option<Self> {
        let at = |units: usize| byte_behind(text, units);
        let chosen = at(chosen.start)..at(chosen.end.max(chosen.start));
        let cursor = at(cursor);
        (!text.is_empty()).then(|| Self {
            // Nothing in it breaks the row. Every such character takes one byte.
            text: text.replace(|character: char| character.is_ascii_control(), " "),
            chosen,
            cursor,
        })
    }

    /// What it is so far.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The part of it that is chosen, or nothing at its cursor, in units of UTF-16.
    #[must_use]
    pub fn selected(&self) -> Range<usize> {
        let units = |to: usize| self.text[..to].encode_utf16().count();
        if self.chosen.is_empty() {
            let cursor = units(self.cursor);
            cursor..cursor
        } else {
            units(self.chosen.start)..units(self.chosen.end)
        }
    }

    /// Where a `part` of it, in units of UTF-16, stands within `area`, the place that a
    /// frame gave the whole. In a field, whose letters differ in width, that is near enough
    /// for a window beside it.
    #[must_use]
    pub fn place_of(&self, part: Range<usize>, area: Rect) -> Rect {
        let whole = self.cells(self.text.len());
        let at = |units| {
            let cells = self.cells(byte_behind(&self.text, units));
            area.x + area.width * cells / whole
        };
        let (from, to) = (at(part.start), at(part.end.max(part.start)));
        Rect {
            x: from,
            width: to - from,
            ..area
        }
    }

    /// The part of it that is chosen, and its cursor, both in characters.
    pub(crate) fn places(&self) -> (Range<usize>, usize) {
        let count = |to: usize| self.text[..to].chars().count();
        let chosen = count(self.chosen.start)..count(self.chosen.end);
        (chosen, count(self.cursor))
    }

    /// The cells that the first `to` bytes take in the font of the text.
    fn cells(&self, to: usize) -> f32 {
        let cells: usize = unicode::clusters(&self.text[..to])
            .map(unicode::cells)
            .sum();
        #[expect(clippy::cast_precision_loss, reason = "a few words")]
        let cells = cells as f32;
        cells
    }

    /// Puts it at the cursor of `layer`, which shows a text between the edges `left` and
    /// `right`. What stands behind the cursor in its row makes room. Where the row has none,
    /// it lies over what is there, on `ground`.
    pub(crate) fn put_into(
        &self,
        layer: &mut Layer,
        (left, right): (f32, f32),
        ground: Color,
        viewport: &Viewport,
    ) {
        let Some(Caret { rect, .. }) = layer.caret.take() else {
            return;
        };
        let font = viewport.text;
        layer.quads.retain(|quad| quad.rect != rect);
        let width = self.cells(self.text.len()) * font.cell_width;
        // The cursor stands at a whole pixel, the characters beside it may not.
        let is_behind = |x: f32, from: f32| x + 0.75 >= from;
        let baseline = rect.y + font.ascent;
        let in_row = |glyph: &Glyph| (glyph.baseline - baseline).abs() < 0.5;
        if rect.x + width <= right {
            for glyph in &mut layer.glyphs {
                if in_row(glyph) && is_behind(glyph.x, rect.x) {
                    glyph.x += width;
                }
            }
            for quad in &mut layer.quads {
                let own = &mut quad.rect;
                let is_in_row = own.y >= rect.y && own.y + own.height <= rect.y + rect.height;
                if is_in_row && is_behind(own.x, rect.x) {
                    own.x += width;
                }
            }
            self.draw(layer, (rect.x, rect.y), None, &font, viewport);
            return;
        }
        let start = self.start_within((left, right), rect.x, &font);
        layer
            .glyphs
            .retain(|glyph| !(in_row(glyph) && is_behind(glyph.x, start)));
        self.draw(layer, (start, rect.y), Some(ground), &font, viewport);
    }

    /// Lays it on `ground` over what lies below `layer`, at its cursor and within `area`,
    /// as in a terminal, whose rows are those of its program and have the measures of
    /// `font`.
    pub(crate) fn put_over(
        &self,
        layer: &mut Layer,
        area: Rect,
        ground: Color,
        font: &FontMetrics,
        viewport: &Viewport,
    ) {
        if let Some(Caret { rect, .. }) = layer.caret {
            let edges = (area.x, area.x + area.width);
            let start = self.start_within(edges, rect.x, font);
            self.draw(layer, (start, rect.y), Some(ground), font, viewport);
        }
    }

    /// Where it begins for a cursor at `at`: it ends at the right edge at the latest, or
    /// its own cursor does where there is not even room for that.
    fn start_within(&self, (left, right): (f32, f32), at: f32, font: &FontMetrics) -> f32 {
        let width = |to: usize| self.cells(to) * font.cell_width;
        let whole = width(self.text.len());
        if whole <= right - left {
            at.min(right - whole)
        } else {
            left.min(right - width(self.cursor) - font.cell_width)
        }
    }

    /// Draws it in `font` with its top left corner at `(x, y)`, on `ground` if there is
    /// one, and gives `layer` its cursor.
    fn draw(
        &self,
        layer: &mut Layer,
        (x, y): (f32, f32),
        ground: Option<Color>,
        font: &FontMetrics,
        viewport: &Viewport,
    ) {
        let palette = viewport.palette();
        let place = |to: usize| x + self.cells(to) * font.cell_width;
        let area = Rect {
            x,
            y,
            width: place(self.text.len()) - x,
            height: font.line_height,
        };
        let ground = ground.map(|color| Quad::new(area, color));
        layer.quads.extend(ground);
        let mut at = 0;
        for cluster in unicode::clusters(&self.text) {
            for (index, character) in cluster.chars().enumerate() {
                let glyph = Glyph {
                    character,
                    x: place(at),
                    baseline: y + font.ascent,
                    color: palette.name,
                };
                glyph.add_to(&mut layer.glyphs, index == 0);
            }
            at += cluster.len();
        }
        let parts = [
            0..self.chosen.start,
            self.chosen.clone(),
            self.chosen.end..self.text.len(),
        ];
        for (index, part) in parts.into_iter().enumerate() {
            let (from, to) = (place(part.start), place(part.end));
            if to > from {
                let line = Rect {
                    x: from,
                    width: to - from,
                    ..underline(font, viewport.scale, y, index == 1)
                };
                layer.quads.push(Quad::new(line, palette.name));
            }
        }
        let rect = Rect {
            x: place(self.cursor).round(),
            y,
            width: (2.0 * viewport.scale).round().max(1.0),
            height: font.line_height,
        };
        layer.quads.push(Quad::new(rect, palette.cursor));
        layer.caret = Some(Caret {
            rect,
            composed: Some(area),
        });
    }
}

/// The byte of `text` before which so many `units` of UTF-16 stand, at its end if it has
/// less.
fn byte_behind(text: &str, wanted: usize) -> usize {
    let mut units = 0;
    let place = text.char_indices().find(|(_, character)| {
        let is_there = units >= wanted;
        units += character.len_utf16();
        is_there
    });
    place.map_or(text.len(), |(at, _)| at)
}

/// The line below what is composed in a row of `font` that begins at `y`, thicker below
/// the part that `is_chosen`; it has no place and no width yet.
pub(crate) fn underline(font: &FontMetrics, scale: f32, y: f32, is_chosen: bool) -> Rect {
    let thick = scale.round().max(1.0) * if is_chosen { 2.0 } else { 1.0 };
    let below = y + font.ascent + (2.0 * scale).round();
    Rect {
        x: 0.0,
        y: below.min(y + font.line_height - thick),
        width: 0.0,
        height: thick,
    }
}

#[cfg(test)]
mod tests {
    use super::Composition;
    use crate::frame::Rect;
    use std::ops::Range;

    #[test]
    fn the_systems_count_in_units_of_utf_16() {
        let made = |text: &str, chosen, cursor| Composition::new(text, chosen, cursor);
        let own = made("a\u{1F600}\u{65E5}b", 1..4, 4).expect("a text");
        // The picture takes two units and four bytes, the sign one unit and three bytes.
        assert_eq!((own.chosen.clone(), own.cursor), (1..8, 8));
        assert_eq!(own.places(), (1..3, 3));
        let own = made("ab", 1..1, 9).expect("a text");
        assert_eq!((own.chosen.clone(), own.cursor), (1..1, 2));
        // A place within a sign is the one behind it, and an end before the start none.
        let own = made("\u{1F600}b", 1..1, 1).expect("a text");
        assert_eq!((own.chosen.clone(), own.cursor), (4..4, 4));
        let own = made("abc", Range { start: 2, end: 0 }, 0).expect("a text");
        assert_eq!(own.chosen, 2..2);
        assert_eq!(made("", 0..0, 0), None);
        // Nothing breaks the row.
        let own = made("a\r\n\tb", 0..0, 5).expect("a text");
        assert_eq!((own.text(), own.cursor), ("a   b", 5));
    }

    #[test]
    fn a_part_has_its_place_within_the_whole() {
        // One cell, then two signs of two cells each, of which the first has two units.
        let text = "a\u{1F600}\u{65E5}";
        let own = Composition::new(text, 1..3, 0).expect("a text");
        assert_eq!(own.selected(), 1..3);
        let area = Rect {
            x: 100.0,
            y: 20.0,
            width: 50.0,
            height: 18.0,
        };
        let place = |part| {
            let own = own.place_of(part, area);
            assert_eq!((own.y, own.height), (20.0, 18.0));
            (own.x, own.width)
        };
        assert_eq!(place(0..1), (100.0, 10.0));
        assert_eq!(place(1..3), (110.0, 20.0));
        assert_eq!(place(3..4), (130.0, 20.0));
        assert_eq!(place(0..4), (100.0, 50.0));
        // Behind its end, as for a cursor there, and an end before the start.
        assert_eq!(place(4..9), (150.0, 0.0));
        assert_eq!(place(Range { start: 3, end: 1 }), (130.0, 0.0));
        let own = Composition::new(text, 0..0, 3).expect("a text");
        assert_eq!(own.selected(), 3..3);
    }
}
