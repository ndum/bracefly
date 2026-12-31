//! Where everything of a preview lies on a page of some width: the blocks from the
//! top down, their letters in rows, the columns of the tables, and which line of
//! the text stands at which height, by which both scroll together.
//!
//! The measures are those of the draft for a text of 14 pixels, and all of them grow
//! with the size of the text, as in a browser. Everything is in physical pixels from
//! the top left corner of the page, whatever is scrolled.

mod news;
mod setting;

use std::collections::HashMap;
use std::ops::Range;

use crate::frame::{Family, FontMetrics, FontUse, Rect, Viewport};
use crate::icons::Icon;
use crate::lex::{self, State, Token};
use crate::markdown::{Alert, Align, Block, Item, Kind, Length, Look, Part, Picture, Row, Target};
use crate::theme::TokenKind;
use crate::ui::Language;
use crate::unicode;
use crate::workspace::label;
use crate::workspace::sheet::Style;
use setting::{Setter, Words};

/// The size of a text for which the measures are.
const USUAL: f32 = 14.0;

/// The letters of a paragraph, of code, of the name of a key, and those of the
/// headings by their levels.
const PLAIN: Style = Style::of(FontUse::INTERFACE, 14.5, 24.0);
const CODE: Style = Style::of(FontUse::TEXT, 12.5, 20.0);
const KEY: f32 = 12.5;
const HEADINGS: [Style; 6] = [
    Style::of(FontUse::HEADING, 27.0, 34.0),
    Style::of(FontUse::HEADING, 20.0, 28.0),
    Style::of(FontUse::HEADING, 16.0, 24.0),
    Style::of(FontUse::HEADING, 14.5, 24.0),
    Style::of(FontUse::HEADING, 14.5, 24.0),
    Style::of(FontUse::HEADING, 14.5, 24.0),
];

/// The most that a line of the page is wide, and the room at the sides, less where
/// the page is narrow, above and below.
const WIDEST: f32 = 720.0;
const BESIDE: f32 = 30.0;
const BESIDE_LITTLE: f32 = 16.0;
const LITTLE: f32 = 420.0;
const ABOVE: f32 = 18.0;
const BELOW: f32 = 40.0;
/// The room above and below the headings by their levels.
const AROUND_HEADINGS: [(f32, f32); 6] = [
    (28.0, 10.0),
    (24.0, 8.0),
    (18.0, 6.0),
    (14.0, 4.0),
    (14.0, 4.0),
    (14.0, 4.0),
];
/// The room below a paragraph, between the entries of a tight list, below a table or
/// code, and around a line across the page.
const PARAGRAPH: f32 = 12.0;
const ENTRY: f32 = 2.0;
const CARD: f32 = 14.0;
const RULE: f32 = 18.0;
/// How far the entries of a list are indented, and the room behind their marks.
const INDENT: f32 = 24.0;
const BEHIND_MARK: f32 = 7.0;
/// The side of the box of a task, and that of a bullet.
const TASK: f32 = 15.0;
const BULLET: f32 = 5.0;
/// The bar beside a quote with the room behind it.
const BAR: f32 = 3.0;
const BEHIND_BAR: f32 = 14.0;
/// The room in a card with code: at its sides, above and below.
const CODE_SIDE: f32 = 14.0;
const CODE_ABOVE: f32 = 11.0;
/// The room in a cell of a table.
const CELL_SIDE: f32 = 12.0;
const CELL_ABOVE: f32 = 5.0;
/// The room at the ends of code in a text and of the name of a key.
pub(super) const PAD: f32 = 5.0;
/// The room that slanted letters need before upright ones right behind them, in parts of
/// their size: they lean over a comma less than over a bracket, and tall ones more.
const LEAN: [f32; 3] = [0.04, 0.12, 0.18];
/// The cells between two stops of a tab in code.
const TAB: usize = 4;
/// What the width of a row may be passed by, in pixels: widths add up with rounding.
const TRIFLE: f32 = 0.05;
/// The most pixels at which a picture shows, which take four times as many bytes, and
/// how wide and how high one is at most: the atlas of a window has room for the width.
const MOST_PIXELS: f32 = 32_000_000.0;
const MOST_ACROSS: f32 = 4000.0;
const MOST_DOWN: f32 = 65_000.0;
/// The cells that code in a table keeps at least, where there is room.
const LEAST_CODE: f32 = 16.0;

/// The measures of the letters and of everything else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fonts {
    text: FontMetrics,
    interface: FontMetrics,
    /// The physical pixels of a pixel of the measures.
    pub(super) unit: f32,
}

impl Fonts {
    pub(super) fn of(viewport: &Viewport) -> Self {
        Self {
            text: viewport.text,
            interface: viewport.interface,
            unit: viewport.text.size / USUAL,
        }
    }

    /// `pixels` of the measures in whole physical ones.
    pub(super) fn px(&self, pixels: f32) -> f32 {
        (pixels * self.unit).round()
    }

    fn font(&self, style: Style) -> FontMetrics {
        style.metrics(&self.text, &self.interface, self.unit)
    }

    /// How wide `text` is.
    fn width(&self, text: &str, style: Style) -> f32 {
        let font = self.font(style);
        label::width(&font, text) * font.cell_width
    }
}

/// How far `text` in `style` stands behind the letters `before` that end without a
/// blank, so that slanted ones do not touch it, in parts of its size.
fn lean(before: Option<(&str, Style)>, text: &str, style: Style) -> f32 {
    let slanted = before.filter(|(_, own)| own.font.is_italic && !style.font.is_italic);
    let last = slanted.and_then(|(before, _)| before.chars().next_back());
    let (Some(last), Some(next)) = (last, text.chars().next()) else {
        return 0.0;
    };
    let place = match (last, next) {
        (_, ' ') => return 0.0,
        (_, '.' | ',' | '\u{2026}') => 0,
        _ if last.is_uppercase() || last.is_numeric() || "bdfhklt)]!?".contains(last) => 2,
        _ => 1,
    };
    LEAN[place]
}

/// `style` with `look`.
fn looking(style: Style, look: Look) -> Style {
    let mut style = style;
    style.font.is_bold |= look.has(Look::BOLD);
    style.font.is_italic = look.has(Look::ITALIC);
    if look.has(Look::CODE) {
        // In a heading it is as much smaller as in a text.
        style.size *= CODE.size / PLAIN.size;
        style.font.family = Family::Text;
    } else if look.has(Look::KEY) {
        style.size = KEY;
    }
    style
}

/// The level of the heading whose letters look like `style`, counted from zero.
pub(super) fn level_of(style: Style) -> Option<usize> {
    HEADINGS.iter().position(|own| *own == style)
}

/// What gives something its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Text,
    /// In a quote, and a heading of the lowest level.
    Quiet,
    /// What stands for something that does not show.
    Dim,
    Token(TokenKind),
    Alert(Alert),
}

/// Letters of one look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    pub(super) style: Style,
    pub(super) look: Look,
    pub(super) tone: Tone,
    /// The link that they belong to.
    pub(super) link: Option<usize>,
}

/// What of a run stands in a row.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    pub(super) run: usize,
    /// Its place among all letters.
    pub(super) text: Range<usize>,
    pub(super) x: f32,
    pub(super) width: f32,
}

/// Letters beside each other.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    pub(super) top: f32,
    pub(super) height: f32,
    pub(super) baseline: f32,
    pub(super) pieces: Vec<Piece>,
}

/// A shape on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    /// The ground of code.
    Card,
    /// That of the head of a table.
    Head,
    /// A line of a table.
    Border,
    Rule,
    /// The bar beside a quote, and beside a note in the colour of that.
    Bar(Option<Alert>),
    /// The mark of an entry, by how deep its list lies in others.
    Bullet(usize),
    /// The box of a task, and whether that is done.
    Task(bool),
    /// The room of a picture that does not show yet, or not at all.
    Gap,
    /// The icon of the editor.
    Logo,
    /// The one of a subject that is new, on a ground of its own.
    Tile(Icon),
}

/// A picture on the page.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    pub(super) source: Target,
    pub(super) area: Rect,
    pub(super) link: Option<usize>,
}

/// A card with something new: what it is about, where it lies, and which rows stand in it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub(super) name: String,
    pub(super) area: Rect,
    pub(super) lines: Range<usize>,
}

/// What is known of a picture: how large it is, in pixels, or that it does not show.
pub(super) type Sizes = HashMap<Target, Option<(u32, u32)>>;

/// Everything with its place.
#[derive(Debug, Default)]
pub(super) struct Laid {
    /// The letters of all runs, one after the other.
    pub(super) text: String,
    pub(super) runs: Vec<Run>,
    pub(super) lines: Vec<Line>,
    pub(super) shapes: Vec<(Rect, Shape)>,
    pub(super) pictures: Vec<Shown>,
    pub(super) cards: Vec<Card>,
    /// Where each link leads.
    pub(super) links: Vec<Target>,
    /// The names of the headings, as links have them, with their places.
    headings: Vec<(String, f32)>,
    /// Which line of the text stands at which height, from the top down.
    anchors: Vec<(f64, f32)>,
    pub(super) height: f32,
}

/// Where something can go.
#[derive(Clone, Copy, Debug)]
struct Place {
    left: f32,
    width: f32,
}

/// The heading `text` as a link names it.
fn named(text: &str) -> String {
    let letters = text.chars().filter_map(|own| match own {
        ' ' => Some('-'),
        '-' | '_' => Some(own),
        _ => own.is_alphanumeric().then_some(own),
    });
    letters.flat_map(char::to_lowercase).collect()
}

impl Laid {
    /// Lays `blocks` out on a page `width` pixels wide. `sizes` says what is known of
    /// the pictures, and `is_dark` which of two is to show.
    pub(super) fn of(
        blocks: &[Block],
        fonts: Fonts,
        width: f32,
        sizes: &Sizes,
        look: (Language, bool),
    ) -> Self {
        let (mut writer, place) = Writer::begin(fonts, (width, WIDEST), sizes, look);
        writer.blocks(blocks, place, false);
        writer.end()
    }

    /// Gives headings of one name different ones, as GitHub does.
    fn tell_apart(&mut self) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (name, _) in &mut self.headings {
            let count = seen.entry(name.clone()).or_insert(0);
            if *count > 0 {
                *name = format!("{name}-{count}");
            }
            *count += 1;
        }
    }

    /// The height of the heading that a link names `name`.
    pub(super) fn heading(&self, name: &str) -> Option<f32> {
        let name = name.to_lowercase();
        let found = self.headings.iter().find(|(own, _)| *own == name);
        found.map(|(_, top)| *top)
    }

    /// Notes that the line `line` of the text begins at the height `y`.
    fn anchor(&mut self, line: usize, y: f32) {
        #[expect(clippy::cast_precision_loss, reason = "lines are far below 2^52")]
        let line = line as f64;
        let goes_on = |last: &(f64, f32)| line >= last.0 && y >= last.1;
        if self.anchors.last().is_none_or(goes_on) {
            self.anchors.push((line, y));
        }
    }

    /// The height at which the place `line` of the text stands, in lines and parts of
    /// one.
    pub(super) fn height_of(&self, line: f64) -> f32 {
        let next = self.anchors.partition_point(|(own, _)| *own <= line);
        let Some((from, top)) = next.checked_sub(1).map(|last| self.anchors[last]) else {
            return 0.0;
        };
        let Some((to, bottom)) = self.anchors.get(next).copied() else {
            return top;
        };
        #[expect(clippy::cast_possible_truncation, reason = "a part of one")]
        let part = ((line - from) / (to - from)) as f32;
        (bottom - top).mul_add(part, top)
    }

    /// The place of the text that stands at the height `y`.
    pub(super) fn line_at(&self, y: f32) -> f64 {
        let next = self.anchors.partition_point(|(_, own)| *own <= y);
        let Some((from, top)) = next.checked_sub(1).map(|last| self.anchors[last]) else {
            return 0.0;
        };
        let Some((to, bottom)) = self.anchors.get(next).copied() else {
            return from;
        };
        (to - from).mul_add(f64::from((y - top) / (bottom - top)), from)
    }

    /// Where the letters of the link `link` stand, row by row, and its pictures.
    pub(super) fn areas_of(&self, link: usize) -> impl Iterator<Item = Rect> {
        let is_its = move |own: Option<usize>| own == Some(link);
        let rows = self.lines.iter().filter_map(move |line| {
            let own = { line.pieces.iter() }.filter(|piece| is_its(self.runs[piece.run].link));
            let (left, right) = own.fold((f32::MAX, f32::MIN), |(left, right), piece| {
                (left.min(piece.x), right.max(piece.x + piece.width))
            });
            (left < right).then_some(Rect {
                x: left,
                y: line.top,
                width: right - left,
                height: line.height,
            })
        });
        let pictures = self.pictures.iter().filter(move |own| is_its(own.link));
        rows.chain(pictures.map(|own| own.area))
    }

    /// The next link for the keys: the first one with something at the height `y` or
    /// below it, or the last one with something above it.
    pub(super) fn link_beside(&self, y: f32, is_below: bool) -> Option<usize> {
        let is_there = |top: f32| if is_below { top >= y } else { top < y };
        let rows = { self.lines.iter() }.filter(|line| is_there(line.top));
        let letters = rows.flat_map(|line| &line.pieces);
        let letters = letters.filter_map(|piece| self.runs[piece.run].link);
        let pictures = { self.pictures.iter() }.filter(|own| is_there(own.area.y));
        let links = letters.chain(pictures.filter_map(|own| own.link));
        if is_below { links.min() } else { links.max() }
    }

    /// The link at the point `(x, y)` of the page.
    pub(super) fn link_at(&self, (x, y): (f32, f32)) -> Option<usize> {
        let is_in = |from: f32, length: f32, at: f32| at >= from && at < from + length;
        let picture = { self.pictures.iter() }.find(|own| {
            let Rect {
                x: left,
                y: top,
                width,
                height,
            } = own.area;
            is_in(left, width, x) && is_in(top, height, y)
        });
        if let Some(link) = picture.and_then(|own| own.link) {
            return Some(link);
        }
        let rows = { self.lines.iter() }.filter(|line| is_in(line.top, line.height, y));
        let mut pieces = rows.flat_map(|line| &line.pieces);
        let piece = pieces.find(|piece| is_in(piece.x, piece.width, x))?;
        self.runs[piece.run].link
    }
}

/// What lays the blocks out.
struct Writer<'a> {
    laid: Laid,
    fonts: Fonts,
    sizes: &'a Sizes,
    language: Language,
    is_dark: bool,
    /// Where the last block ended, and the room that it wants below it.
    top: f32,
    gap: f32,
    /// Whether nothing stands above in what is around it.
    is_first: bool,
    /// How many lists lie around it.
    depth: usize,
    /// How many blocks of any kind lie around it.
    nested: usize,
    tone: Tone,
    /// The letters of running text.
    letters: Style,
}

/// The most blocks that lie in each other on a page. A text can have more, because quotes of
/// Markdown and of HTML lie in each other, and each one takes stack.
pub(super) const DEEPEST: usize = 100;

impl<'a> Writer<'a> {
    /// One for a page `width` pixels wide, of which a line takes at most `widest`, and
    /// where that has its place.
    fn begin(
        fonts: Fonts,
        (width, widest): (f32, f32),
        sizes: &'a Sizes,
        (language, is_dark): (Language, bool),
    ) -> (Self, Place) {
        let beside = if width < fonts.px(LITTLE) {
            BESIDE_LITTLE
        } else {
            BESIDE
        };
        let room = 2.0f32.mul_add(-fonts.px(beside), width).max(1.0);
        let own = room.min(fonts.px(widest));
        let place = Place {
            left: ((width - own) / 2.0).round(),
            width: own,
        };
        let writer = Self {
            laid: Laid::default(),
            fonts,
            sizes,
            language,
            is_dark,
            top: fonts.px(ABOVE),
            gap: 0.0,
            is_first: true,
            depth: 0,
            nested: 0,
            tone: Tone::Text,
            letters: PLAIN,
        };
        (writer, place)
    }

    /// The page with all that was laid out.
    fn end(self) -> Laid {
        let mut laid = self.laid;
        laid.height = self.top + self.fonts.px(BELOW);
        // At the start of the text the room above the first block shows as well.
        match laid.anchors.first_mut() {
            Some((line, top)) if *line <= 0.0 => *top = 0.0,
            _ => laid.anchors.insert(0, (0.0, 0.0)),
        }
        laid.tell_apart();
        laid
    }
}

impl Writer<'_> {
    fn px(&self, pixels: f32) -> f32 {
        self.fonts.px(pixels)
    }

    /// Goes down to where a block begins that wants the room `above` it.
    fn leave(&mut self, above: f32) {
        if !std::mem::take(&mut self.is_first) {
            self.top += self.gap.max(self.px(above));
        }
        self.gap = 0.0;
    }

    /// Lays out `blocks`, close to each other in a tight list.
    fn blocks(&mut self, blocks: &[Block], place: Place, is_tight: bool) {
        if self.nested == DEEPEST {
            return;
        }
        self.nested += 1;
        for block in blocks {
            self.block(block, place, is_tight);
        }
        self.nested -= 1;
    }

    fn block(&mut self, block: &Block, place: Place, is_tight: bool) {
        let lines = block.lines.clone();
        let below = if is_tight { ENTRY } else { PARAGRAPH };
        match &block.kind {
            Kind::Heading(level, align, parts) => {
                let index = place_of(*level);
                let (above, below) = AROUND_HEADINGS[index];
                self.leave(above);
                self.laid.anchor(lines.start, self.top);
                let name = named(&crate::markdown::plain(parts));
                self.laid.headings.push((name, self.top));
                let tone = self.tone;
                if index == HEADINGS.len() - 1 {
                    self.tone = Tone::Quiet;
                }
                self.flow(parts, HEADINGS[index], place, *align);
                self.tone = tone;
                self.gap = self.px(below);
                self.laid.anchor(lines.end, self.top);
            }
            Kind::Paragraph(align, parts) => {
                self.leave(0.0);
                self.laid.anchor(lines.start, self.top);
                self.flow(parts, self.letters, place, *align);
                self.gap = self.px(below);
                self.laid.anchor(lines.end, self.top);
            }
            Kind::Code {
                language,
                text,
                first,
            } => {
                self.leave(0.0);
                self.laid.anchor(lines.start, self.top);
                self.code(*language, text, *first, place);
                self.gap = self.px(CARD);
                self.laid.anchor(lines.end, self.top);
            }
            Kind::Quote(note, inner) => {
                self.leave(0.0);
                self.quote(*note, inner, lines.start, place);
                self.gap = self.px(below.max(PARAGRAPH));
            }
            Kind::List {
                start,
                is_tight: is_own_tight,
                items,
            } => {
                self.leave(0.0);
                self.list(*start, items, *is_own_tight, place);
                self.gap = self.px(below);
            }
            Kind::Table {
                columns,
                has_head,
                rows,
            } => {
                self.leave(0.0);
                self.table(*columns, *has_head, rows, place);
                self.gap = self.px(CARD);
                self.laid.anchor(lines.end, self.top);
            }
            Kind::Rule => {
                self.leave(RULE);
                self.laid.anchor(lines.start, self.top);
                let thin = self.fonts.unit.round().max(1.0);
                self.shape(
                    Rect {
                        x: place.left,
                        y: self.top,
                        width: place.width,
                        height: thin,
                    },
                    Shape::Rule,
                );
                self.top += thin;
                self.gap = self.px(RULE);
                self.laid.anchor(lines.end, self.top);
            }
        }
    }

    fn shape(&mut self, area: Rect, shape: Shape) {
        self.laid.shapes.push((area, shape));
    }

    /// Sets `parts` in rows from the top on.
    fn flow(&mut self, parts: &[Part], style: Style, place: Place, align: Align) {
        let mut setter = Setter::new(self, style, place, align);
        for part in parts {
            setter.add(part);
        }
        setter.end();
    }

    fn quote(&mut self, note: Option<Alert>, inner: &[Block], first: usize, place: Place) {
        let (bar, behind) = (self.px(BAR), self.px(BEHIND_BAR));
        let top = self.top;
        let index = self.laid.shapes.len();
        let inside = Place {
            left: place.left + bar + behind,
            width: (place.width - bar - behind).max(1.0),
        };
        let tone = std::mem::replace(&mut self.tone, Tone::Quiet);
        if let Some(note) = note {
            let (english, german) = match note {
                Alert::Note => ("Note", "Hinweis"),
                Alert::Tip => ("Tip", "Tipp"),
                Alert::Important => ("Important", "Wichtig"),
                Alert::Warning => ("Warning", "Warnung"),
                Alert::Caution => ("Caution", "Vorsicht"),
            };
            self.laid.anchor(first, self.top);
            self.tone = Tone::Alert(note);
            let title = Part::Run(crate::markdown::Run {
                text: self.language.pick(english, german).into_owned(),
                look: Look::BOLD,
                link: None,
            });
            self.flow(&[title], PLAIN, inside, Align::Left);
            self.gap = self.px(ENTRY);
            self.tone = Tone::Text;
        } else {
            self.is_first = true;
        }
        self.blocks(inner, inside, false);
        self.is_first = false;
        self.tone = tone;
        // An empty one shows its bar as well.
        self.top = self.top.max(top + self.px(PLAIN.line));
        let area = Rect {
            x: place.left,
            y: top,
            width: bar,
            height: self.top - top,
        };
        self.laid.shapes.insert(index, (area, Shape::Bar(note)));
    }

    fn list(&mut self, start: Option<u64>, items: &[Item], is_tight: bool, place: Place) {
        let numbers = start.unwrap_or(0)..;
        let last = numbers.clone().nth(items.len().saturating_sub(1));
        let widest = last.map_or(0.0, |last| {
            let number = self.fonts.width(&format!("{last}."), self.letters);
            number + self.px(BEHIND_MARK) + self.px(ENTRY)
        });
        let indent = if start.is_some() {
            self.px(INDENT).max(widest.ceil())
        } else {
            self.px(INDENT)
        };
        let inside = Place {
            left: place.left + indent,
            width: (place.width - indent).max(1.0),
        };
        let line = self.px(self.letters.line);
        for (index, (item, number)) in items.iter().zip(numbers).enumerate() {
            if index > 0 {
                self.gap = self.px(if is_tight { ENTRY } else { PARAGRAPH });
                self.leave(0.0);
            }
            let top = self.top;
            self.laid.anchor(item.lines.start, top);
            let middle = top + (line / 2.0).round();
            let side = self.px(if item.task.is_some() { TASK } else { BULLET });
            let right = inside.left - self.px(BEHIND_MARK);
            let mark = Rect {
                x: right - side,
                y: middle - (side / 2.0).round(),
                width: side,
                height: side,
            };
            match (item.task, start) {
                (Some(is_done), _) => self.shape(mark, Shape::Task(is_done)),
                (None, None) => self.shape(mark, Shape::Bullet(self.depth)),
                (None, Some(_)) => {
                    let text = format!("{number}.");
                    let width = self.fonts.width(&text, self.letters);
                    self.word(&text, right - width, top);
                }
            }
            self.is_first = true;
            self.depth += 1;
            self.blocks(&item.blocks, inside, is_tight);
            self.depth -= 1;
            self.is_first = false;
            // One without a text is as high as its mark.
            self.top = self.top.max(top + line);
        }
    }

    /// Writes `text` alone in a row that begins at `top`.
    fn word(&mut self, text: &str, x: f32, top: f32) {
        let style = self.letters;
        let height = self.px(style.line);
        let font = self.fonts.font(style);
        let from = self.laid.text.len();
        self.laid.text.push_str(text);
        self.laid.runs.push(Run {
            style,
            look: Look::PLAIN,
            tone: self.tone,
            link: None,
        });
        let piece = Piece {
            run: self.laid.runs.len() - 1,
            text: from..self.laid.text.len(),
            x,
            width: self.fonts.width(text, style),
        };
        self.laid.lines.push(Line {
            top,
            height,
            baseline: label::baseline_in(&font, top, height),
            pieces: vec![piece],
        });
    }

    /// Code in a card, in the colours of its language. A line that is wider than the
    /// card goes on in the next row.
    fn code(&mut self, language: crate::lang::Language, text: &str, first: usize, place: Place) {
        let (side, above) = (self.px(CODE_SIDE), self.px(CODE_ABOVE));
        let height = self.px(CODE.line);
        let font = self.fonts.font(CODE);
        let top = self.top;
        let index = self.laid.shapes.len();
        self.top += above;
        let left = place.left + side;
        let room = ((2.0f32.mul_add(-side, place.width)) / font.cell_width + TRIFLE).floor();
        let mut state = State::default();
        let mut tokens: Vec<Token> = Vec::new();
        // One run for each colour.
        let mut runs: Vec<(TokenKind, usize)> = Vec::new();
        for (number, line) in text.split('\n').enumerate() {
            self.laid.anchor(first + number, self.top);
            let line = without_tabs(line);
            tokens.clear();
            tokens.push(Token {
                start: 0,
                kind: TokenKind::Text,
            });
            if language.has_lexer() && lex::Limits::default().have_room_for(&line) {
                lex::lex_line(language, &line, &mut state, &mut tokens);
            }
            let ends = tokens.iter().skip(1).map(|token| token.start);
            let ends: Vec<usize> = ends.chain([line.len()]).collect();
            let mut row = CodeRow::default();
            for (token, end) in tokens.iter().zip(ends) {
                let run = runs.iter().find(|(kind, _)| *kind == token.kind);
                let run = run.map_or(usize::MAX, |(_, run)| *run);
                let run = if run == usize::MAX {
                    self.laid.runs.push(Run {
                        style: CODE,
                        look: Look::PLAIN,
                        tone: Tone::Token(token.kind),
                        link: None,
                    });
                    runs.push((token.kind, self.laid.runs.len() - 1));
                    self.laid.runs.len() - 1
                } else {
                    run
                };
                let mut rest = &line[token.start.min(end)..end];
                while !rest.is_empty() {
                    let length = fitting(&font, rest, room - row.cells);
                    if length == 0 && row.cells > 0.0 {
                        self.end_of_code(&mut row, (left, height), &font);
                        continue;
                    }
                    // In a page without room a sign stands alone.
                    let least = unicode::clusters(rest).next().map_or(rest.len(), str::len);
                    let own = &rest[..length.max(least)];
                    let from = self.laid.text.len();
                    self.laid.text.push_str(own);
                    let cells = label::width(&font, own);
                    row.pieces.push(Piece {
                        run,
                        text: from..self.laid.text.len(),
                        x: font.cell_width.mul_add(row.cells, left),
                        width: cells * font.cell_width,
                    });
                    row.cells += cells;
                    rest = &rest[own.len()..];
                }
            }
            self.end_of_code(&mut row, (left, height), &font);
        }
        self.top += above;
        let card = Rect {
            x: place.left,
            y: top,
            width: place.width,
            height: self.top - top,
        };
        self.laid.shapes.insert(index, (card, Shape::Card));
    }

    /// Ends a row of code.
    fn end_of_code(&mut self, row: &mut CodeRow, (_, height): (f32, f32), font: &FontMetrics) {
        let pieces = std::mem::take(row).pieces;
        if !pieces.is_empty() {
            self.laid.lines.push(Line {
                top: self.top,
                height,
                baseline: label::baseline_in(font, self.top, height),
                pieces,
            });
        }
        self.top += height;
    }

    /// What each of the `columns` of a table wants where nothing in it wraps, what it
    /// needs for its longest words, and what the lines and the room beside them take.
    fn columns_of(
        &mut self,
        columns: usize,
        has_head: bool,
        rows: &[Row],
        most: f32,
    ) -> (Vec<f32>, Vec<f32>, f32) {
        let mut wanted = vec![0.0_f32; columns];
        let mut least = vec![0.0_f32; columns];
        for (index, row) in rows.iter().enumerate() {
            let style = style_in(index, has_head);
            for (column, cell) in row.cells.iter().enumerate().take(columns) {
                let (whole, word) = self.widths_in(cell, style, most);
                wanted[column] = wanted[column].max(whole);
                least[column] = least[column].max(word);
            }
        }
        let thin = self.fonts.unit.round().max(1.0);
        #[expect(clippy::cast_precision_loss, reason = "a few columns")]
        let taken = 2.0f32
            .mul_add(self.px(CELL_SIDE), thin)
            .mul_add(columns as f32, thin);
        (wanted, least, taken)
    }

    /// The same for `blocks` in a cell, where nothing is wider than `most`.
    fn widths_in(&mut self, blocks: &[Block], style: Style, most: f32) -> (f32, f32) {
        let mut widths = (0.0_f32, 0.0_f32);
        for block in blocks {
            let (own, around) = match &block.kind {
                Kind::Heading(level, _, parts) => {
                    (self.widths_of(parts, HEADINGS[place_of(*level)], most), 0.0)
                }
                Kind::Paragraph(_, parts) => (self.widths_of(parts, style, most), 0.0),
                Kind::Code { text, .. } => {
                    let font = self.fonts.font(CODE);
                    let lines = text.split('\n');
                    let lines = lines.map(|line| label::width(&font, &without_tabs(line)));
                    let widest = lines.fold(0.0, f32::max);
                    let own = [widest, widest.min(LEAST_CODE)].map(|own| own * font.cell_width);
                    ((own[0], own[1]), 2.0 * self.px(CODE_SIDE))
                }
                Kind::Quote(_, inner) => {
                    let around = self.px(BAR) + self.px(BEHIND_BAR);
                    (self.widths_in(inner, PLAIN, most), around)
                }
                Kind::List { items, .. } => {
                    let own = items.iter().fold((0.0_f32, 0.0_f32), |widths, item| {
                        let own = self.widths_in(&item.blocks, PLAIN, most);
                        (widths.0.max(own.0), widths.1.max(own.1))
                    });
                    (own, self.px(INDENT))
                }
                Kind::Table {
                    columns,
                    has_head,
                    rows,
                } => {
                    let (wanted, least, taken) = self.columns_of(*columns, *has_head, rows, most);
                    ((wanted.iter().sum(), least.iter().sum()), taken)
                }
                Kind::Rule => ((0.0, 0.0), 0.0),
            };
            widths.0 = widths.0.max(own.0 + around);
            widths.1 = widths.1.max(own.1 + around);
        }
        (widths.0.min(most), widths.1.min(most))
    }

    /// What stands in a cell, the usual running text or anything else.
    fn cell(&mut self, blocks: &[Block], style: Style, place: Place) {
        if let [Block { kind, .. }] = blocks
            && let Kind::Paragraph(align, parts) = kind
        {
            self.flow(parts, style, place, *align);
            return;
        }
        (self.is_first, self.gap) = (true, 0.0);
        self.blocks(blocks, place, false);
        self.is_first = false;
    }

    /// The table with `rows`, whose columns are as wide as what stands in them, as far
    /// as there is room.
    fn table(&mut self, columns: usize, has_head: bool, rows: &[Row], place: Place) {
        let thin = self.fonts.unit.round().max(1.0);
        let (side, above) = (self.px(CELL_SIDE), self.px(CELL_ABOVE));
        let (wanted, least, taken) = self.columns_of(columns, has_head, rows, place.width);
        let widths = shared(&wanted, &least, (place.width - taken).max(1.0));
        let mut edges = vec![place.left];
        for width in &widths {
            let last = edges.last().copied().unwrap_or(place.left);
            edges.push(last + thin + 2.0f32.mul_add(side, width.ceil()));
        }
        let right = edges.last().copied().unwrap_or(place.left);
        let whole = |y: f32| Rect {
            x: place.left,
            y,
            width: right + thin - place.left,
            height: thin,
        };
        let top = self.top;
        self.shape(whole(top), Shape::Border);
        self.top += thin;
        for (index, row) in rows.iter().enumerate() {
            let start = self.top;
            self.laid.anchor(row.line, start);
            let ground = self.laid.shapes.len();
            let mut end = start + self.px(PLAIN.line);
            for (column, cell) in row.cells.iter().enumerate().take(columns) {
                self.top = start + above;
                let inside = Place {
                    left: edges[column] + thin + side,
                    width: widths[column].ceil().max(1.0),
                };
                self.cell(cell, style_in(index, has_head), inside);
                end = end.max(self.top);
            }
            self.top = end.max(start + above + self.px(PLAIN.line)) + above;
            if index == 0 && has_head {
                let area = Rect {
                    height: self.top - start,
                    ..whole(start)
                };
                self.laid.shapes.insert(ground, (area, Shape::Head));
            }
            self.shape(whole(self.top), Shape::Border);
            self.top += thin;
        }
        for x in edges {
            let line = Rect {
                x,
                y: top,
                width: thin,
                height: self.top - top,
            };
            self.shape(line, Shape::Border);
        }
    }

    /// How wide `parts` are in one row, and the widest word of them, where nothing is
    /// wider than `most`.
    fn widths_of(&self, parts: &[Part], style: Style, most: f32) -> (f32, f32) {
        let (mut row, mut widest_row, mut widest) = (0.0_f32, 0.0_f32, 0.0_f32);
        // What of the last word stands before a change of the look.
        let mut open = 0.0;
        let mut before: Option<(&str, Style)> = None;
        for part in parts {
            match part {
                Part::Break => {
                    widest_row = widest_row.max(row);
                    (row, open, before) = (0.0, 0.0, None);
                }
                Part::Picture(picture) => {
                    let (width, _) = self.size_of(picture, most);
                    row += width;
                    widest = widest.max(width);
                    (open, before) = (0.0, None);
                }
                Part::Run(run) => {
                    let own = looking(style, run.look);
                    let pads = if is_boxed(run.look) {
                        2.0 * self.px(PAD)
                    } else {
                        0.0
                    };
                    let behind = lean(before, &run.text, own) * own.size * self.fonts.unit;
                    before = Some((&run.text, own));
                    open += behind;
                    row += self.fonts.width(&run.text, own) + pads + behind;
                    let mut words = Words(&run.text).peekable();
                    while let Some((word, blanks)) = words.next() {
                        let width = open + self.fonts.width(word, own) + pads;
                        widest = widest.max(width);
                        let goes_on = blanks == 0 && words.peek().is_none();
                        open = if goes_on { width } else { 0.0 };
                    }
                }
            }
        }
        (widest_row.max(row).min(most), widest.min(most))
    }

    /// The width and the height that `picture` gets where `most` is as wide as it can
    /// be: the size that the text gives, or its own.
    fn size_of(&self, picture: &Picture, most: f32) -> (f32, f32) {
        let source = self.source_of(picture);
        let own = self.sizes.get(source).copied().flatten();
        let unit = self.fonts.unit;
        #[expect(clippy::cast_precision_loss, reason = "pixels of a picture")]
        let length = |length: Length, whole: f32| match length {
            Length::Pixels(count) => count as f32 * unit,
            Length::Percent(count) => whole * count as f32 / 100.0,
        };
        #[expect(clippy::cast_precision_loss, reason = "pixels of a picture")]
        let own = own.map(|(width, height)| (width.max(1) as f32, height.max(1) as f32));
        let wide = picture.width.map(|own| length(own, most));
        let high = match picture.height {
            Some(Length::Pixels(count)) => Some(length(Length::Pixels(count), 0.0)),
            _ => None,
        };
        let (width, height) = match (own, wide, high) {
            (_, Some(width), Some(height)) => (width, height),
            (Some((own_width, own_height)), Some(width), None) => {
                (width, width * own_height / own_width)
            }
            (Some((own_width, own_height)), None, Some(height)) => {
                (height * own_width / own_height, height)
            }
            (Some((own_width, own_height)), None, None) => (own_width * unit, own_height * unit),
            // As long as nobody knows, it is a line high.
            (None, wide, high) => {
                let line = self.px(PLAIN.line);
                let name = self.fonts.width(&picture.name, PLAIN) + 2.0 * self.px(CELL_SIDE);
                (wide.unwrap_or(name), high.unwrap_or(line))
            }
        };
        let times = 1.0f32
            .min(most.min(MOST_ACROSS) / width)
            .min(MOST_DOWN / height)
            .min((MOST_PIXELS / width / height).sqrt());
        (
            (width * times).round().max(1.0),
            (height * times).round().max(1.0),
        )
    }

    /// The path of `picture` that shows in this light.
    fn source_of<'p>(&self, picture: &'p Picture) -> &'p Target {
        let dark = picture.dark.as_ref().filter(|_| self.is_dark);
        dark.unwrap_or(&picture.source)
    }
}

/// A row of code that is being filled.
#[derive(Default)]
struct CodeRow {
    pieces: Vec<Piece>,
    cells: f32,
}

/// `line` with blanks in the place of its tabs.
fn without_tabs(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\t') {
        return line.into();
    }
    let mut told = String::with_capacity(line.len() + 16);
    let mut column = 0;
    for cluster in unicode::clusters(line) {
        if cluster == "\t" {
            let width = TAB - column % TAB;
            told.extend(std::iter::repeat_n(' ', width));
            column += width;
        } else {
            told.push_str(cluster);
            column += unicode::cells(cluster);
        }
    }
    told.into()
}

/// How many bytes of `text` have room in `room` cells. Of a long text only as much is
/// looked at as has room, because a word can be as long as the whole text.
fn fitting(font: &FontMetrics, text: &str, room: f32) -> usize {
    const SHORT: usize = 256;
    if text.len() <= SHORT && label::width(font, text) <= room + TRIFLE {
        return text.len();
    }
    label::fitting(font, text, room.max(0.0))
}

/// The place of a heading of `level` among the styles.
fn place_of(level: u8) -> usize {
    usize::from(level.saturating_sub(1)).min(HEADINGS.len() - 1)
}

/// How a running text looks in the row `index` of a table.
fn style_in(index: usize, has_head: bool) -> Style {
    if index == 0 && has_head {
        looking(PLAIN, Look::BOLD)
    } else {
        PLAIN
    }
}

/// Shares `room` among columns that want `wanted` and need `least` for their longest
/// words.
fn shared(wanted: &[f32], least: &[f32], room: f32) -> Vec<f32> {
    let (whole, need) = (wanted.iter().sum::<f32>(), least.iter().sum::<f32>());
    if whole <= room {
        return wanted.to_vec();
    }
    if need >= room {
        let times = room / need.max(1.0);
        return { least.iter() }.map(|own| (own * times).floor()).collect();
    }
    let times = (room - need) / (whole - need).max(1.0);
    { wanted.iter().zip(least) }
        .map(|(wanted, least)| (wanted - least).mul_add(times, *least).floor())
        .collect()
}

/// Whether letters of `look` stand in a box.
pub(super) const fn is_boxed(look: Look) -> bool {
    look.has(Look::CODE) || look.has(Look::KEY)
}
