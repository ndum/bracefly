//! What a dialog is made of: texts, fields with their names above them, a few words of
//! which one counts, lists, and the buttons at the end. They come one below the other,
//! as high as they are, and note where they lie, as the parts of a page do ([`Sheet`]).

use std::borrow::Cow;

use super::super::controls::text_in;
use super::super::fields::list_mark;
use super::super::input::Input;
use super::super::overlay::Choice;
use super::super::sheet::{Sheet, Style};
use super::Target;
use crate::access::{Part, Role};
use crate::frame::{Color, FontUse, Rect, Viewport};
use crate::icons::Icon;

/// The room beside, above and below the parts of a dialog, in pixels at 100 % for letters
/// of 13 pixels, as all measures here.
const BESIDE: f32 = 22.0;
const ABOVE: f32 = 20.0;
const BELOW: f32 = 18.0;
/// The room between two parts, between the name of a field and the field, and between that
/// and what is said of it.
const BETWEEN: f32 = 14.0;
const NAME: f32 = 5.0;
const HELP: f32 = 5.0;
/// The height of a field and of a row in a list, the radius of their corners, and the room
/// beside the text in them.
const FIELD: f32 = 34.0;
const ROW: f32 = 30.0;
const CORNER: f32 = 8.0;
const ASIDE: f32 = 11.0;
/// The side of an icon and of a box to tick.
const ICON: f32 = 16.0;
const TICK: f32 = 15.0;
/// The room between two buttons, and that before the last row.
const GAP: f32 = 8.0;
const BUTTONS: f32 = 20.0;
/// The title.
const TITLE: Style = Style::of(FontUse::HEADING, 17.0, 24.0);

/// How something is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    /// It explains.
    Plain,
    /// All is well.
    Good,
    /// Something is wrong.
    Wrong,
    /// Something can go wrong.
    Careful,
}

/// A field that one types into.
pub(super) struct Field<'a> {
    pub(super) target: Target,
    /// What stands above it; a field without it has its name in `hint` alone.
    pub(super) name: Cow<'a, str>,
    /// What stands in it as long as nothing is typed.
    pub(super) hint: Cow<'a, str>,
    pub(super) input: &'a Input,
    pub(super) icon: Option<Icon>,
    /// Whether nobody beside the user may read it.
    pub(super) is_secret: bool,
    pub(super) is_wrong: bool,
    /// The button beside it.
    pub(super) button: Option<(Cow<'a, str>, Target)>,
}

/// A row of a list.
pub(super) enum Line<'a> {
    /// A heading with something at its end, which nobody can take.
    Heading(Cow<'a, str>, Cow<'a, str>),
    /// Something that is only there to be read.
    Note(Cow<'a, str>, Tone),
    Item {
        icon: Option<Icon>,
        /// What stands before the name with less weight, such as the group of a project.
        before: &'a str,
        name: Cow<'a, str>,
        /// What stands at the end.
        end: Cow<'a, str>,
        /// What a screen reader says of it besides that.
        about: Cow<'a, str>,
    },
}

/// A button at the end.
pub(super) struct Button<'a> {
    pub(super) target: Target,
    pub(super) text: Cow<'a, str>,
    /// Whether it is the one that Enter presses.
    pub(super) is_main: bool,
    pub(super) is_enabled: bool,
}

/// Which part has the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Focus {
    pub(super) at: Target,
    /// Whether the keys went there and not the mouse, so that a ring shows it.
    pub(super) by_keys: bool,
}

/// A dialog that is being laid out.
pub(super) struct Form<'a> {
    pub(super) sheet: Sheet<'a, Target>,
    /// The card, and how high it is by now.
    card: Rect,
    focus: Focus,
    /// The most rows that a list has.
    pub(super) most: usize,
    /// Where the rows of the open list lie, and how many of them show.
    list: Option<(Rect, usize)>,
}

/// A dialog that is laid out.
pub(super) struct Laid<'a> {
    pub(super) sheet: Sheet<'a, Target>,
    pub(super) card: Rect,
    /// Where the rows of its list lie, and how many of them show.
    pub(super) list: Option<(Rect, usize)>,
}

/// The height of a row in a list on `sheet`.
pub(super) fn row_height(sheet: &Sheet<'_, Target>) -> f32 {
    sheet.px(ROW)
}

impl<'a> Form<'a> {
    /// A dialog `width` pixels of the measures wide in the middle of `viewport`, that
    /// begins at `top` and whose list has `most` rows.
    pub(super) fn new(
        viewport: &'a Viewport,
        (width, top, most): (f32, f32, usize),
        focus: Focus,
        over: Option<Target>,
        is_drawn: bool,
    ) -> Self {
        let sheet = Sheet::new(viewport, viewport.area(), is_drawn, over);
        let window = viewport.area().width;
        let room = 2.0f32.mul_add(-sheet.px(GAP), window);
        let width = sheet.px(width).min(room).max(0.0);
        let card = Rect {
            x: ((window - width) / 2.0).round(),
            y: top,
            width,
            height: sheet.px(ABOVE),
        };
        Self {
            sheet,
            card,
            focus,
            most,
            list: None,
        }
    }

    /// The rest of the card with room for `height` pixels in it, between its edges.
    fn next(&mut self, height: f32) -> Rect {
        let beside = self.sheet.px(BESIDE);
        let area = Rect {
            x: self.card.x + beside,
            y: self.card.y + self.card.height,
            width: 2.0f32.mul_add(-beside, self.card.width).max(0.0),
            height,
        };
        self.card.height += height;
        area
    }

    /// Leaves `pixels` of the measures free.
    fn leave(&mut self, pixels: f32) {
        self.card.height += self.sheet.px(pixels);
    }

    /// Whether `target` has the keys.
    fn has_keys(&self, target: Target) -> bool {
        self.focus.at == target
    }

    /// The ring around `area`, where `target` has the keys.
    fn ring(&mut self, target: Target, area: Rect, radius: f32) {
        if self.has_keys(target) && self.focus.by_keys {
            self.sheet.ring(area, radius);
        }
    }

    /// The title at the top.
    pub(super) fn title(&mut self, text: &str) {
        let height = self.sheet.px(TITLE.line);
        let area = self.next(height);
        let color = self.sheet.palette.name;
        self.sheet.write(text, TITLE, area.x, area, color);
        let heading = || Part::new(Role::Heading, text, area).deep(0);
        self.sheet.tell(area, heading);
    }

    /// `text` in rows below what is there, with the color of `tone`.
    fn say(&mut self, text: &str, tone: Tone) {
        let width = self.next(0.0).width;
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = self.sheet.rows_of(text, Style::SMALL, width).len() as f32;
        let height = rows * self.sheet.px(Style::SMALL.line);
        let area = self.next(height);
        let color = self.color_of(tone);
        let start = (area.x, area.y);
        self.sheet
            .write_rows(text, Style::SMALL, start, area.width, color);
        // What comes after a press is told at once.
        self.sheet.tell(area, || {
            let part = Part::new(Role::Label, text, area).wrong(tone == Tone::Wrong);
            if tone == Tone::Plain {
                part
            } else {
                part.live()
            }
        });
    }

    const fn color_of(&self, tone: Tone) -> Color {
        let palette = self.sheet.palette;
        match tone {
            Tone::Plain => palette.dim,
            Tone::Good => palette.added,
            Tone::Wrong => palette.failed,
            Tone::Careful => palette.changed,
        }
    }

    /// What the dialog is for, below its title.
    pub(super) fn about(&mut self, text: &str) {
        self.leave(2.0);
        self.say(text, Tone::Plain);
    }

    /// What there is to say of the part above.
    pub(super) fn help(&mut self, text: &str, tone: Tone) {
        self.leave(HELP);
        self.say(text, tone);
    }

    /// The name of what comes next.
    fn name(&mut self, text: &str) {
        let height = self.sheet.px(Style::SMALL.line);
        let area = self.next(height);
        let color = self.sheet.palette.secondary;
        self.sheet.write(text, Style::SMALL, area.x, area, color);
        self.leave(NAME);
    }

    /// `text` on a ground of its own with a sign before it, and with a box to tick
    /// below it: its text, whether it is ticked, and what a press on it is on.
    pub(super) fn note(&mut self, text: &str, tone: Tone, tick: Option<(&str, bool, Target)>) {
        self.leave(BETWEEN);
        let (above, aside) = (self.sheet.px(10.0), self.sheet.px(12.0));
        let (icon, line) = (self.sheet.px(ICON), self.sheet.px(Style::SMALL.line));
        let place = self.next(0.0);
        let room = place.width - 3.0 * aside - icon;
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = self.sheet.rows_of(text, Style::SMALL, room).len() as f32;
        let below = if tick.is_some() {
            self.sheet.px(6.0 + TICK.max(Style::SMALL.line))
        } else {
            0.0
        };
        let height = 2.0f32.mul_add(above, rows * line) + below;
        let area = self.next(height);
        let palette = self.sheet.palette;
        let ground = if tone == Tone::Careful {
            palette.fresh
        } else {
            palette.gone
        };
        self.sheet.fill(area, ground, CORNER);
        let sign = Rect {
            x: area.x + aside,
            y: area.y + above,
            width: icon,
            height: line,
        };
        let color = self.color_of(tone);
        self.sheet.icon(sign, Icon::Warning, ICON, color);
        let left = sign.x + icon + aside;
        let start = (left, area.y + above);
        let end = self
            .sheet
            .write_rows(text, Style::SMALL, start, room, palette.name);
        self.sheet.tell(area, || {
            let is_wrong = tone == Tone::Wrong;
            Part::new(Role::Label, text, area).wrong(is_wrong).live()
        });
        if let Some((text, is_ticked, target)) = tick {
            let row = Rect {
                x: left,
                y: end + self.sheet.px(6.0),
                width: room,
                height: self.sheet.px(TICK.max(Style::SMALL.line)),
            };
            self.tick(text, is_ticked, target, row);
        }
    }

    /// A box to tick with `text` behind it in `row`.
    fn tick(&mut self, text: &str, is_ticked: bool, target: Target, row: Rect) {
        let (side, palette) = (self.sheet.px(TICK), self.sheet.palette);
        let own = Rect {
            y: row.y + ((row.height - side) / 2.0).round(),
            width: side,
            height: side,
            ..row
        };
        if is_ticked {
            self.sheet.fill(own, palette.accent, TICK / 4.0);
            self.sheet.icon(own, Icon::Done, TICK, palette.on_accent);
        } else {
            let thin = self.sheet.thin();
            self.sheet.fill(own, palette.field, TICK / 4.0);
            self.sheet.edge(own, palette.dim, TICK / 4.0, thin);
        }
        let left = own.x + side + self.sheet.px(GAP);
        self.sheet
            .write(text, Style::SMALL, left, row, palette.name);
        self.sheet.place(row, target);
        self.sheet.stop(target, row);
        self.ring(target, own, TICK / 4.0);
        let has_keys = self.has_keys(target);
        self.sheet.tell(row, || {
            let part = Part::new(Role::CheckBox, text, row).on(is_ticked);
            part.focused(has_keys)
        });
    }

    /// A few words side by side over the whole width, of which the one at `chosen` counts,
    /// with `name` above them, which only a screen reader says if nothing `shows` it.
    pub(super) fn words(
        &mut self,
        (name, shows): (&str, bool),
        words: &[(Cow<'_, str>, Target)],
        chosen: usize,
    ) {
        self.leave(BETWEEN);
        if shows {
            self.name(name);
        }
        let height = self.sheet.px(FIELD);
        let area = self.next(height);
        let palette = self.sheet.palette;
        let (thin, around) = (self.sheet.thin(), self.sheet.px(3.0));
        self.sheet.fill(area, palette.field, CORNER);
        self.sheet.edge(area, palette.field_line, CORNER, thin);
        #[expect(clippy::cast_precision_loss, reason = "a few words")]
        let width = 2.0f32.mul_add(-around, area.width) / words.len().max(1) as f32;
        let stop = words
            .get(chosen)
            .map_or(Target::Card, |(_, target)| *target);
        self.sheet.stop(stop, area);
        let mut told = Vec::new();
        for (index, (word, target)) in words.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few words")]
            let left = (area.x + around + index as f32 * width).round();
            #[expect(clippy::cast_precision_loss, reason = "a few words")]
            let right = (area.x + around + (index + 1) as f32 * width).round();
            let own = Rect {
                x: left,
                y: area.y + around,
                width: right - left,
                height: 2.0f32.mul_add(-around, area.height),
            };
            let is_chosen = index == chosen;
            if is_chosen {
                self.sheet.fill(own, palette.chosen, CORNER - 2.0);
            } else if self.sheet.is_over(*target) {
                self.sheet.fill(own, palette.hover, CORNER - 2.0);
            }
            let color = if is_chosen {
                palette.name
            } else {
                palette.secondary
            };
            self.sheet.write_middle(word, Style::PLAIN, own, color);
            self.sheet.place(own, *target);
            let word = Part::new(Role::Option, word.as_ref(), own).keyed(index);
            told.push(word.placed(index, words.len()).selected(is_chosen));
        }
        self.ring(stop, area, CORNER);
        let (has_keys, value) = (self.has_keys(stop), words.get(chosen));
        let value = value.map_or("", |(word, _)| word.as_ref());
        self.sheet.tell(area, || {
            let part = Part::new(Role::Choice, name, area).valued(value).with(told);
            part.focused(has_keys)
        });
    }

    /// A field.
    pub(super) fn field(&mut self, field: &Field<'_>) {
        self.leave(BETWEEN);
        if !field.name.is_empty() {
            self.name(&field.name);
        }
        let height = self.sheet.px(FIELD);
        let whole = self.next(height);
        let button = field.button.as_ref().map(|(text, target)| {
            let width = 2.0f32.mul_add(self.sheet.px(13.0), self.sheet.width(text, Style::PLAIN));
            (text, *target, width.ceil())
        });
        let taken = button.map_or(0.0, |(.., width)| width + self.sheet.px(GAP));
        let area = Rect {
            width: (whole.width - taken).max(0.0),
            ..whole
        };
        let palette = self.sheet.palette;
        let has_keys = self.has_keys(field.target);
        let (thin, thick) = (self.sheet.thin(), self.sheet.px(2.0).max(1.0));
        let edge = match (field.is_wrong, has_keys) {
            (true, true) => (palette.failed, thick),
            (true, false) => (palette.failed, thin),
            (false, true) => (palette.accent, thick),
            (false, false) => (palette.field_line, thin),
        };
        self.sheet.fill(area, palette.field, CORNER);
        self.sheet.edge(area, edge.0, CORNER, edge.1);
        let mut left = self.sheet.px(ASIDE);
        if let Some(icon) = field.icon {
            let place = Rect {
                x: area.x + left,
                width: self.sheet.px(ICON),
                ..area
            };
            self.sheet.icon(place, icon, ICON, palette.dim);
            left += place.width + self.sheet.px(GAP);
        }
        let viewport = self.sheet.viewport;
        let mut places = text_in(&area, self.sheet.px(ASIDE), viewport);
        places.left = area.x + left;
        let shown = if field.is_secret {
            Cow::Owned(field.input.masked())
        } else {
            Cow::Borrowed(field.input)
        };
        if self.sheet.shows(area.y, area.height) {
            if shown.is_empty() {
                places.draw_hint(&field.hint, viewport, 0.0, self.sheet.ground());
            }
            places.draw(&shown, has_keys, viewport, 0.0, self.sheet.ground());
        }
        self.sheet.place(area, field.target);
        self.sheet.stop(field.target, area);
        self.sheet.place_field(field.target, places);
        let name = if field.name.is_empty() {
            &field.hint
        } else {
            &field.name
        };
        self.sheet.tell(area, || {
            let part = places.described((name, area), &shown, has_keys, viewport, 0.0);
            let part = part.secret(field.is_secret).wrong(field.is_wrong);
            if shown.is_empty() && !field.name.is_empty() {
                part.about(field.hint.as_ref())
            } else {
                part
            }
        });
        if let Some((text, target, width)) = button {
            let own = Rect {
                x: whole.x + whole.width - width,
                width,
                ..whole
            };
            let button = Button {
                target,
                text: Cow::Borrowed(text.as_ref()),
                is_main: false,
                is_enabled: true,
            };
            self.button(&button, own);
        }
    }

    /// A value that a list has, which a press shows: its name above it and an icon before
    /// it.
    pub(super) fn picker(&mut self, name: &str, value: &str, icon: Option<Icon>, target: Target) {
        self.leave(BETWEEN);
        self.name(name);
        let height = self.sheet.px(FIELD);
        let area = self.next(height);
        let palette = self.sheet.palette;
        let thin = self.sheet.thin();
        let edge = if self.sheet.is_over(target) {
            palette.dim
        } else {
            palette.field_line
        };
        self.sheet.fill(area, palette.field, CORNER);
        self.sheet.edge(area, edge, CORNER, thin);
        let mut left = area.x + self.sheet.px(ASIDE);
        if let Some(icon) = icon {
            let place = Rect {
                x: left,
                width: self.sheet.px(ICON),
                ..area
            };
            self.sheet.icon(place, icon, ICON, palette.dim);
            left += place.width + self.sheet.px(GAP);
        }
        let mark = Rect {
            x: area.x + area.width - height,
            width: height,
            ..area
        };
        let room = Rect {
            width: mark.x - area.x,
            ..area
        };
        self.sheet
            .write(value, Style::PLAIN, left, room, palette.name);
        if self.sheet.shows(area.y, area.height) {
            let mark = list_mark(&mark, palette.dim, self.sheet.viewport);
            self.sheet.ground().icons.push(mark);
        }
        self.sheet.place(area, target);
        self.sheet.stop(target, area);
        self.ring(target, area, CORNER);
        let has_keys = self.has_keys(target);
        self.sheet.tell(area, || {
            let part = Part::new(Role::Picker, name, area).valued(value);
            part.focused(has_keys)
        });
    }

    /// A list of `count` rows, of which `lines` show: from the first one on that `choice`
    /// says. Each is the row of its number.
    pub(super) fn list(
        &mut self,
        (name, count): (&str, usize),
        lines: &[Line<'_>],
        choice: Choice,
    ) {
        self.leave(BETWEEN - 2.0);
        let (inside, height) = (self.sheet.px(5.0), self.sheet.px(ROW));
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = self.most as f32 * height;
        let area = self.next(2.0f32.mul_add(inside, rows));
        let palette = self.sheet.palette;
        let thin = self.sheet.thin();
        self.sheet.fill(area, palette.card, CORNER + 2.0);
        self.sheet.edge(area, palette.card_line, CORNER + 2.0, thin);
        let place = Rect {
            y: area.y + inside,
            height: rows,
            ..area
        };
        self.list = Some((place, self.most));
        let mut told = Vec::new();
        for (at, line) in lines.iter().enumerate() {
            let index = choice.first + at;
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let own = Rect {
                x: area.x + inside,
                y: at as f32 * height + place.y,
                width: 2.0f32.mul_add(-inside, area.width),
                height,
            };
            let is_chosen = index == choice.chosen;
            let part = self.line(line, index, is_chosen, own);
            told.push(part.keyed(index).placed(index, count));
        }
        self.sheet
            .tell(area, || Part::new(Role::List, name, area).with(told));
    }

    /// Draws the row `line` with the number `index` into `area`.
    fn line(&mut self, line: &Line<'_>, index: usize, is_chosen: bool, area: Rect) -> Part {
        let palette = self.sheet.palette;
        let aside = self.sheet.px(10.0);
        let (left, right) = (area.x + aside, area.x + area.width - aside);
        // The end has its room before the rest.
        let ends = |sheet: &mut Sheet<'_, Target>, text: &str| {
            let width = sheet.width(text, Style::SMALL);
            let room = Rect {
                x: right - width,
                width: width + sheet.px(1.0),
                ..area
            };
            sheet.write(text, Style::SMALL, room.x, room, palette.dim);
            let taken = if text.is_empty() { 0.0 } else { width + aside };
            Rect {
                width: right - taken - area.x,
                ..area
            }
        };
        match line {
            Line::Heading(name, end) => {
                let room = ends(&mut self.sheet, end);
                self.sheet
                    .write(name, Style::SMALL, left, room, palette.dim);
                Part::new(Role::Heading, name.as_ref(), area).about(end.as_ref())
            }
            Line::Note(text, tone) => {
                let room = Rect {
                    width: right - area.x,
                    ..area
                };
                let color = self.color_of(*tone);
                self.sheet.write(text, Style::SMALL, left, room, color);
                let is_wrong = *tone == Tone::Wrong;
                Part::new(Role::Label, text.as_ref(), area).wrong(is_wrong)
            }
            Line::Item {
                icon,
                before,
                name,
                end,
                about,
            } => {
                let target = Target::Row(index);
                if is_chosen {
                    self.sheet.fill(area, palette.chosen, CORNER - 2.0);
                } else if self.sheet.is_over(target) {
                    self.sheet.fill(area, palette.hover, CORNER - 2.0);
                }
                let mut x = left;
                if let Some(icon) = icon {
                    let place = Rect {
                        x,
                        width: self.sheet.px(ICON),
                        ..area
                    };
                    self.sheet.icon(place, *icon, ICON, palette.dim);
                    x += place.width + self.sheet.px(GAP);
                }
                let room = ends(&mut self.sheet, end);
                let x = self.sheet.write(before, Style::PLAIN, x, room, palette.dim);
                self.sheet.write(name, Style::PLAIN, x, room, palette.name);
                self.sheet.place(area, target);
                let name = format!("{before}{name}");
                let name = name.trim_end_matches(['\u{2026}', ' ']);
                let part = Part::new(Role::ListItem, name, area).about(about.as_ref());
                part.active(is_chosen)
            }
        }
    }

    /// One button.
    fn button(&mut self, button: &Button<'_>, area: Rect) {
        let palette = self.sheet.palette;
        let is_over = self.sheet.is_over(button.target) && button.is_enabled;
        let (ground, color) = match (button.is_main && button.is_enabled, is_over) {
            (true, _) => (palette.accent, palette.on_accent),
            (false, true) => (palette.chosen, palette.name),
            (false, false) if button.is_enabled => (palette.button, palette.name),
            (false, false) => (palette.button, palette.dim),
        };
        self.sheet.fill(area, ground, CORNER);
        self.sheet
            .write_middle(&button.text, Style::PLAIN, area, color);
        self.sheet.place(area, button.target);
        if button.is_enabled {
            self.sheet.stop(button.target, area);
        }
        self.ring(button.target, area, CORNER);
        let has_keys = self.has_keys(button.target);
        self.sheet.tell(area, || {
            let text = button.text.trim_end_matches(['\u{2026}', ' ']);
            let part = Part::new(Role::Button, text, area).enabled(button.is_enabled);
            part.focused(has_keys)
        });
    }

    /// The last row: a text at the left that leads to something else, and the buttons at
    /// the right, the main one last. The keys go from the main one to the others.
    pub(super) fn buttons(&mut self, link: Option<(Cow<'_, str>, Target)>, buttons: &[Button<'_>]) {
        self.leave(BUTTONS);
        let height = self.sheet.px(ROW);
        let area = self.next(height);
        let palette = self.sheet.palette;
        let mut right = area.x + area.width;
        let mut places = Vec::new();
        for button in buttons.iter().rev() {
            let text = self.sheet.width(&button.text, Style::PLAIN);
            let width = 2.0f32.mul_add(self.sheet.px(14.0), text).ceil();
            right -= width;
            places.push((
                button,
                Rect {
                    x: right,
                    width,
                    ..area
                },
            ));
            right -= self.sheet.px(GAP);
        }
        if let Some((text, target)) = link {
            let width = self.sheet.width(&text, Style::PLAIN).ceil();
            let own = Rect {
                width: width.min((right - area.x).max(0.0)),
                ..area
            };
            let color = palette.rail_mark;
            self.sheet.write(&text, Style::PLAIN, own.x, own, color);
            if self.sheet.is_over(target) {
                let line = Rect {
                    y: own.y + ((own.height + self.sheet.px(15.0)) / 2.0).round(),
                    height: self.sheet.thin(),
                    ..own
                };
                self.sheet.fill(line, color, 0.0);
            }
            self.sheet.place(own, target);
            self.sheet.stop(target, own);
            self.ring(target, own, 4.0);
            let has_keys = self.has_keys(target);
            self.sheet.tell(own, || {
                let text = text.trim_end_matches(['\u{2026}', ' ']);
                Part::new(Role::Button, text, own).focused(has_keys)
            });
        }
        for (button, place) in places.into_iter().rev() {
            self.button(button, place);
        }
    }

    /// Ends the dialog: the card with all of it.
    pub(super) fn end(mut self) -> Laid<'a> {
        self.leave(BELOW);
        Laid {
            sheet: self.sheet,
            card: self.card,
            list: self.list,
        }
    }
}
