//! The mouse over a terminal: the wheel, what a press selects and a drag goes on with,
//! and what a program that wants the mouse is told of it.

use super::super::Workspace;
use super::super::bars::Part;
use super::super::menus::in_window;
use super::draw::Places;
use crate::frame::Viewport;
use crate::terminal::screen::{MouseUse, Place, Screen};
use crate::terminal::{self, Mouse};
use crate::ui::{Key, Modifiers, Platform, Wheel, WheelUnit};
use std::time::{Duration, Instant};

use super::{Button, Held, PACE, Selection, Target, Unit};
/// Whether `character` ends a word that a double click selects. A path and an
/// address are one word each.
fn is_between(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '\'' | '"' | '`' | ',' | ';' | '|'
        )
        || ('\u{2500}'..='\u{259F}').contains(&character)
        || ('\u{2018}'..='\u{201F}').contains(&character)
}

/// What a press at `place` selects by `unit`.
pub(super) fn around(screen: &Screen, place: Place, unit: Unit) -> (Place, Place) {
    let at = |column: usize| Place { column, ..place };
    let Some(row) = screen.line(place.line) else {
        return (place, place);
    };
    let cells = row.cells();
    match unit {
        Unit::Character => (place, place),
        Unit::Line => (at(0), at(cells.len())),
        // A line of the past is as long as its text.
        Unit::Word if cells.is_empty() => (at(0), at(0)),
        Unit::Word => {
            let is_word = |column: &usize| !is_between(cells[*column].character);
            let column = place.column.min(cells.len() - 1);
            if !is_word(&column) {
                return (at(column), at((column + 1).min(cells.len())));
            }
            let start = (0..column).rev().take_while(is_word).last();
            let end = (column..cells.len()).take_while(is_word).last();
            (at(start.unwrap_or(column)), at(end.unwrap_or(column) + 1))
        }
    }
}

/// `selection` from its first part up to `place`.
fn extended(screen: &Screen, selection: Selection, place: Place) -> Selection {
    let (start, end) = around(screen, place, selection.unit);
    let (first, last) = selection.first;
    Selection {
        all: (first.min(start), last.max(end)),
        ..selection
    }
}

impl Workspace {
    /// The wheel over the island: it goes to a program that asks for it, sends
    /// the arrows to another one that fills the screen, and scrolls otherwise.
    pub(super) fn scroll_terminal(
        &mut self,
        wheel: &Wheel,
        at: (f32, f32),
        places: &Places,
    ) -> bool {
        let rows = usize::from(places.size.rows);
        let cell = places.cell_at(at);
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let (modes, is_second) = {
            let emulator = tab.terminal.look();
            (*emulator.screen.modes(), emulator.screen.is_second())
        };
        let by_program = modes.mouse > MouseUse::None;
        let turned = match wheel.unit {
            // A program counts the notches and not the lines.
            WheelUnit::Notches(_) if by_program => wheel.down,
            _ => wheel.rows(rows, places.line),
        };
        // What is left of a turn counts for the next one the same way.
        let sum = if tab.rest * turned < 0.0 {
            turned
        } else {
            tab.rest + turned
        };
        #[expect(clippy::cast_possible_truncation, reason = "a few lines")]
        let whole = sum.trunc() as i64;
        tab.rest = sum.fract();
        if whole == 0 {
            return false;
        }
        let up = whole < 0;
        let times = usize::try_from(whole.unsigned_abs()).unwrap_or(1);
        if by_program {
            let turn = Mouse::Wheel { up };
            let sent = terminal::mouse(turn, cell, Modifiers::default(), &modes);
            if let Some(sent) = sent {
                tab.terminal.send(sent.repeat(times));
            }
            return false;
        }
        if is_second {
            let key = if up { Key::Up } else { Key::Down };
            let sent = terminal::key(key, Modifiers::default(), &modes);
            if let Some(sent) = sent.filter(|_| modes.wheel_is_arrows) {
                tab.terminal.send(sent.repeat(times));
            }
            return false;
        }
        tab.scroll(whole, rows)
    }

    /// The main button goes up, wherever the pointer is: a program that knows
    /// that it was down learns of it, and what it selected is copied where the
    /// settings ask for that.
    pub(in crate::workspace) fn release_in_terminal(
        &mut self,
        at: (f32, f32),
        modifiers: Modifiers,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        match self.terminals.held.take() {
            Some(Held::Program(last)) => {
                let places = self.terminal_places(viewport);
                let cell = places.map_or(last, |places| places.cell_at(at));
                self.tell_program(Mouse::Release(0), cell, modifiers);
            }
            Some(Held::Selection(..)) if self.settings().copies_selection() => {
                self.copy_selected(platform);
            }
            _ => {}
        }
    }

    /// The main button goes down at the point `at` of the island.
    pub(super) fn press_in_island(
        &mut self,
        clicks: u32,
        at: (f32, f32),
        modifiers: Modifiers,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(places) = self.terminal_places(viewport) else {
            return false;
        };
        let target = places.target(at);
        // The second press of a double click would do it to the next one.
        if clicks > 1 && matches!(target, Target::Close(_) | Target::Button(_)) {
            return false;
        }
        match target {
            Target::Close(index) => return self.close_terminal(index, platform),
            Target::Tab(index) => return self.show_terminal(index),
            Target::Button(Button::Hide) => return self.hide_lower(),
            Target::Button(Button::Add) => {
                return self.start_terminal(None, None, viewport, platform);
            }
            Target::Button(Button::More) => {
                let entries = self.shell_entries(platform);
                let below = (places.more.x, places.more.y + places.more.height);
                platform.show_context_menu(&entries, in_window(below, viewport));
                return true;
            }
            Target::Empty => return self.enter_terminal(),
            Target::Text => {}
        }
        self.enter_terminal();
        let cell = places.cell_at(at);
        // Shift selects also where a program asks for the mouse.
        if !modifiers.shift && self.tell_program(Mouse::Press(0), cell, modifiers) {
            self.terminals.held = Some(Held::Program(cell));
            return true;
        }
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let unit = match clicks {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let selection = {
            let emulator = tab.terminal.look();
            let screen = &emulator.screen;
            let first = tab.first(screen);
            let known = tab
                .selection_on(screen)
                .filter(|_| modifiers.shift && unit == Unit::Character);
            let place = places.place_at(at, first, unit);
            let own = known.map_or_else(|| around(screen, place, unit), |known| known.first);
            let start = Selection {
                first: own,
                all: own,
                unit: known.map_or(unit, |known| known.unit),
            };
            extended(screen, start, place)
        };
        tab.selection = Some(selection);
        self.terminals.held = Some(Held::Selection(at, None));
        true
    }

    pub(super) fn drag_in_terminal(
        &mut self,
        held: Held,
        at: (f32, f32),
        modifiers: Modifiers,
        places: &Places,
    ) -> bool {
        match held {
            Held::Program(last) => {
                let cell = places.cell_at(at);
                if cell != last {
                    self.terminals.held = Some(Held::Program(cell));
                    self.tell_program(Mouse::Move(Some(0)), cell, modifiers);
                }
                false
            }
            Held::Selection(_, due) => {
                let is_beyond = places.beyond(at) != 0;
                let due = is_beyond.then(|| due.unwrap_or_else(|| Instant::now() + PACE));
                self.terminals.held = Some(Held::Selection(at, due));
                self.extend_to(at, places)
            }
        }
    }

    /// Selects up to the point `at`; returns whether that changed anything.
    fn extend_to(&mut self, at: (f32, f32), places: &Places) -> bool {
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let (before, after) = {
            let emulator = tab.terminal.look();
            let screen = &emulator.screen;
            let Some(before) = tab.selection_on(screen) else {
                return false;
            };
            let place = places.place_at(at, tab.first(screen), before.unit);
            (before, extended(screen, before, place))
        };
        tab.selection = Some(after);
        after != before
    }

    /// Goes on with a selection that is held beyond an edge, when it is time.
    pub(in crate::workspace) fn drag_terminal_on(
        &mut self,
        now: Instant,
        viewport: &Viewport,
    ) -> bool {
        let Some(Held::Selection(at, Some(due))) = self.terminals.held else {
            return false;
        };
        let Some(places) = self.terminal_places(viewport).filter(|_| due <= now) else {
            return false;
        };
        self.terminals.held = Some(Held::Selection(at, Some(now + PACE)));
        let rows = usize::from(places.size.rows);
        let lines = places.beyond(at);
        let scrolled = self
            .terminals
            .active_mut()
            .is_some_and(|tab| tab.scroll(lines, rows));
        self.extend_to(at, &places) | scrolled
    }

    /// How long it takes from `now` until such a selection goes on, or until a frame that is
    /// not whole shows all the same.
    pub(in crate::workspace) fn terminal_wait(&self, now: Instant) -> Option<Duration> {
        let drag = match self.terminals.held {
            Some(Held::Selection(_, due)) => due,
            _ => None,
        };
        let due = drag.into_iter().chain(self.terminals.waits_until).min();
        due.map(|due| due.saturating_duration_since(now))
    }

    /// Tells the program in the active terminal what the mouse did over `cell`;
    /// returns whether it wants to know.
    fn tell_program(&self, what: Mouse, cell: (usize, usize), modifiers: Modifiers) -> bool {
        let Some(tab) = self.terminals.active() else {
            return false;
        };
        let modes = *tab.terminal.look().screen.modes();
        let sent = terminal::mouse(what, cell, modifiers, &modes);
        let wants = sent.is_some();
        tab.terminal.send(sent.unwrap_or_default());
        wants
    }

    /// Tells the program that the pointer moved over its lines without a
    /// button, if it asked for that.
    pub(in crate::workspace) fn tell_moved(&self, viewport: &Viewport) {
        let (Some((x, y)), Some(tab)) = (self.pointer.at, self.terminals.active()) else {
            return;
        };
        let wants = tab.terminal.look().screen.modes().mouse == MouseUse::Moves;
        if wants
            && self.part_at(x, y, viewport) == Some(Part::Lower)
            && let Some(places) = self.terminal_places(viewport)
            && places.target((x, y)) == Target::Text
        {
            let cell = places.cell_at((x, y));
            self.tell_program(Mouse::Move(None), cell, Modifiers::default());
        }
    }
}
