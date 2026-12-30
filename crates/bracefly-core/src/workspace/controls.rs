//! The controls at the ends of the rows of a page: a switch, a few words side by
//! side, a number with a button for less and one for more, a name from a list,
//! buttons, and the keys of a command.

use std::borrow::Cow;

use super::fields::{TextPlaces, list_mark};
use super::input::Input;
use super::sheet::{Sheet, Style};
use crate::access::{Part, Role};
use crate::frame::{Rect, Viewport};

/// The height of a control and of a small one, in pixels at 100 % for letters of
/// 13 pixels, as all measures here, and the radius of their corners.
const HEIGHT: f32 = 30.0;
const SMALL: f32 = 26.0;
const CORNER: f32 = 8.0;
/// A switch: its size, the knob and how far that is from the edge.
const SWITCH: (f32, f32) = (38.0, 22.0);
const KNOB: f32 = 14.0;
/// The room beside a word, around all of them and between two.
const WORD: f32 = 11.0;
const AROUND: f32 = 3.0;
const BETWEEN: f32 = 2.0;
/// The buttons of a number, the least room for it, and that beside it.
const STEP: f32 = 28.0;
const NUMBER: f32 = 52.0;
const ASIDE: f32 = 5.0;
/// A name from a list: its least width, the room beside it, and the mark.
const NAME: f32 = 190.0;
const EDGE: f32 = 11.0;
const MARK: f32 = 28.0;
/// The room beside the text of a button.
const BUTTON: f32 = 13.0;
/// A key: its height, the room beside its name, and between two.
const KEY: f32 = 20.0;
const CAP: f32 = 6.0;
const APART: f32 = 4.0;

/// The signs of the buttons.
const LESS: &str = "\u{2212}";
const MORE: &str = "+";
const BACK: &str = "\u{21A9}";

/// A number that is being typed.
pub(super) struct Typed<'a> {
    pub(super) input: &'a Input,
    /// Whether the field has the keys.
    pub(super) has_keys: bool,
    /// Whether the number is none that counts.
    pub(super) is_wrong: bool,
}

/// What stands at the end of a row; `T` says what a press on a part of it is on.
pub(super) enum Control<'a, T> {
    /// The arrow that puts the value of the start back, with a word for it.
    Back(Cow<'a, str>, T),
    Switch {
        is_on: bool,
        target: T,
    },
    /// Words side by side, of which one is chosen.
    Words {
        words: Vec<(Cow<'a, str>, T)>,
        chosen: usize,
    },
    Number {
        text: String,
        /// What it counts, if that needs a word.
        unit: Cow<'a, str>,
        /// The buttons, each with whether there is a lower or a higher one.
        less: (T, bool),
        more: (T, bool),
        /// The number itself, which can be typed after a press.
        target: T,
        typed: Option<Typed<'a>>,
    },
    /// A name that comes from a list.
    Name {
        text: String,
        target: T,
    },
    Button {
        text: Cow<'a, str>,
        target: T,
    },
    /// A button before all others on the page.
    First {
        text: Cow<'a, str>,
        target: T,
    },
    /// The keys of a command, as the system writes them.
    Keys(&'a str),
    /// A word that says something and does nothing.
    Note(Cow<'a, str>),
}

/// The names on the keys of `shortcut`: what a plus joins stands on keys of its own,
/// and so does what comes one after the other.
fn keys_of(shortcut: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    for chord in shortcut.split(", ") {
        let mut start = 0;
        for (at, _) in chord.match_indices('+') {
            // The plus itself can be the key.
            if at + 1 < chord.len() {
                keys.push(&chord[start..at]);
                start = at + 1;
            }
        }
        keys.push(&chord[start..]);
    }
    keys
}

impl<T: Copy + PartialEq> Control<'_, T> {
    /// The height, in physical pixels.
    pub(super) fn height(&self, sheet: &Sheet<'_, T>) -> f32 {
        sheet.px(match self {
            Self::Back(..) => SMALL,
            Self::Switch { .. } => SWITCH.1,
            Self::Keys(_) | Self::Note(_) => KEY,
            _ => HEIGHT,
        })
    }

    /// The radius of its corners, in pixels of the measures.
    pub(super) const fn corner(&self) -> f32 {
        match self {
            Self::Switch { .. } => SWITCH.1 / 2.0,
            _ => CORNER,
        }
    }

    /// How wide the number shows, in physical pixels.
    fn number_width(text: &str, unit: &str, sheet: &Sheet<'_, T>) -> f32 {
        let own = sheet.width(text, Style::PLAIN) + Self::unit_width(unit, sheet);
        2.0f32
            .mul_add(sheet.px(ASIDE), own)
            .ceil()
            .max(sheet.px(NUMBER))
    }

    /// The same for what it counts, with the room before it.
    fn unit_width(unit: &str, sheet: &Sheet<'_, T>) -> f32 {
        if unit.is_empty() {
            return 0.0;
        }
        sheet.width(unit, Style::SMALL) + sheet.px(3.0)
    }

    /// The width, in physical pixels.
    pub(super) fn width(&self, sheet: &Sheet<'_, T>) -> f32 {
        let padded = |text: &str, style: Style, beside: f32| {
            2.0f32
                .mul_add(sheet.px(beside), sheet.width(text, style))
                .ceil()
        };
        match self {
            Self::Back(..) => sheet.px(SMALL),
            Self::Switch { .. } => sheet.px(SWITCH.0),
            Self::Words { words, .. } => {
                let own = words
                    .iter()
                    .map(|(word, _)| padded(word, Style::PLAIN, WORD));
                #[expect(clippy::cast_precision_loss, reason = "a few words")]
                let gaps = words.len().saturating_sub(1) as f32 * sheet.px(BETWEEN);
                own.sum::<f32>() + gaps + 2.0 * sheet.px(AROUND)
            }
            Self::Number { text, unit, .. } => {
                2.0f32.mul_add(sheet.px(STEP), Self::number_width(text, unit, sheet))
            }
            Self::Name { text, .. } => {
                let own = sheet.width(text, Style::PLAIN).ceil();
                (own + sheet.px(EDGE) + sheet.px(MARK)).max(sheet.px(NAME))
            }
            Self::Button { text, .. } | Self::First { text, .. } => {
                padded(text, Style::PLAIN, BUTTON)
            }
            Self::Keys(shortcut) => {
                let keys = keys_of(shortcut);
                #[expect(clippy::cast_precision_loss, reason = "a few keys")]
                let gaps = (keys.len() - 1) as f32 * sheet.px(APART);
                let own = keys.iter().map(|key| Self::key_width(key, sheet));
                own.sum::<f32>() + gaps
            }
            Self::Note(text) => sheet.width(text, Style::PLAIN).ceil(),
        }
    }

    /// The same for a key.
    fn key_width(key: &str, sheet: &Sheet<'_, T>) -> f32 {
        let own = 2.0f32.mul_add(sheet.px(CAP), sheet.width(key, Style::SMALL));
        own.ceil().max(sheet.px(KEY))
    }

    /// What it is in the row `name`, which says `about` of itself, for whoever reads it
    /// aloud. It lies in `area`.
    pub(super) fn described(
        &self,
        sheet: &Sheet<'_, T>,
        area: Rect,
        (name, about): (&str, &str),
    ) -> Part {
        let own = |role: Role| Part::new(role, name, area).about(about);
        // What stands on a button is its name, and the row says what it is for.
        let button = |text: &str| {
            let text = text.trim_end_matches(['\u{2026}', ' ']);
            Part::new(Role::Button, text, area).about(name).keyed(text)
        };
        match self {
            Self::Back(word, _) => button(word).unnamed(""),
            Self::Switch { is_on, .. } => own(Role::Switch).on(*is_on),
            Self::Words { words, chosen } => {
                let count = words.len();
                let mut left = area.x + sheet.px(AROUND);
                let parts = words.iter().enumerate().map(|(index, (word, _))| {
                    let width = sheet.width(word, Style::PLAIN);
                    let width = 2.0f32.mul_add(sheet.px(WORD), width).ceil();
                    let place = Rect {
                        x: left,
                        width,
                        ..area
                    };
                    left += width + sheet.px(BETWEEN);
                    let word = Part::new(Role::Option, word.as_ref(), place).keyed(index);
                    word.placed(index, count).selected(index == *chosen)
                });
                let parts: Vec<Part> = parts.collect();
                let value = words.get(*chosen).map_or("", |(word, _)| word.as_ref());
                own(Role::Choice).valued(value).with(parts)
            }
            Self::Number {
                text, unit, typed, ..
            } => {
                let value = format!("{text} {unit}");
                let part = own(Role::Number).valued(value.trim());
                match typed {
                    Some(typed) => {
                        let has_keys = typed.has_keys;
                        let places = Self::places_of_typed(sheet, area, typed.input);
                        let field = (name, area);
                        let input = typed.input;
                        let own = places.described(field, input, has_keys, sheet.viewport, 0.0);
                        own.wrong(typed.is_wrong)
                    }
                    None => part,
                }
            }
            Self::Name { text, .. } => own(Role::Picker).valued(text.as_str()),
            Self::Button { text, .. } | Self::First { text, .. } => button(text),
            Self::Keys(shortcut) => Part::new(Role::Label, *shortcut, area),
            Self::Note(text) => Part::new(Role::Label, text.as_ref(), area),
        }
    }

    /// Draws it into `area`, and notes where its parts lie.
    pub(super) fn draw(&self, sheet: &mut Sheet<'_, T>, area: Rect) {
        let palette = sheet.palette;
        let thin = sheet.thin();
        match self {
            Self::Back(_, target) => {
                if sheet.is_over(*target) {
                    sheet.fill(area, palette.hover, CORNER - 2.0);
                }
                sheet.write_middle(BACK, Style::SIGN, area, palette.rail_mark);
                sheet.place(area, *target);
            }
            Self::Switch { is_on, target } => {
                let radius = SWITCH.1 / 2.0;
                let ground = if *is_on {
                    palette.accent
                } else {
                    palette.field
                };
                sheet.fill(area, ground, radius);
                if !is_on {
                    sheet.edge(area, palette.field_line, radius, thin);
                }
                let knob = sheet.px(KNOB);
                let inside = ((area.height - knob) / 2.0).round();
                let x = if *is_on {
                    area.x + area.width - inside - knob
                } else {
                    area.x + inside
                };
                let knob = Rect {
                    x,
                    y: area.y + inside,
                    width: knob,
                    height: knob,
                };
                let color = if *is_on {
                    palette.on_accent
                } else {
                    palette.dim
                };
                sheet.fill(knob, color, KNOB / 2.0);
                sheet.place(area, *target);
            }
            Self::Words { words, chosen } => {
                sheet.fill(area, palette.field, CORNER);
                sheet.edge(area, palette.field_line, CORNER, thin);
                let around = sheet.px(AROUND);
                let mut x = area.x + around;
                for (index, (word, target)) in words.iter().enumerate() {
                    let width = sheet.width(word, Style::PLAIN);
                    let own = Rect {
                        x,
                        y: area.y + around,
                        width: 2.0f32.mul_add(sheet.px(WORD), width).ceil(),
                        height: 2.0f32.mul_add(-around, area.height),
                    };
                    let is_chosen = index == *chosen;
                    if is_chosen {
                        sheet.fill(own, palette.chosen, CORNER - 2.0);
                    } else if sheet.is_over(*target) {
                        sheet.fill(own, palette.hover, CORNER - 2.0);
                    }
                    let color = if is_chosen {
                        palette.name
                    } else {
                        palette.secondary
                    };
                    sheet.write_middle(word, Style::PLAIN, own, color);
                    sheet.place(own, *target);
                    x += own.width + sheet.px(BETWEEN);
                }
            }
            Self::Number { .. } => self.draw_number(sheet, area),
            Self::Name { text, target } => {
                sheet.fill(area, palette.field, CORNER);
                let edge = if sheet.is_over(*target) {
                    palette.dim
                } else {
                    palette.field_line
                };
                sheet.edge(area, edge, CORNER, thin);
                let mark = sheet.px(MARK);
                let room = Rect {
                    width: area.width - mark,
                    ..area
                };
                let x = area.x + sheet.px(EDGE);
                sheet.write(text, Style::PLAIN, x, room, palette.name);
                let place = Rect {
                    x: area.x + area.width - mark,
                    width: mark,
                    ..area
                };
                if sheet.shows(place.y, place.height) {
                    let mark = list_mark(&place, palette.dim, sheet.viewport);
                    sheet.ground().icons.push(mark);
                }
                sheet.place(area, *target);
            }
            Self::Button { text, target } => {
                let ground = if sheet.is_over(*target) {
                    palette.chosen
                } else {
                    palette.button
                };
                sheet.fill(area, ground, CORNER);
                sheet.write_middle(text, Style::PLAIN, area, palette.name);
                sheet.place(area, *target);
            }
            Self::First { text, target } => {
                sheet.fill(area, palette.accent, CORNER);
                sheet.write_middle(text, Style::PLAIN, area, palette.on_accent);
                sheet.place(area, *target);
            }
            Self::Keys(shortcut) => {
                let mut x = area.x;
                for key in keys_of(shortcut) {
                    let own = Rect {
                        x,
                        width: Self::key_width(key, sheet),
                        ..area
                    };
                    sheet.fill(own, palette.field, 5.0);
                    sheet.edge(own, palette.field_line, 5.0, thin);
                    sheet.write_middle(key, Style::SMALL, own, palette.name);
                    x += own.width + sheet.px(APART);
                }
            }
            Self::Note(text) => {
                sheet.write_middle(text, Style::PLAIN, area, palette.dim);
            }
        }
    }

    /// Where the number `input` stands that is being typed between the buttons in `area`:
    /// in the middle as the number does otherwise, as long as it has the room with the
    /// caret behind it.
    fn places_of_typed(sheet: &Sheet<'_, T>, area: Rect, input: &Input) -> TextPlaces {
        let step = sheet.px(STEP);
        let number = Rect {
            x: area.x + step,
            width: 2.0f32.mul_add(-step, area.width),
            ..area
        };
        let (aside, cell) = (sheet.px(ASIDE), sheet.viewport.interface.cell_width);
        let own = sheet.width(&input.text(), Style::PLAIN);
        let free = ((number.width - own) / 2.0).min(number.width - own - cell - aside);
        let mut places = text_in(&number, aside, sheet.viewport);
        places.left = (number.x + free).round().max(places.left);
        places
    }

    /// Draws a number with its buttons.
    fn draw_number(&self, sheet: &mut Sheet<'_, T>, area: Rect) {
        let Self::Number {
            text,
            unit,
            less,
            more,
            target,
            typed,
        } = self
        else {
            return;
        };
        let palette = sheet.palette;
        let (thin, step) = (sheet.thin(), sheet.px(STEP));
        let (edge, thick) = match typed {
            Some(typed) if typed.is_wrong => (palette.failed, sheet.px(2.0)),
            Some(typed) if typed.has_keys => (palette.accent, sheet.px(2.0)),
            _ => (palette.field_line, thin),
        };
        sheet.fill(area, palette.field, CORNER);
        let number = Rect {
            x: area.x + step,
            width: 2.0f32.mul_add(-step, area.width),
            ..area
        };
        let ends = [
            (LESS, *less, area.x),
            (MORE, *more, area.x + area.width - step),
        ];
        for (sign, (target, can_go), x) in ends {
            let own = Rect {
                x,
                width: step,
                ..area
            };
            if can_go && sheet.is_over(target) {
                let inside = Rect {
                    x: own.x + thin,
                    y: own.y + thin,
                    width: 2.0f32.mul_add(-thin, own.width),
                    height: 2.0f32.mul_add(-thin, own.height),
                };
                sheet.fill(inside, palette.hover, CORNER - 1.0);
            }
            let color = if can_go {
                palette.secondary
            } else {
                palette.field_line
            };
            sheet.write_middle(sign, Style::SIGN, own, color);
            sheet.place(own, target);
        }
        sheet.edge(area, edge, CORNER, thick.max(1.0));
        sheet.place(number, *target);
        if let Some(typed) = typed {
            let places = Self::places_of_typed(sheet, area, typed.input);
            if sheet.shows(number.y, number.height) {
                let viewport = sheet.viewport;
                places.draw(typed.input, typed.has_keys, viewport, 0.0, sheet.ground());
            }
            sheet.place_field(*target, places);
            return;
        }
        let units = Self::unit_width(unit, sheet);
        let own = sheet.width(text, Style::PLAIN);
        let x = (number.x + (number.width - own - units) / 2.0).round();
        let end = sheet.write(text, Style::PLAIN, x, number, palette.name);
        if !unit.is_empty() {
            let x = end + sheet.px(3.0);
            sheet.write(unit, Style::SMALL, x, number, palette.dim);
        }
    }
}

/// The text of a field of one line in the middle of `area`, `aside` pixels from its
/// edges.
pub(super) fn text_in(area: &Rect, aside: f32, viewport: &Viewport) -> TextPlaces {
    let line = viewport.interface.line_height;
    TextPlaces {
        left: area.x + aside,
        right: area.x + area.width - aside,
        top: area.y + ((area.height - line) / 2.0).round(),
        lines: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::keys_of;

    #[test]
    fn a_shortcut_has_a_key_for_each_of_its_parts() {
        for (shortcut, keys) in [
            ("F7", &["F7"][..]),
            ("Ctrl+Shift+N", &["Ctrl", "Shift", "N"]),
            ("Ctrl++", &["Ctrl", "+"]),
            ("+", &["+"]),
            ("Shift, Shift", &["Shift", "Shift"]),
            ("Ctrl, Ctrl+\u{2191}", &["Ctrl", "Ctrl", "\u{2191}"]),
            ("\u{21E7}\u{2318}O", &["\u{21E7}\u{2318}O"]),
        ] {
            assert_eq!(keys_of(shortcut), keys, "{shortcut}");
        }
    }
}
