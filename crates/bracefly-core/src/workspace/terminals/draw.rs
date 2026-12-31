//! How the terminals look: where the parts of their island are, and the lines
//! of the active one with the colours that its program chose.
//!
//! The lines are higher than the letters need, so that they are easy to read;
//! the signs for boxes and bars fill their cell all the same. The cells have a
//! whole number of pixels, so that every letter of a kind looks alike.
//!
//! The lines can have a colour scheme of their own. The head with the tabs stays
//! in the colours of the editor then, and the ground below it is that of the
//! scheme.

use super::{Button, Selection, Tab, Target, Unit, tones};
use crate::access::{self, Part, Role, around};
use crate::frame::{
    Color, Fill, FontMetrics, FontUse, Frame, Glyph, Layer, Mark, Quad, Rect, Viewport,
};
use crate::icons::{CellSign, Icon};
use crate::terminal::row::{Kind, Marks, Paint, Row, Style};
use crate::terminal::screen::{Emulator, Place, Screen, Shape, Tones, tone_of};
use crate::terminal::{Between, Size};
use crate::theme::readable;
use crate::theme::schemes::Scheme;
use crate::ui::Command;
use crate::unicode;
use crate::workspace::edges::Edge;
use crate::workspace::fields::contains;
use crate::workspace::lower::Lower;
use crate::workspace::overlay::icon_in;
use crate::workspace::pointer::Spot;
use crate::workspace::{Workspace, label};

/// The part of the window that the island has unless the user chose another
/// one, and how many lines of the terminal that leaves at least.
const PART: f32 = 1.0 / 3.0;
const LEAST_ROWS: f32 = 5.0;
/// What the island leaves of the text at least, in lines of the interface.
const KEPT_LINES: f32 = 3.0;
/// The widest a tab gets, in cells of the interface.
const WIDEST_TAB: f32 = 28.0;
/// How much of the ground a faint character lets through.
const FAINT: f32 = 0.35;

/// The size of a terminal for which the window has no room.
pub(super) const USUAL: Size = Size {
    columns: 80,
    rows: 24,
};

/// The cross that closes a terminal, as that of a tab.
const CLOSE: char = '\u{D7}';

/// Where the parts of the island are, in physical pixels from the corner of
/// the islands.
#[derive(Clone, Debug, Default)]
pub(super) struct Places {
    pub(super) area: Rect,
    /// The tabs, each with the name that has room on it.
    tabs: Vec<(Rect, String)>,
    pub(super) add: Rect,
    pub(super) more: Rect,
    hide: Rect,
    /// Everything below the head, and in it the cells of the terminal.
    pub(super) ground: Rect,
    pub(super) text: Rect,
    /// The width of a cell, the height of a line and the distance from its top
    /// to the baseline.
    cell: f32,
    pub(super) line: f32,
    ascent: f32,
    pub(super) size: Size,
}

impl Places {
    /// The cells that have room in `text`, at least two of them in one line.
    fn of_cells(text: Rect, viewport: &Viewport) -> Self {
        let font = &viewport.terminal;
        let (cell, line) = (font.cell_width.round().max(1.0), font.line_height.max(1.0));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the cells of a window, not below zero"
        )]
        let count = |pixels: f32, side: f32| (pixels / side).floor().max(1.0) as u16;
        let size = Size {
            columns: count(text.width, cell).max(2),
            rows: count(text.height, line),
        };
        Self {
            text: Rect {
                width: f32::from(size.columns) * cell,
                height: f32::from(size.rows) * line,
                ..text
            },
            cell,
            line,
            ascent: font.ascent,
            size,
            ..Self::default()
        }
    }

    /// What lies at the point `(x, y)` of the island.
    pub(super) fn target(&self, (x, y): (f32, f32)) -> Target {
        for (index, (area, _)) in self.tabs.iter().enumerate() {
            if contains(area, x, y) {
                let from_right = area.x + area.width - x;
                return if from_right <= area.height {
                    Target::Close(index)
                } else {
                    Target::Tab(index)
                };
            }
        }
        for (area, button) in self.buttons() {
            if contains(&area, x, y) {
                return Target::Button(button);
            }
        }
        if y < self.ground.y {
            Target::Empty
        } else {
            Target::Text
        }
    }

    const fn buttons(&self) -> [(Rect, Button); 3] {
        [
            (self.add, Button::Add),
            (self.more, Button::More),
            (self.hide, Button::Hide),
        ]
    }

    /// The column and the row of the cell at a point, or of the one next to it.
    pub(super) fn cell_at(&self, (x, y): (f32, f32)) -> (usize, usize) {
        let index = |from: f32, side: f32, count: u16| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a cell of the window, not below zero"
            )]
            let index = (from / side).floor().max(0.0) as usize;
            index.min(usize::from(count).saturating_sub(1))
        };
        (
            index(x - self.text.x, self.cell, self.size.columns),
            index(y - self.text.y, self.line, self.size.rows),
        )
    }

    /// The place in the lines at a point, when line `first` is the first one
    /// that shows. For characters it lies between two of them.
    pub(super) fn place_at(&self, at: (f32, f32), first: u64, unit: Unit) -> Place {
        let half = if unit == Unit::Character {
            self.cell / 2.0
        } else {
            0.0
        };
        let (column, row) = self.cell_at((at.0 + half, at.1));
        let is_behind = unit == Unit::Character && at.0 + half >= self.text.x + self.text.width;
        Place {
            line: first + row as u64,
            column: column + usize::from(is_behind),
        }
    }

    /// How many lines the pointer is beyond the first or the last one: below
    /// zero above the first one.
    pub(super) fn beyond(&self, (_, y): (f32, f32)) -> i64 {
        let below = y - self.text.y - self.text.height;
        let above = y - self.text.y;
        #[expect(clippy::cast_possible_truncation, reason = "a few lines")]
        let lines = |pixels: f32| (pixels / self.line) as i64;
        if above < 0.0 {
            lines(above) - 1
        } else if below > 0.0 {
            lines(below) + 1
        } else {
            0
        }
    }
}

impl Workspace {
    /// How high the island of the terminals is, in physical pixels; zero
    /// without room for it.
    fn terminal_height(&self, viewport: &Viewport) -> f32 {
        let window = viewport.area().height;
        let kept = Self::bar_height(viewport) + KEPT_LINES * viewport.interface.line_height;
        let around = head(viewport) + 2.0 * viewport.chrome.inset;
        let line = viewport.terminal.line_height.max(1.0);
        let (least, most) = (around + line, window - kept);
        if most < least {
            return 0.0;
        }
        let usual = (window * PART).max(around + LEAST_ROWS * line);
        let wished = self
            .sizes
            .chosen(Edge::Lower, viewport.scale)
            .unwrap_or(usual);
        wished.clamp(least, most).round()
    }

    /// Where the parts of the island are; `None` while it does not show.
    pub(super) fn terminal_places(&self, viewport: &Viewport) -> Option<Places> {
        let is_shown = self.shows_terminal();
        is_shown.then(|| self.places_for_terminals(viewport))?
    }

    /// The size that a terminal has once it shows.
    pub(super) fn size_for_terminals(&self, viewport: &Viewport) -> Size {
        let places = self.places_for_terminals(viewport);
        places.map_or(USUAL, |places| places.size)
    }

    /// The height of the head of what lies below the text, and where that lies:
    /// the same for the terminals and for what runs. `None` without room.
    pub(in crate::workspace) fn lower_island(&self, viewport: &Viewport) -> Option<(f32, Rect)> {
        let height = self.terminal_height(viewport);
        let (width, bottom) = (viewport.area().width, viewport.area().height);
        let left = self.beside_tree(viewport);
        let area = Rect {
            x: left,
            y: bottom - height,
            width: width - left,
            height,
        };
        (height > 0.0).then(|| (head(viewport), area))
    }

    /// Where they are once it shows; `None` without room for it. The terminal of
    /// the program that runs has no tabs, and its head is that of its panel.
    pub(super) fn places_for_terminals(&self, viewport: &Viewport) -> Option<Places> {
        let is_output = self.terminals.shows_output;
        let (head, area) = self.lower_island(viewport)?;
        let chrome = viewport.chrome;
        let font = &viewport.interface;
        let inset = chrome.inset.max((4.0 * viewport.scale).round());
        // The buttons are as high as the tabs, and as wide.
        let side = (head - inset).round();
        let top = area.y + ((head - side) / 2.0).round();
        let button = |x: f32| Rect {
            x,
            y: top,
            width: side,
            height: side,
        };
        let hide = button(area.x + area.width - inset - side);
        let start = area.x + inset;
        // The tabs share what the three buttons leave.
        let room = (hide.x - inset - 2.0 * side - start).max(0.0);
        #[expect(clippy::cast_precision_loss, reason = "a few tabs")]
        let most = room / self.terminals.tabs.len().max(1) as f32;
        let cell = font.cell_width;
        let mut x = start;
        let tab = |tab: &Tab| {
            let beside = cell + side;
            let name = label::width(font, &tab.name).min(WIDEST_TAB) * cell;
            let width = (name + beside).ceil().min(most.floor());
            let fits = ((width - beside) / cell).max(0.0);
            let name = label::fitted(font, &tab.name, fits).into_owned();
            let area = Rect { width, ..button(x) };
            x += width + (chrome.gap / 4.0).round();
            (area, name)
        };
        let shells: &[Tab] = if is_output { &[] } else { &self.terminals.tabs };
        let tabs: Vec<_> = shells.iter().map(tab).collect();
        let (add, more) = if is_output {
            (Rect::default(), Rect::default())
        } else {
            (button(x), button(x + side))
        };
        let ground = Rect {
            y: area.y + head,
            height: area.height - head,
            ..area
        };
        // On a ground of its own the first line needs some room above it.
        let is_same = self.scheme(viewport).ground == viewport.palette().background;
        let above = if is_same { 0.0 } else { inset };
        let text = Rect {
            x: ground.x + 2.0 * inset,
            y: ground.y + above,
            width: ground.width - 4.0 * inset,
            height: ground.height - above - inset,
        };
        Some(Places {
            area,
            tabs,
            add,
            more,
            hide,
            ground,
            ..Places::of_cells(text, viewport)
        })
    }

    /// Where the island lies; `None` while it does not show.
    pub(in crate::workspace) fn terminal_area(&self, viewport: &Viewport) -> Option<Rect> {
        self.terminal_places(viewport).map(|places| places.area)
    }

    /// Whether the pointer is over the lines of the terminal.
    pub(in crate::workspace) fn is_over_terminal_text(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> bool {
        self.terminal_places(viewport).is_some_and(|places| {
            contains(&places.area, x, y) && places.target((x, y)) == Target::Text
        })
    }

    /// What at the point `(x, y)` of the island shows that the pointer is there.
    pub(in crate::workspace) fn terminal_spot_at(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> Option<Spot> {
        let places = self.terminal_places(viewport)?;
        if !contains(&places.area, x, y) {
            return None;
        }
        match places.target((x, y)) {
            Target::Tab(index) | Target::Close(index) => Some(Spot::Terminal(index)),
            Target::Button(button) => Some(Spot::TerminalButton(button)),
            Target::Text | Target::Empty => None,
        }
    }

    /// Draws the island into `frame`, whose places count from the edge of the
    /// tree. The terminal gets the size that it has now.
    pub(in crate::workspace) fn draw_terminal(&mut self, viewport: &Viewport, frame: &mut Frame) {
        let Some(places) = self.terminal_places(viewport) else {
            return;
        };
        let left = self.beside_tree(viewport);
        if !self.terminals.shows_output {
            self.draw_terminal_head(viewport, &places, left, frame);
        }
        let has_keys = self.is_in_terminal();
        let has_focus = has_keys && self.has_focus;
        let scheme = self.scheme(viewport);
        let Some(tab) = self.terminals.active_mut() else {
            return;
        };
        tab.resize(places.size);
        let number = tab.number;
        let mut lines = Lines::new(viewport, &places, scheme, left);
        if scheme.ground != viewport.palette().background {
            let ground = lines.plain.clip.unwrap_or_default();
            lines.plain.quads.push(Quad::new(ground, scheme.ground));
        }
        tab.draw(&mut lines, has_focus);
        // While it has the keys, the system shows its own windows for the input
        // beside its cursor, and otherwise never.
        if has_keys {
            frame.caret = lines.plain.caret;
        } else {
            lines.plain.caret = None;
        }
        let composed = self.composition.as_ref().filter(|_| has_keys);
        let over = composed.zip(lines.plain.caret).map(|(composed, caret)| {
            let area = lines.plain.clip.unwrap_or_default();
            let mut over = Layer {
                font: FontUse::TERMINAL,
                clip: lines.plain.clip,
                caret: Some(caret),
                ..Layer::default()
            };
            let font = FontMetrics {
                cell_width: places.cell,
                ..viewport.terminal
            };
            // Its letters and lines are those that fit on this ground.
            let viewport = Viewport {
                appearance: scheme.appearance(),
                ..*viewport
            };
            composed.put_over(&mut over, area, scheme.ground, &font, &viewport);
            over
        });
        if let Some(told) = lines.told.take() {
            let area = lines.plain.clip.unwrap_or_default();
            let part = told.into_part(self.word("Terminal", "Terminal"), area, has_keys);
            frame.parts.push(part.keyed(("terminal", number)));
        }
        frame.layers.push(lines.plain);
        if !lines.strong.glyphs.is_empty() {
            frame.layers.push(lines.strong);
        }
        if let Some(over) = over {
            frame.caret = over.caret;
            frame.layers.push(over);
        }
    }

    fn draw_terminal_head(
        &self,
        viewport: &Viewport,
        places: &Places,
        left: f32,
        frame: &mut Frame,
    ) {
        let (palette, font) = (viewport.palette(), viewport.interface);
        let chrome = viewport.chrome;
        let moved = |area: &Rect| Rect {
            x: area.x - left,
            ..*area
        };
        let has_keys = self.is_in(Lower::Terminals);
        if viewport.describes {
            let areas = places.tabs.iter().map(|(area, _)| *area);
            if let Some(area) = areas.reduce(around) {
                let tabs = places.tabs.iter().enumerate().map(|(index, (area, name))| {
                    let area = moved(area);
                    let cross = Rect {
                        x: area.x + area.width - area.height,
                        width: area.height,
                        ..area
                    };
                    let close = Part::new(Role::Button, self.word("Close", "Schließen"), cross);
                    let close = close.unnamed("");
                    let own = Part::new(Role::Tab, name.as_str(), area).keyed(index);
                    let own = own.placed(index, places.tabs.len()).with([close]);
                    own.selected(index == self.terminals.active)
                });
                let name = self.word("Terminals", "Terminals");
                let list = Part::new(Role::TabList, name, moved(&area)).with(tabs);
                frame.parts.push(list.keyed("terminals"));
            }
            for (area, button) in places.buttons() {
                let (english, german, keys) = match button {
                    Button::Add => (
                        "New Terminal",
                        "Neues Terminal",
                        self.keys_of(Command::NewTerminal),
                    ),
                    Button::More => ("Select Shell", "Shell auswählen", ""),
                    Button::Hide => ("Hide", "Ausblenden", self.keys_of(Command::ToggleTerminal)),
                };
                let own = Part::new(Role::Button, self.word(english, german), moved(&area));
                frame.parts.push(own.unnamed(keys));
            }
        }
        for (index, (area, name)) in places.tabs.iter().enumerate() {
            let area = moved(area);
            let is_active = index == self.terminals.active;
            let ground = if is_active {
                Some(palette.tab)
            } else {
                let is_under_pointer = self.pointer.is_on(Spot::Terminal(index));
                is_under_pointer.then_some(palette.hover)
            };
            if let Some(color) = ground {
                frame.quads.push(Quad::round(area, color, chrome.corner));
            }
            let baseline = label::baseline_in(&font, area.y, area.height);
            let color = match (is_active, has_keys) {
                (true, true) => palette.name,
                _ => palette.secondary,
            };
            let start = area.x + font.cell_width;
            let glyphs = &mut frame.glyphs;
            label::put(
                glyphs,
                &viewport.interface,
                name,
                start,
                baseline,
                color,
                f32::MAX,
            );
            let cross = label::width(&font, "\u{D7}") * font.cell_width;
            glyphs.push(Glyph {
                character: CLOSE,
                x: area.x + area.width - (area.height + cross) / 2.0,
                baseline,
                color: palette.dim,
            });
        }
        for (area, button) in places.buttons() {
            let area = moved(&area);
            if self.pointer.is_on(Spot::TerminalButton(button)) {
                let ground = Quad::round(area, palette.hover, chrome.corner);
                frame.quads.push(ground);
            }
            let size = (area.width * 0.62).round();
            let icon = match button {
                Button::Add => Icon::Add,
                Button::More => Icon::More,
                Button::Hide => Icon::Hide,
            };
            let mark = icon_in(&area, icon, size, palette.secondary);
            frame.icons.push(mark);
        }
    }
}

/// The height of the head with the tabs.
fn head(viewport: &Viewport) -> f32 {
    let line = viewport.interface.line_height;
    viewport.chrome.head.max((line * 1.75).round())
}

/// `front` with a part of `back` in it.
fn mixed(front: Color, back: Color, part: f32) -> Color {
    let channel = |one: u8, other: u8| {
        let value = f32::from(one) * (1.0 - part) + f32::from(other) * part;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between two channels"
        )]
        let value = value.round() as u8;
        value
    };
    Color::rgb(
        channel(front.r, back.r),
        channel(front.g, back.g),
        channel(front.b, back.b),
    )
}

/// The colours of a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Colors {
    /// That of its characters, which can be read on the ground.
    front: Color,
    /// The same as the program chose it, for signs that are pictures.
    raw: Color,
    /// That of the ground; `None` for that of the island.
    back: Option<Color>,
}

/// What the lines of a terminal are drawn into.
struct Lines<'a> {
    places: &'a Places,
    scheme: Scheme,
    tones: Tones,
    /// The left edge of the first cell, from the edge of the tree on.
    left: f32,
    scale: f32,
    /// The bold characters, and everything else.
    strong: Layer,
    plain: Layer,
    /// What they say, while somebody wants to know.
    told: Option<Told>,
}

impl<'a> Lines<'a> {
    fn new(viewport: &Viewport, places: &'a Places, scheme: Scheme, left: f32) -> Self {
        // A wide letter at the end of a line may reach beyond its cells.
        let clip = Rect {
            x: places.ground.x - left,
            ..places.ground
        };
        let layer = |font: FontUse| Layer {
            font,
            clip: Some(clip),
            ..Layer::default()
        };
        Self {
            places,
            scheme,
            tones: tones(&scheme),
            left: places.text.x - left,
            scale: viewport.scale,
            strong: layer(FontUse::STRONG),
            plain: layer(FontUse::TERMINAL),
            told: viewport.describes.then(Told::default),
        }
    }

    fn color(&self, paint: Paint) -> Option<Color> {
        match paint {
            Paint::Usual => None,
            Paint::Numbered(number @ 0..=15) => Some(self.scheme.numbered[usize::from(number)]),
            Paint::Numbered(number) => {
                let [red, green, blue] = tone_of(&self.tones, number);
                Some(Color::rgb(red, green, blue))
            }
            Paint::Mixed(red, green, blue) => Some(Color::rgb(red, green, blue)),
        }
    }

    /// The colours of a cell with `style`, in a screen that `is_reversed` as a
    /// whole or not, selected or not.
    fn colors(&self, style: Style, is_reversed: bool, is_selected: bool) -> Colors {
        let ground = self.scheme.ground;
        let mut front = self.color(style.front).unwrap_or(self.scheme.text);
        let mut back = self.color(style.back);
        if style.marks.has(Marks::REVERSED) != is_reversed {
            let was = back.unwrap_or(ground);
            back = Some(front);
            front = was;
        }
        if is_selected {
            back = Some(self.scheme.selection);
        }
        let below = back.unwrap_or(ground);
        if style.marks.has(Marks::FAINT) {
            front = mixed(front, below, FAINT);
        }
        let is_hidden = style.marks.has(Marks::HIDDEN);
        Colors {
            front: if is_hidden {
                below
            } else {
                readable(front, below)
            },
            raw: if is_hidden { below } else { front },
            back,
        }
    }

    /// The rectangle of `cells` cells from `column` on in line `row` of those
    /// that show.
    fn area(&self, row: usize, column: usize, cells: usize) -> Rect {
        #[expect(clippy::cast_precision_loss, reason = "the cells of a window")]
        let [row, column, cells] = [row, column, cells].map(|count| count as f32);
        Rect {
            x: self.left + column * self.places.cell,
            y: self.places.text.y + row * self.places.line,
            width: cells * self.places.cell,
            height: self.places.line,
        }
    }

    /// Draws the characters of the cell `column` of `line`, which shows as line
    /// `row`, in `colors`.
    fn character(&mut self, line: &Row, column: usize, row: usize, colors: Colors) {
        let cell = line.cells()[column];
        let cells = if cell.kind == Kind::Wide { 2 } else { 1 };
        let area = self.area(row, column, cells);
        let thick = self.scale.round().max(1.0);
        let marks = cell.style.marks;
        let mut rule = |y: f32| {
            let rect = Rect {
                y: area.y + y.round(),
                height: thick,
                ..area
            };
            self.plain.quads.push(Quad::new(rect, colors.front));
        };
        if marks.has(Marks::UNDERLINED) {
            rule(self.places.ascent + 2.0 * thick);
        }
        if marks.has(Marks::STRUCK) {
            rule(self.places.ascent * 0.7);
        }
        if let Some(sign) = CellSign::new(cell.character, area.width, area.height) {
            self.plain.icons.push(Mark {
                icon: Icon::Cell(sign),
                x: area.x,
                y: area.y,
                size: 0.0,
                color: colors.raw,
            });
            return;
        }
        let layer = if marks.has(Marks::BOLD) {
            &mut self.strong
        } else {
            &mut self.plain
        };
        let mut characters = line.text(column);
        if let Some(first) = characters.next().filter(|first| *first != ' ') {
            let glyph = |character: char| Glyph {
                character,
                x: area.x,
                baseline: area.y + self.places.ascent,
                color: colors.front,
            };
            glyph(first).add_to(&mut layer.glyphs, !unicode::is_mark(first));
            for mark in characters {
                glyph(mark).add_to(&mut layer.glyphs, false);
            }
        }
    }
}

impl Tab {
    /// Draws the lines that show and the cursor into `lines`.
    fn draw(&self, lines: &mut Lines<'_>, has_focus: bool) {
        self.terminal.begin_frame();
        let mut emulator = self.terminal.look();
        emulator.screen.set_tones(lines.tones);
        let screen = &emulator.screen;
        // What it was scrolled to can be gone by now.
        let first = self.first(screen);
        let selection = self.selection.filter(|selection| !selection.is_empty());
        draw_screen(lines, screen, first, selection, has_focus);
    }
}

/// Draws the lines of `screen` from the one with the number `first` on, with what is
/// selected and with the cursor.
fn draw_screen(
    lines: &mut Lines<'_>,
    screen: &Screen,
    first: u64,
    selection: Option<Selection>,
    has_focus: bool,
) {
    let is_reversed = screen.modes().is_reversed;
    let cursor = screen.cursor();
    if is_reversed {
        let area = lines.plain.clip.unwrap_or_default();
        lines.plain.quads.push(Quad::new(area, lines.scheme.text));
    }
    for row in 0..usize::from(lines.places.size.rows) {
        let number = first + row as u64;
        let Some(line) = screen.line(number) else {
            break;
        };
        let own = cursor.filter(|(place, _)| place.line == number);
        let own = own.map(|(place, shape)| (place.column, shape));
        draw_line(
            lines,
            &line,
            row,
            (number, selection),
            is_reversed,
            own,
            has_focus,
        );
        let area = lines.area(row, 0, usize::from(lines.places.size.columns));
        let cell = lines.places.cell;
        if let Some(told) = &mut lines.told {
            told.add(&line, own.map(|(column, _)| column), area, cell);
        }
    }
    if let Some(told) = &mut lines.told {
        told.first = Some(first);
    }
}

/// How a terminal shows in `area` what a program writes with `text`, in the colours of
/// `scheme`: the page of the settings has such lines.
pub(in crate::workspace) fn shown(
    text: &str,
    area: Rect,
    scheme: Scheme,
    viewport: &Viewport,
) -> [Layer; 2] {
    let places = Places {
        ground: area,
        ..Places::of_cells(area, viewport)
    };
    let mut emulator = Emulator::new(places.size, tones(&scheme), Between::default());
    // Nobody types into it, so it has no cursor.
    emulator.feed(b"\x1B[?25l");
    emulator.feed(text.as_bytes());
    let viewport = Viewport {
        describes: false,
        ..*viewport
    };
    let mut lines = Lines::new(&viewport, &places, scheme, 0.0);
    let screen = &emulator.screen;
    draw_screen(&mut lines, screen, screen.top(), None, false);
    [lines.plain, lines.strong]
}

/// The lines that show, for whoever reads them aloud.
#[derive(Debug, Default)]
struct Told {
    text: String,
    rows: Vec<access::Row>,
    cursor: Option<usize>,
    first: Option<u64>,
}

impl Told {
    /// Adds `line`, which begins at the left upper corner of `area` and in which the cursor
    /// stands in the cell `cursor`.
    fn add(&mut self, line: &Row, cursor: Option<usize>, area: Rect, cell: f32) {
        if !self.rows.is_empty() {
            self.text.push('\n');
            self.rows
                .iter_mut()
                .last()
                .into_iter()
                .for_each(|row| row.end += 1);
        }
        let start = self.text.len();
        #[expect(clippy::cast_precision_loss, reason = "the cells of a window")]
        let left = |column: usize| area.x + column as f32 * cell;
        // The blanks behind the last letter say nothing, but the cursor can stand in them.
        let length = line.text_length().max(cursor.unwrap_or(0));
        let mut stops = Vec::new();
        for column in 0..length {
            let own = line.cells().get(column);
            if cursor == Some(column) {
                // The second half of a wide character is that character as well.
                let is_half = own.is_some_and(|own| own.kind == Kind::Rest);
                let begin = stops.last().filter(|_| is_half).map(|(at, _)| *at);
                self.cursor = Some(begin.unwrap_or(self.text.len()));
            }
            let Some(own) = own else {
                stops.push((self.text.len(), left(column)));
                self.text.push(' ');
                continue;
            };
            if own.style.marks.has(Marks::HIDDEN) {
                stops.push((self.text.len(), left(column)));
                self.text.push(' ');
            } else if !matches!(own.kind, Kind::Rest | Kind::Gap) {
                stops.push((self.text.len(), left(column)));
                self.text.extend(line.text(column));
            }
        }
        if cursor.is_some_and(|column| column >= length) {
            self.cursor = Some(self.text.len());
        }
        stops.push((self.text.len(), left(length)));
        self.rows.push(access::Row {
            bytes: start..self.text.len(),
            end: self.text.len(),
            rect: area,
            stops,
        });
    }

    /// The part `name` of the window, which lies in `area`.
    fn into_part(self, name: String, area: Rect, has_keys: bool) -> Part {
        let mut part = Part::new(Role::Field, name, area).focused(has_keys);
        let text = access::Text {
            content: crate::rope::Rope::from(self.text),
            selected: self.cursor.map(|at| (at, at)).into_iter().collect(),
            rows: self.rows,
            has_lines: true,
            is_fixed: false,
            first: self.first,
        };
        part.text = Some(Box::new(text));
        part
    }
}

/// Draws `line`, which shows as line `row` and has the number `number`, with
/// what is selected of it and with the cursor, if that stands in it.
fn draw_line(
    lines: &mut Lines<'_>,
    line: &Row,
    row: usize,
    (number, selection): (u64, Option<Selection>),
    is_reversed: bool,
    cursor: Option<(usize, Shape)>,
    has_focus: bool,
) {
    let is_selected = |column: usize| {
        let place = Place {
            line: number,
            column,
        };
        selection.is_some_and(|Selection { all, .. }| all.0 <= place && place < all.1)
    };
    let columns = usize::from(lines.places.size.columns);
    let count = line.cells().len().min(columns);
    // The colours of the last cell, which most cells share with it.
    let mut known: Option<((Style, bool), Colors)> = None;
    // The ground that several cells have together, and where it begins.
    let mut ground: Option<(Color, usize)> = None;
    let end_ground = |lines: &mut Lines<'_>, ground: &mut Option<(Color, usize)>, to: usize| {
        if let Some((color, from)) = ground.take() {
            let area = lines.area(row, from, to - from);
            lines.plain.quads.push(Quad::new(area, color));
        }
    };
    for column in 0..count {
        let cell = line.cells()[column];
        let look = (cell.style, is_selected(column));
        let colors = match known {
            Some((same, colors)) if same == look => colors,
            _ => {
                let colors = lines.colors(look.0, is_reversed, look.1);
                known = Some((look, colors));
                colors
            }
        };
        if ground.map(|(color, _)| color) != colors.back {
            end_ground(lines, &mut ground, column);
            ground = colors.back.map(|color| (color, column));
        }
    }
    end_ground(lines, &mut ground, count);
    known = None;
    for column in 0..count {
        let cell = line.cells()[column];
        if matches!(cell.kind, Kind::Rest | Kind::Gap) {
            continue;
        }
        let look = (cell.style, is_selected(column));
        let mut colors = match known {
            Some((same, colors)) if same == look => colors,
            _ => {
                let colors = lines.colors(look.0, is_reversed, look.1);
                known = Some((look, colors));
                colors
            }
        };
        // A block takes the place of the ground, and its character shows on it.
        let is_block = |shape: Shape| shape == Shape::Block && has_focus;
        if cursor.is_some_and(|(own, shape)| own == column && is_block(shape)) {
            colors.front = readable(lines.scheme.ground, lines.scheme.cursor);
            colors.raw = colors.front;
            draw_cursor(lines, row, (column, Shape::Block), cell.kind, has_focus);
        }
        let is_blank = cell.character == ' ' && cell.style.marks == Marks::default();
        if !is_blank {
            lines.character(line, column, row, colors);
        }
    }
    if let Some((column, shape)) = cursor {
        let kind = line
            .cells()
            .get(column)
            .map_or(Kind::Narrow, |cell| cell.kind);
        if shape != Shape::Block || !has_focus {
            draw_cursor(lines, row, (column, shape), kind, has_focus);
        }
        let area = lines.area(row, column, 1);
        lines.plain.caret = Some(area.into());
    }
}

/// Draws the cursor in the cell `column` of line `row`: with the keys in the
/// shape that the program chose or as the line of the editor's own, and without
/// them as the edge of the cell.
fn draw_cursor(
    lines: &mut Lines<'_>,
    row: usize,
    (column, shape): (usize, Shape),
    kind: Kind,
    has_focus: bool,
) {
    let area = lines.area(row, column, if kind == Kind::Wide { 2 } else { 1 });
    let thick = (2.0 * lines.scale).round().max(1.0);
    let color = lines.scheme.cursor;
    let quad = if has_focus {
        let rect = match shape {
            Shape::Block => area,
            Shape::Underline => Rect {
                y: area.y + area.height - thick,
                height: thick,
                ..area
            },
            Shape::Usual | Shape::Bar => Rect {
                width: thick,
                ..area
            },
        };
        Quad::new(rect, color)
    } else {
        let line = lines.scale.round().max(1.0);
        let dim = lines.scheme.appearance().palette().dim;
        Quad::new(area, dim).filled(Fill::Edge(line))
    };
    lines.plain.quads.push(quad);
}
