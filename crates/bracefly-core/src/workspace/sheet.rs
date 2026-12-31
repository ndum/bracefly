//! What a page shows from the top down, such as the settings: texts of several
//! sizes and the cards with their rows. The controls at the ends of the rows are
//! in [`super::controls`].
//!
//! The calls that draw a sheet also note where its parts lie. To find what is
//! under the pointer or how high it is, a page lays its sheet out once more without
//! drawing it, so that both go by the same places.

use std::borrow::Cow;

use super::controls::Control;
use super::fields::{TextPlaces, contains};
use super::label;
use super::overlay::icon_in;
use crate::access::{Part, Role};
use crate::frame::{Color, Family, Fill, FontMetrics, FontUse, Layer, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::theme::Palette;

/// The size of the letters that the measures of the pages are made for. All of
/// them, which are in pixels at 100 %, grow with the letters of the interface.
const LETTERS: f32 = 13.0;

/// The room beside the texts of a row, above and below them, and between them and
/// the controls.
const BESIDE: f32 = 16.0;
const ABOVE: f32 = 10.0;
const GAP: f32 = 24.0;
/// The least height of a row, that of one with a sentence, so that nothing moves
/// where one comes; and the least room for its texts beside the controls, which
/// stand below them otherwise.
const LEAST: f32 = 58.0;
const TEXTS: f32 = 190.0;
/// The room between two controls.
const BETWEEN: f32 = 8.0;
/// The box with the icon of a row, how round its corners are, the icon in it, and the
/// room behind it.
const MARK: f32 = 30.0;
const ROUND: f32 = 8.0;
const ICON: f32 = 17.0;
const BEHIND: f32 = 12.0;
/// The radius of the corners of a card.
const CORNER: f32 = 11.0;
/// The width of the bar beside a row that was changed.
const BAR: f32 = 3.0;
/// The most rows of a name and of a sentence.
const MOST: usize = 4;

/// How a text of a page is set: in which font and size, and how high its lines
/// are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) font: FontUse,
    pub(super) size: f32,
    pub(super) line: f32,
}

impl Style {
    pub(super) const fn of(font: FontUse, size: f32, line: f32) -> Self {
        Self { font, size, line }
    }

    /// The measures of its letters in a window with the fonts `text` and `interface`,
    /// where a pixel of the measures has `unit` physical ones.
    pub(super) fn metrics(
        self,
        text: &FontMetrics,
        interface: &FontMetrics,
        unit: f32,
    ) -> FontMetrics {
        let font = if self.font.family == Family::Interface {
            *interface
        } else {
            *text
        };
        let font = font.at(self.size * unit);
        if self.font.is_bold { font.bold() } else { font }
    }

    /// The name of a row.
    pub(super) const PLAIN: Self = Self::of(FontUse::INTERFACE, LETTERS, 20.0);
    /// The sentence below it.
    pub(super) const SMALL: Self = Self::of(FontUse::INTERFACE, 12.0, 17.0);
    /// A path, which breaks behind the name of a folder.
    pub(super) const CODE: Self = Self::of(FontUse::TEXT, 12.0, 17.0);
    /// A sign on a button.
    pub(super) const SIGN: Self = Self::of(FontUse::INTERFACE, 15.0, 28.0);
    /// The heading of a card.
    pub(super) const HEADING: Self = Self::of(FontUse::HEADING, LETTERS, 20.0);
    /// The title of a page.
    pub(super) const TITLE: Self = Self::of(FontUse::HEADING, 21.0, 28.0);
    /// The name of the program.
    pub(super) const NAME: Self = Self::of(FontUse::HEADING, 27.0, 34.0);
}

/// A row of a card.
pub(super) struct Row<'a, T> {
    /// What it is.
    pub(super) target: T,
    /// What stands before its name, if it has something there.
    pub(super) icon: Option<Icon>,
    pub(super) name: Cow<'a, str>,
    /// What it says about that; nothing for some.
    pub(super) about: Cow<'a, str>,
    /// Whether that is a path.
    pub(super) is_path: bool,
    /// Whether that tells of something wrong.
    pub(super) is_wrong: bool,
    /// Whether it has another value than at the start.
    pub(super) is_changed: bool,
    /// Whether the keys are at it.
    pub(super) is_chosen: bool,
    /// What stands at its end.
    pub(super) controls: Vec<Control<'a, T>>,
}

/// A card that is being filled.
pub(super) struct Card {
    /// Where it begins, and how wide it is.
    left: f32,
    top: f32,
    width: f32,
    /// Where its next row begins.
    end: f32,
    /// Its place among the shapes.
    ground: usize,
}

impl Card {
    /// How wide it is.
    pub(super) const fn width(&self) -> f32 {
        self.width
    }

    /// Where its next part begins, `height` pixels high, without a line above it: for
    /// something that belongs to the row above.
    pub(super) const fn next_part(&mut self, height: f32) -> Rect {
        let area = Rect {
            x: self.left,
            y: self.end,
            width: self.width,
            height,
        };
        self.end += height;
        area
    }
}

/// The sheet; `T` says what a part of it is.
pub(super) struct Sheet<'a, T> {
    pub(super) viewport: &'a Viewport,
    pub(super) palette: &'static Palette,
    /// The physical pixels of a pixel of the measures.
    unit: f32,
    /// The part of the page in which it shows.
    clip: Rect,
    /// Whether it is drawn and not only laid out.
    is_drawn: bool,
    /// What is under the pointer.
    over: Option<T>,
    /// What shows: first the shapes, the icons and the plain texts, and behind
    /// them a layer for each other font and size.
    layers: Vec<Layer>,
    /// Where its parts lie; of two at one point the later one counts.
    places: Vec<(Rect, T)>,
    /// The rows that one can choose, from the top down, with their edges.
    rows: Vec<(T, f32, f32)>,
    /// The texts of its fields.
    fields: Vec<(T, TextPlaces)>,
    /// What it shows, while somebody wants to know.
    told: Vec<Part>,
}

impl<'a, T: Copy + PartialEq> Sheet<'a, T> {
    /// Notes what `part` makes of something in `area`, as far as that shows and somebody
    /// wants to know.
    pub(super) fn tell(&mut self, area: Rect, part: impl FnOnce() -> Part) {
        if self.viewport.describes && self.shows(area.y, area.height) {
            self.told.push(part());
        }
    }

    /// Notes that `text` stands in `area`.
    pub(super) fn say(&mut self, text: &str, area: Rect) {
        self.tell(area, || Part::new(Role::Label, text, area));
    }

    /// An empty sheet that shows in the part `clip` of a page as large as
    /// `viewport`.
    pub(super) fn new(viewport: &'a Viewport, clip: Rect, is_drawn: bool, over: Option<T>) -> Self {
        let unit = viewport.interface.size / LETTERS;
        Self::with_unit(viewport, clip, is_drawn, over, unit)
    }

    /// The same with `unit` physical pixels for a pixel of the measures.
    pub(super) fn with_unit(
        viewport: &'a Viewport,
        clip: Rect,
        is_drawn: bool,
        over: Option<T>,
        unit: f32,
    ) -> Self {
        Self {
            viewport,
            palette: viewport.palette(),
            unit,
            clip,
            is_drawn,
            over,
            layers: vec![Layer {
                clip: Some(clip),
                ..Layer::default()
            }],
            places: Vec::new(),
            rows: Vec::new(),
            fields: Vec::new(),
            told: Vec::new(),
        }
    }

    /// `pixels` of the measures in whole physical ones.
    pub(super) fn px(&self, pixels: f32) -> f32 {
        (pixels * self.unit).round()
    }

    /// How thick a thin line is.
    pub(super) const fn thin(&self) -> f32 {
        self.viewport.scale.round().max(1.0)
    }

    /// Whether something of what is `height` pixels high from `top` on is drawn.
    pub(super) fn shows(&self, top: f32, height: f32) -> bool {
        self.is_drawn && top < self.clip.y + self.clip.height && top + height > self.clip.y
    }

    /// Whether `target` is under the pointer.
    pub(super) fn is_over(&self, target: T) -> bool {
        self.over == Some(target)
    }

    /// The measures of the letters of `style`.
    pub(super) fn font(&self, style: Style) -> FontMetrics {
        style.metrics(&self.viewport.text, &self.viewport.interface, self.unit)
    }

    /// Their size, unless it is that of the interface.
    fn size(&self, style: Style) -> Option<f32> {
        let size = style.size * self.unit;
        let is_interface = style.font.family == Family::Interface;
        let is_usual = is_interface && (size - self.viewport.interface.size).abs() < 0.01;
        (!is_usual).then_some(size)
    }

    /// The layer with the shapes and the plain texts.
    pub(super) fn ground(&mut self) -> &mut Layer {
        &mut self.layers[0]
    }

    /// The layer for texts of `style`.
    fn layer(&mut self, style: Style) -> &mut Layer {
        let (font, size) = (style.font, self.size(style));
        let is_it = |layer: &Layer| layer.font == font && layer.size == size;
        let index = self.layers.iter().position(is_it).unwrap_or_else(|| {
            self.layers.push(Layer {
                font,
                size,
                clip: Some(self.clip),
                ..Layer::default()
            });
            self.layers.len() - 1
        });
        &mut self.layers[index]
    }

    /// How wide `text` is, in physical pixels.
    pub(super) fn width(&self, text: &str, style: Style) -> f32 {
        let font = self.font(style);
        label::width(&font, text) * font.cell_width
    }

    /// Writes `text` from `x` on in the middle of `area`, with an ellipsis where
    /// it would pass its right edge; returns where it ends.
    pub(super) fn write(
        &mut self,
        text: &str,
        style: Style,
        x: f32,
        area: Rect,
        color: Color,
    ) -> f32 {
        let font = self.font(style);
        let room = (area.x + area.width - x) / font.cell_width;
        let text = label::fitted(&font, text, room.max(0.0));
        if !self.shows(area.y, area.height) {
            return x + label::width(&font, &text) * font.cell_width;
        }
        let baseline = label::baseline_in(&font, area.y, area.height);
        let glyphs = &mut self.layer(style).glyphs;
        label::put(glyphs, &font, &text, x, baseline, color, f32::MAX)
    }

    /// Puts `text`, whose place is known, from `x` on `baseline`.
    pub(super) fn put(&mut self, text: &str, style: Style, x: f32, baseline: f32, color: Color) {
        let font = self.font(style);
        let glyphs = &mut self.layer(style).glyphs;
        label::put(glyphs, &font, text, x, baseline, color, f32::MAX);
    }

    /// Writes `text` into the middle of `area`.
    pub(super) fn write_middle(&mut self, text: &str, style: Style, area: Rect, color: Color) {
        let width = self.width(text, style);
        let x = (area.x + (area.width - width) / 2.0).round().max(area.x);
        self.write(text, style, x, area, color);
    }

    /// `text` in rows that are at most `width` pixels wide.
    pub(super) fn rows_of<'t>(&self, text: &'t str, style: Style, width: f32) -> Vec<Cow<'t, str>> {
        if text.is_empty() {
            return Vec::new();
        }
        let font = self.font(style);
        let room = (width / font.cell_width).max(1.0);
        if style == Style::CODE {
            label::path_in_rows(&font, text, room, MOST)
        } else {
            label::in_rows(&font, text, room, MOST)
        }
    }

    /// Writes `text` from `(x, top)` on in rows that are at most `width` pixels wide;
    /// returns where they end.
    pub(super) fn write_rows(
        &mut self,
        text: &str,
        style: Style,
        (x, top): (f32, f32),
        width: f32,
        color: Color,
    ) -> f32 {
        let mut top = top;
        for row in self.rows_of(text, style, width) {
            let area = Rect {
                x,
                y: top,
                width,
                height: self.px(style.line),
            };
            // The rows have the room already, and rounding is to cut none of them.
            let area = Rect {
                width: width + self.px(2.0),
                ..area
            };
            self.write(&row, style, x, area, color);
            top += area.height;
        }
        top
    }

    /// Fills `area`, whose corners have the radius `radius` of the measures.
    pub(super) fn fill(&mut self, area: Rect, color: Color, radius: f32) {
        if self.shows(area.y, area.height) {
            let radius = self.px(radius);
            self.ground().quads.push(Quad::round(area, color, radius));
        }
    }

    /// Draws a line `thick` pixels thick along the inside of its edge.
    pub(super) fn edge(&mut self, area: Rect, color: Color, radius: f32, thick: f32) {
        if self.shows(area.y, area.height) {
            let line = Quad::round(area, color, self.px(radius)).filled(Fill::Edge(thick));
            self.ground().quads.push(line);
        }
    }

    /// Draws `icon` with the side `side` of the measures into the middle of `area`.
    pub(super) fn icon(&mut self, area: Rect, icon: Icon, side: f32, color: Color) {
        if self.shows(area.y, area.height) {
            let mark = icon_in(&area, icon, self.px(side), color);
            self.ground().icons.push(mark);
        }
    }

    /// Notes that `target` lies in `area`.
    pub(super) fn place(&mut self, area: Rect, target: T) {
        self.places.push((area, target));
    }

    /// Notes that the text of the field `target` lies in `places`.
    pub(super) fn place_field(&mut self, target: T, places: TextPlaces) {
        self.fields.push((target, places));
    }

    /// The ring around what the keys are at, which lies in `area`.
    pub(super) fn ring(&mut self, area: Rect, radius: f32) {
        let (out, thick) = (self.px(3.0), self.px(2.0).max(1.0));
        let around = Rect {
            x: area.x - out,
            y: area.y - out,
            width: 2.0f32.mul_add(out, area.width),
            height: 2.0f32.mul_add(out, area.height),
        };
        let color = self.palette.rail_mark;
        self.edge(around, color, radius + 3.0, thick);
    }

    /// Writes the heading `text` of a card below `top`; returns where the card
    /// begins.
    pub(super) fn heading(&mut self, text: &str, (left, top): (f32, f32), width: f32) -> f32 {
        let area = Rect {
            x: left + self.px(2.0),
            y: top + self.px(20.0),
            width,
            height: self.px(Style::HEADING.line),
        };
        self.write(text, Style::HEADING, area.x, area, self.palette.name);
        self.tell(area, || Part::new(Role::Heading, text, area).deep(1));
        area.y + area.height + self.px(8.0)
    }

    /// Begins a card.
    pub(super) fn card(&mut self, (left, top): (f32, f32), width: f32) -> Card {
        Card {
            left,
            top,
            width,
            end: top,
            ground: self.ground().quads.len(),
        }
    }

    /// Where the next row of `card` begins, `height` pixels high, below a line where
    /// it is not the first one.
    pub(super) fn next_row(&mut self, card: &mut Card, height: f32) -> Rect {
        let thin = self.thin();
        if card.end > card.top {
            let line = Rect {
                x: card.left + thin,
                y: card.end,
                width: 2.0f32.mul_add(-thin, card.width),
                height: thin,
            };
            self.fill(line, self.palette.card_line, 0.0);
            card.end += thin;
        } else {
            card.end += thin;
        }
        card.next_part(height)
    }

    /// Notes that the keys can go to `target`, which lies in `area`.
    pub(super) fn stop(&mut self, target: T, area: Rect) {
        self.rows.push((target, area.y, area.y + area.height));
    }

    /// Lets what the keys can go to at `target` reach down to `end`.
    pub(super) fn reach(&mut self, target: T, end: f32) {
        let own = self.rows.iter_mut().find(|(own, ..)| *own == target);
        if let Some((_, _, bottom)) = own {
            *bottom = end;
        }
    }

    /// Ends `card`, whose ground comes below its rows; returns where it ends.
    pub(super) fn end(&mut self, card: &Card) -> f32 {
        let end = card.end + self.thin();
        let area = Rect {
            x: card.left,
            y: card.top,
            width: card.width,
            height: end - card.top,
        };
        if self.shows(area.y, area.height) {
            let (thin, radius) = (self.thin(), self.px(CORNER));
            let palette = self.palette;
            let ground = [
                Quad::round(area, palette.card, radius),
                Quad::round(area, palette.card_line, radius).filled(Fill::Edge(thin)),
            ];
            self.ground().quads.splice(card.ground..card.ground, ground);
        }
        end
    }

    /// Adds `row` to `card`: its name and what it says about it at the left and
    /// its controls at the right, or below them where there is little room.
    pub(super) fn row(&mut self, card: &mut Card, row: &Row<'_, T>) {
        let (beside, above) = (self.px(BESIDE), self.px(ABOVE));
        let (side, behind) = (self.px(MARK), self.px(BEHIND));
        let mark = row.icon.map_or(0.0, |_| side + behind);
        let inner = 2.0f32.mul_add(-beside, card.width) - mark;
        let inner = inner.max(0.0);
        #[expect(clippy::cast_precision_loss, reason = "a few controls")]
        let gaps = row.controls.len().saturating_sub(1) as f32 * self.px(BETWEEN);
        let widths: f32 = row.controls.iter().map(|own| own.width(self)).sum();
        let widths = widths + gaps;
        let has_controls = !row.controls.is_empty();
        let is_beside = !has_controls || inner - widths - self.px(GAP) >= self.px(TEXTS);
        let room = if has_controls && is_beside {
            inner - widths - self.px(GAP)
        } else {
            inner
        };
        let small = if row.is_path {
            Style::CODE
        } else {
            Style::SMALL
        };
        let [names, abouts] = [(&row.name, Style::PLAIN), (&row.about, small)].map(
            |(text, style): (&Cow<'_, str>, Style)| {
                #[expect(clippy::cast_precision_loss, reason = "a few rows")]
                let rows = self.rows_of(text, style, room).len() as f32;
                rows * self.px(style.line)
            },
        );
        let texts = names + abouts + if abouts > 0.0 { self.px(1.0) } else { 0.0 };
        let controls = row.controls.iter().map(|own| own.height(self));
        let controls = controls.fold(0.0, f32::max);
        let content = if is_beside {
            texts.max(controls)
        } else {
            texts + self.px(6.0) + controls
        };
        let height = 2.0f32.mul_add(above, content).max(self.px(LEAST));
        let area = self.next_row(card, height);
        self.place(area, row.target);
        self.stop(row.target, area);
        if row.is_changed {
            let bar = Rect {
                x: area.x,
                y: area.y + above,
                width: self.px(BAR),
                height: 2.0f32.mul_add(-above, area.height),
            };
            self.fill(bar, self.palette.accent, BAR / 2.0);
        }
        let left = area.x + beside + mark;
        let top = area.y + ((height - content) / 2.0).round();
        let top = if is_beside {
            top + ((content - texts) / 2.0).round()
        } else {
            top
        };
        if let Some(icon) = row.icon {
            let own = Rect {
                x: area.x + beside,
                y: top + ((texts - side) / 2.0).round(),
                width: side,
                height: side,
            };
            let color = if row.is_wrong {
                self.palette.failed
            } else {
                self.palette.secondary
            };
            self.fill(own, self.palette.chosen_unfocused, ROUND);
            self.icon(own, icon, ICON, color);
        }
        let below = self.write_rows(
            &row.name,
            Style::PLAIN,
            (left, top),
            room,
            self.palette.name,
        );
        let color = if row.is_wrong {
            self.palette.failed
        } else {
            self.palette.dim
        };
        let below = below + self.px(1.0);
        self.write_rows(&row.about, small, (left, below), room, color);
        let (mut x, middle) = if is_beside {
            (area.x + area.width - beside - widths, area.y + height / 2.0)
        } else {
            let middle = area.y + height - above - controls / 2.0;
            (left, middle)
        };
        let last = row.controls.len().saturating_sub(1);
        let mut told = Vec::new();
        for (index, control) in row.controls.iter().enumerate() {
            let own = Rect {
                x,
                y: (middle - control.height(self) / 2.0).round(),
                width: control.width(self),
                height: control.height(self),
            };
            control.draw(self, own);
            if index == last && row.is_chosen {
                self.ring(own, control.corner());
            }
            if self.viewport.describes {
                let part = control.described(self, own, (&row.name, &row.about));
                told.push(part.focused(index == last && row.is_chosen));
            }
            x += own.width + self.px(BETWEEN);
        }
        self.tell(area, || {
            let own = Part::new(Role::Group, row.name.as_ref(), area).keyed(&row.name);
            let is_chosen = row.is_chosen && row.controls.is_empty();
            let own = own.about(row.about.as_ref()).wrong(row.is_wrong);
            own.focused(is_chosen).with(told)
        });
    }

    /// What lies at the point `(x, y)` of the page.
    pub(super) fn at(&self, x: f32, y: f32) -> Option<T> {
        if !contains(&self.clip, x, y) {
            return None;
        }
        let mut places = self.places.iter().rev();
        places
            .find(|(area, _)| contains(area, x, y))
            .map(|(_, target)| *target)
    }

    /// Where `target` lies.
    pub(super) fn area_of(&self, target: T) -> Option<Rect> {
        let mut places = self.places.iter().rev();
        places
            .find(|(_, own)| *own == target)
            .map(|(area, _)| *area)
    }

    /// The text of the field `target`.
    pub(super) fn field(&self, target: T) -> Option<&TextPlaces> {
        let mut fields = self.fields.iter();
        fields
            .find(|(own, _)| *own == target)
            .map(|(_, places)| places)
    }

    /// The rows that one can choose, from the top down, each with its upper and its
    /// lower edge.
    pub(super) fn chosen_from(&self) -> &[(T, f32, f32)] {
        &self.rows
    }

    /// Adds `layer`, of which nothing shows outside of `area`.
    pub(super) fn add(&mut self, layer: Layer, area: Rect) {
        if !self.shows(area.y, area.height) {
            return;
        }
        let clip = self.clip;
        let (left, top) = (area.x.max(clip.x), area.y.max(clip.y));
        let right = (area.x + area.width).min(clip.x + clip.width);
        let bottom = (area.y + area.height).min(clip.y + clip.height);
        let clip = Rect {
            x: left,
            y: top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        };
        self.layers.push(Layer {
            clip: Some(clip),
            ..layer
        });
    }

    /// What is drawn.
    pub(super) fn into_layers(mut self) -> Vec<Layer> {
        self.ground().parts = std::mem::take(&mut self.told);
        self.layers
    }
}
