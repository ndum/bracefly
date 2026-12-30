//! The page with what is new: its title beside the icon of the editor, and below it each
//! subject of a version in a card, two beside each other where there is room.
//!
//! The text is Markdown like any other. Its first heading is the title, one of the second
//! level is a version, and one of the third begins a card.

use super::{Card, Fonts, HEADINGS, LITTLE, Laid, PLAIN, Place, Shape, Sizes, Tone, Writer, named};
use crate::frame::{FontUse, Rect};
use crate::markdown::{self, Align, Block, Kind, Look, Part, Run};
use crate::ui::Language;
use crate::workspace::about;
use crate::workspace::sheet::Style;

/// The most that the page is wide, and the width from which two cards stand beside each
/// other.
const WIDEST: f32 = 860.0;
const ROOM_FOR_TWO: f32 = 640.0;
/// The side of the icon at the top, the one where the page is narrow, the room behind it
/// and below it.
const LOGO: f32 = 64.0;
const SMALL_LOGO: f32 = 44.0;
const BEHIND_LOGO: f32 = 18.0;
const BELOW_LOGO: f32 = 20.0;
/// The room between two cards, above the first one, and in a card at its sides and above
/// and below what stands in it.
const BETWEEN: f32 = 14.0;
const ABOVE_CARDS: f32 = 18.0;
const SIDE: f32 = 16.0;
const ABOVE: f32 = 14.0;
/// The side of the tile with the icon of a card, and the room behind it.
const TILE: f32 = 30.0;
const BEHIND_TILE: f32 = 13.0;
/// The letters in a card, and its heading.
const LETTERS: Style = Style::of(FontUse::INTERFACE, 13.0, 20.0);
const HEADING: Style = HEADINGS[2];
/// The room between that heading and the text below it.
const BELOW_HEADING: f32 = 2.0;

/// The level of the heading that `block` is.
const fn level(block: &Block) -> Option<u8> {
    match &block.kind {
        Kind::Heading(level, ..) => Some(*level),
        _ => None,
    }
}

impl Laid {
    /// Lays `blocks` out as what is new.
    pub(in crate::workspace::preview) fn of_news(
        blocks: &[Block],
        fonts: Fonts,
        width: f32,
        sizes: &Sizes,
        look: (Language, bool),
    ) -> Self {
        let (mut writer, place) = Writer::begin(fonts, (width, WIDEST), sizes, look);
        writer.news(blocks, place);
        writer.end()
    }
}

impl Writer<'_> {
    fn news(&mut self, blocks: &[Block], place: Place) {
        let mut rest = blocks;
        if let [title, version, after @ ..] = blocks
            && let (Kind::Heading(1, _, title), Kind::Heading(2, _, own)) =
                (&title.kind, &version.kind)
        {
            self.hello(title, own, place);
            rest = after;
        }
        while let [first, after @ ..] = rest {
            match level(first) {
                Some(3) => {
                    let is_after = |own: &Block| level(own).is_some_and(|level| level < 3);
                    let end = rest.iter().position(is_after).unwrap_or(rest.len());
                    self.cards(&rest[..end], place);
                    rest = &rest[end..];
                    continue;
                }
                Some(2) => {
                    let mut own = first.clone();
                    if let Kind::Heading(_, _, parts) = &mut own.kind {
                        *parts = versioned(parts);
                    }
                    self.block(&own, place, false);
                }
                _ => self.block(first, place, false),
            }
            rest = after;
        }
    }

    /// The icon of the editor, and beside it the title of the page with the newest version.
    fn hello(&mut self, title: &[Part], version: &[Part], place: Place) {
        let is_little = place.width < self.px(LITTLE);
        let side = self.px(if is_little { SMALL_LOGO } else { LOGO });
        let top = self.top;
        let logo = Rect {
            x: place.left,
            y: top,
            width: side,
            height: side,
        };
        self.shape(logo, Shape::Logo);
        let taken = side + self.px(BEHIND_LOGO);
        let beside = Place {
            left: place.left + taken,
            width: (place.width - taken).max(1.0),
        };
        let height = self.px(HEADINGS[0].line) + self.px(PLAIN.line);
        self.top += ((side - height) / 2.0).round().max(0.0);
        self.is_first = false;
        self.laid
            .headings
            .push((named(&markdown::plain(title)), top));
        self.flow(title, HEADINGS[0], beside, Align::Left);
        let tone = std::mem::replace(&mut self.tone, Tone::Quiet);
        self.flow(&versioned(version), PLAIN, beside, Align::Left);
        self.tone = tone;
        self.top = self.top.max(top + side);
        self.gap = self.px(BELOW_LOGO);
    }

    /// The cards of a version, each of which begins with its heading. Two beside each other
    /// are equally high, and one that is left over is as wide as both.
    fn cards(&mut self, blocks: &[Block], place: Place) {
        self.leave(ABOVE_CARDS);
        let cards: Vec<&[Block]> = blocks.chunk_by(|_, next| level(next) != Some(3)).collect();
        let between = self.px(BETWEEN);
        let has_two = place.width >= self.px(ROOM_FOR_TWO);
        let half = ((place.width - between) / 2.0).floor();
        for row in cards.chunks(if has_two { 2 } else { 1 }) {
            let top = self.top;
            let ground = self.laid.shapes.len();
            let mut end = top;
            let mut own = Vec::with_capacity(row.len());
            for (index, card) in row.iter().enumerate() {
                let place = match (row.len(), index) {
                    (1, _) => place,
                    (_, 0) => Place {
                        width: half,
                        ..place
                    },
                    _ => Place {
                        left: place.left + place.width - half,
                        width: half,
                    },
                };
                self.top = top;
                let first = self.laid.lines.len();
                let name = self.card(card, place);
                end = end.max(self.top);
                own.push((name, place, first..self.laid.lines.len()));
            }
            for (name, place, lines) in own {
                let area = Rect {
                    x: place.left,
                    y: top,
                    width: place.width,
                    height: end - top,
                };
                self.laid.shapes.insert(ground, (area, Shape::Card));
                self.laid.cards.push(Card { name, area, lines });
            }
            self.top = end + between;
        }
        self.top -= between;
    }

    /// One of them, from the top on: its heading behind its icon, and what it says below.
    /// Gives back what that heading says.
    fn card(&mut self, blocks: &[Block], place: Place) -> String {
        let (side, above) = (self.px(SIDE), self.px(ABOVE));
        let mut inside = Place {
            left: place.left + side,
            width: 2.0f32.mul_add(-side, place.width).max(1.0),
        };
        self.top += above;
        let top = self.top;
        let mut end = top;
        let mut name = String::new();
        let mut rest = blocks;
        if let [first, after @ ..] = blocks
            && let Kind::Heading(3, align, parts) = &first.kind
        {
            name = markdown::plain(parts);
            if let Some(icon) = about::icon_of(&name, self.language) {
                let tile = self.px(TILE);
                let area = Rect {
                    x: inside.left,
                    y: top,
                    width: tile,
                    height: tile,
                };
                self.shape(area, Shape::Tile(icon));
                let taken = tile + self.px(BEHIND_TILE);
                inside.left += taken;
                inside.width = (inside.width - taken).max(1.0);
                end += tile;
            }
            self.laid.anchor(first.lines.start, top);
            self.laid.headings.push((named(&name), top));
            self.flow(parts, HEADING, inside, *align);
            self.top += self.px(BELOW_HEADING);
            rest = after;
        }
        let letters = std::mem::replace(&mut self.letters, LETTERS);
        let tone = std::mem::replace(&mut self.tone, Tone::Quiet);
        (self.is_first, self.gap) = (true, 0.0);
        self.blocks(rest, inside, false);
        (self.is_first, self.gap) = (false, 0.0);
        self.tone = tone;
        self.letters = letters;
        self.top = self.top.max(end) + above;
        name
    }
}

/// The heading `parts` of a version, which only has its number, with a word before it.
fn versioned(parts: &[Part]) -> Vec<Part> {
    let word = Part::Run(Run {
        text: "Version ".to_owned(),
        look: Look::PLAIN,
        link: None,
    });
    [word].into_iter().chain(parts.iter().cloned()).collect()
}
