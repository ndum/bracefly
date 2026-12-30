//! The dialogs over the window: a card with a title, fields with their names, messages
//! beside the field that they are about, and one main button. What lies behind it
//! waits: the dialog takes the keys and the mouse, but for the title bar.
//!
//! Tab goes through the fields and the buttons, Enter presses the main button or the one
//! that has the keys, and Escape gives the dialog up. A command that is not one of a text
//! field closes it and runs as usual, as with the box at the top.
//!
//! What each dialog has and does is in a module of its own; what they are made of is in
//! [`form`], and the lists that some of them have in [`list`].

mod clone;
mod create;
mod form;
mod list;
mod sign_in;

use super::bars;
use super::fields::{Edited, edit_line};
use super::input::Input;
use super::overlay::draw_box;
use super::pointer::Spot;
use super::repository::accounts::{Note, Server};
use super::search::edits_text;
use super::{Workspace, origin};
use crate::access::{Part, Role, Span};
use crate::chronicle::seconds_now;
use crate::frame::{Frame, Layer, Quad, Rect, Viewport};
use crate::git::hosts::Service;
use crate::git::service::Visibility;
use crate::scroll::Extent;
use crate::ui::{Command, Event, Key, MouseAction, Platform, PointerShape};
use clone::CloneDialog;
use create::Create;
use form::{Focus, Form, Laid, row_height};
use list::{List, Row, ago};
use sign_in::SignIn;
pub(super) use sign_in::Why;

/// The width of a dialog, and that of one with paths, in pixels of the measures of a page.
const WIDTH: f32 = 520.0;
const WIDE: f32 = 600.0;
/// How far below the top of the window a dialog begins, and the least room around it.
const TOP: f32 = 64.0;
const LEAST: f32 = 8.0;
/// How many rows a list shows, one that opens in the place of a value, and any in a low
/// window at least.
const ROWS: usize = 9;
const VALUES: usize = 5;
const FEW: usize = 3;

/// A part of a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// The card itself, on which a press does nothing.
    Card,
    /// The main button, the one that gives up, and the text at the left of them.
    Main,
    Cancel,
    Link,
    /// Which of the two services runs at the server, its address, the token, the button
    /// that leads to one, and the tick that allows a connection without encryption.
    Service(Service),
    Server,
    Token,
    MakeToken,
    Plain,
    /// What finds something in a list, and the row of that with this number.
    Find,
    Row(usize),
    /// The folder of a clone, and the button that changes it.
    Folder,
    Change,
    /// Of a new repository: its server and its owner, whose lists open here, its name, who
    /// can see it, and the address of one that exists already.
    At,
    Owner,
    Name,
    Visible(Visibility),
    Address,
}

/// Which dialog is open, with what it knows.
#[derive(Debug)]
pub(super) enum Kind {
    SignIn(Box<SignIn>),
    Clone(Box<CloneDialog>),
    Create(Box<Create>),
}

/// The open dialog.
#[derive(Debug)]
pub(super) struct Dialog {
    pub(super) kind: Kind,
    focus: Focus,
}

impl Dialog {
    /// The dialog `kind`, whose part `at` has the keys.
    pub(super) const fn new(kind: Kind, at: Target) -> Self {
        Self {
            kind,
            focus: Focus { at, by_keys: true },
        }
    }

    /// Gives the keys to `at`.
    pub(super) const fn go_to(&mut self, at: Target) {
        self.focus = Focus { at, by_keys: true };
    }

    /// The field `target`, if it is one.
    fn field_at(&self, target: Target) -> Option<&Input> {
        match &self.kind {
            Kind::SignIn(own) => own.field(target),
            Kind::Clone(own) => own.field(target),
            Kind::Create(own) => own.field(target),
        }
    }

    /// The field that has the keys.
    pub(super) fn field_mut(&mut self) -> Option<&mut Input> {
        let at = self.focus.at;
        match &mut self.kind {
            Kind::SignIn(own) => own.field_mut(at),
            Kind::Clone(own) => own.field_mut(at),
            Kind::Create(own) => own.field_mut(at),
        }
    }

    /// The list that is open in it.
    fn list(&self) -> Option<&List> {
        match &self.kind {
            Kind::SignIn(_) => None,
            Kind::Clone(own) => Some(&own.list),
            Kind::Create(own) => own.list(),
        }
    }

    fn list_mut(&mut self) -> Option<&mut List> {
        match &mut self.kind {
            Kind::SignIn(_) => None,
            Kind::Clone(own) => Some(&mut own.list),
            Kind::Create(own) => own.list_mut(),
        }
    }

    /// The list, while the field above it has the keys.
    fn list_with_keys(&mut self) -> Option<&mut List> {
        let has_keys = self.focus.at == Target::Find;
        self.list_mut().filter(|_| has_keys)
    }

    /// Whether nobody beside the user may read the field that has the keys.
    fn is_secret(&self) -> bool {
        self.focus.at == Target::Token
    }

    /// Selects `span` of what the field with the keys shows.
    pub(super) fn select_shown(&mut self, span: Span) {
        let is_secret = self.is_secret();
        let Some(field) = self.field_mut() else {
            return;
        };
        if is_secret {
            // Its points take other bytes than what they stand for.
            let shown = field.masked();
            let ends = [span.start, span.end].map(|at| shown.characters_before(at));
            field.select(ends[0], ends[1]);
        } else {
            field.select_bytes(span);
        }
    }

    /// The command that opened it, which does nothing while it is open.
    const fn command(&self) -> Command {
        match self.kind {
            Kind::SignIn(_) => Command::SignIn,
            Kind::Clone(_) => Command::Clone,
            Kind::Create(_) => Command::Push,
        }
    }
}

impl Workspace {
    /// Opens `dialog` in the place of the box at the top.
    pub(super) fn open_dialog(&mut self, dialog: Dialog) {
        self.chooser = None;
        self.recall = None;
        self.dialog = Some(dialog);
    }

    /// Closes the dialog, and gives up what it waits for; returns whether one was open.
    pub(super) fn close_dialog(&mut self) -> bool {
        let Some(dialog) = self.dialog.take() else {
            return false;
        };
        match dialog.kind {
            Kind::SignIn(_) | Kind::Create(_) => {
                self.stop_signing();
            }
            Kind::Clone(_) => self.end_projects(),
        }
        true
    }

    /// Fills the list of the open dialog again, after something was typed or a server said
    /// something.
    pub(super) fn dialog_changed(&mut self, platform: &mut dyn Platform) {
        // The rows come from the rest of the window.
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        match &mut dialog.kind {
            Kind::SignIn(_) => {}
            Kind::Clone(own) => {
                let typed = own.list.find.text();
                self.search_projects(&typed, platform);
                own.list.fill(self.rows_to_clone(&typed));
                own.follow_choice();
            }
            Kind::Create(own) => {
                let rows = self.rows_to_create(own);
                if let Some(list) = own.list_mut() {
                    list.fill(rows);
                }
            }
        }
        self.dialog = Some(dialog);
    }

    /// The row that says `note` of a list of `server`.
    fn row_of_note(&self, note: Note<'_>, server: &Server) -> Row {
        let (text, is_wrong) = match note {
            Note::Loads => (self.word("Loading\u{2026}", "Wird geladen \u{2026}"), false),
            Note::Again => return Row::Again(Box::new(server.clone())),
            Note::Trouble(trouble) => {
                let host = super::repository::accounts::shown(&server.site);
                (trouble.told(&host, self.language).replace('\n', " "), true)
            }
        };
        Row::Note { text, is_wrong }
    }

    /// Lays out `list` with the name `name`.
    fn lay_list(&self, list: &List, name: &str, form: &mut Form<'_>) {
        let choice = list.choice(form.most);
        let now = (seconds_now(), self.changes.ahead());
        let language = self.language;
        let shown = list.rows().iter().skip(choice.first).take(form.most);
        let lines = shown.map(|row| row.line(|at| ago(at, now, language), language));
        let lines: Vec<form::Line<'_>> = lines.collect();
        form.list((name, list.rows().len()), &lines, choice);
    }

    /// The dialog as it lies in `viewport`, drawn or only for the places of its parts.
    fn laid_dialog<'a>(
        &'a self,
        dialog: &'a Dialog,
        viewport: &'a Viewport,
        is_drawn: bool,
    ) -> Laid<'a> {
        let over = match self.pointer.spot() {
            Some(Spot::Dialog(target)) => Some(target),
            _ => None,
        };
        let (width, most) = match &dialog.kind {
            Kind::SignIn(_) => (WIDTH, 0),
            Kind::Clone(_) => (WIDE, ROWS),
            Kind::Create(_) => (WIDTH, VALUES),
        };
        let lay = |top: f32, most: usize, is_drawn: bool| {
            let measures = (width, top, most);
            let mut form = Form::new(viewport, measures, dialog.focus, over, is_drawn);
            form.sheet.place(viewport.area(), Target::Card);
            match &dialog.kind {
                Kind::SignIn(own) => self.lay_sign_in(own, &mut form),
                Kind::Clone(own) => self.lay_clone(own, &mut form),
                Kind::Create(own) => self.lay_create(own, &mut form),
            }
            form.end()
        };
        let mut laid = lay(0.0, most, false);
        let (usual, least) = (laid.sheet.px(TOP), laid.sheet.px(LEAST));
        let window = viewport.area().height;
        // A list gives way in a low window.
        let over = 2.0f32.mul_add(least, laid.card.height) - window;
        let mut rows = most;
        if over > 0.0 && laid.list.is_some() {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few rows, not negative"
            )]
            let less = (over / row_height(&laid.sheet)).ceil() as usize;
            rows = most.saturating_sub(less).max(FEW);
            laid = lay(0.0, rows, false);
        }
        // It begins where it does whatever it has to say, unless there is too little room:
        // then what has the keys shows.
        let room = window - laid.card.height - least;
        let top = if room >= least {
            usual.min(room)
        } else {
            let own = laid.sheet.area_of(dialog.focus.at);
            let end = own.map_or(0.0, |own| own.y + own.height + usual / 2.0);
            (window - end).max(room).min(least)
        };
        lay(top, rows, is_drawn)
    }

    /// The part of the dialog at the point `(x, y)`; the card also stands for what lies
    /// beside it.
    pub(super) fn dialog_part_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Target> {
        let dialog = self.dialog.as_ref()?;
        self.laid_dialog(dialog, viewport, false).sheet.at(x, y)
    }

    /// How the pointer looks at the point `(x, y)` over the open dialog.
    pub(super) fn dialog_shape(&self, x: f32, y: f32, viewport: &Viewport) -> PointerShape {
        match self.dialog_part_at(x, y, viewport) {
            _ if self.bar_at(x, y, viewport).is_some() => PointerShape::Arrow,
            Some(Target::Link) => PointerShape::Link,
            Some(target) if self.is_dialog_field(target) => PointerShape::Text,
            _ => PointerShape::Arrow,
        }
    }

    /// Whether `target` is a field that takes the caret.
    pub(super) fn is_dialog_field(&self, target: Target) -> bool {
        let dialog = self.dialog.as_ref();
        dialog.is_some_and(|dialog| dialog.field_at(target).is_some())
    }

    /// Hands `event` to the open dialog; `None` when it leaves it to the window, otherwise
    /// whether anything changed.
    pub(super) fn dialog_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        // Time, focus and what threads found pass it by.
        if !event.is_input() {
            return None;
        }
        let dialog = self.dialog.as_ref()?;
        let (at, is_secret) = (dialog.focus.at, dialog.is_secret());
        Some(match event {
            Event::Command(command) if *command == dialog.command() => false,
            // Nobody reads it from the clipboard either.
            Event::Command(Command::Copy | Command::Cut) if is_secret => false,
            Event::Key {
                key: Key::Escape, ..
            } => self.fold_list() || self.close_dialog(),
            Event::Key {
                key: key @ (Key::Up | Key::Down | Key::PageUp | Key::PageDown),
                ..
            } => self.step_in_list(*key, viewport),
            Event::Command(command) if command.list_key().is_some() => {
                let key = command.list_key();
                let key = key.filter(|key| matches!(key, Key::PageUp | Key::PageDown));
                key.is_some_and(|key| self.step_in_list(key, viewport))
            }
            Event::Scroll { wheel, .. } => {
                let Some((shown, row)) = self.rows_of_dialog(viewport) else {
                    return Some(false);
                };
                let list = self.dialog.as_mut().and_then(Dialog::list_mut);
                list.is_some_and(|list| list.scroll(wheel.rows(shown, row), shown))
            }
            Event::Key {
                key: Key::Tab,
                modifiers,
            } => self.step_in_dialog(!modifiers.shift, viewport, platform),
            Event::Key {
                key: Key::Enter, ..
            } => {
                let is_pressed = matches!(
                    at,
                    Target::Cancel
                        | Target::Link
                        | Target::MakeToken
                        | Target::Plain
                        | Target::Change
                        | Target::At
                        | Target::Owner
                );
                let target = if is_pressed { at } else { Target::Main };
                self.press_in_dialog(target, platform)
            }
            Event::Key {
                key: key @ (Key::Left | Key::Right),
                ..
            } if !self.is_dialog_field(at) => self.turn_in_dialog(*key == Key::Right, platform),
            Event::Text(text) if !self.is_dialog_field(at) => {
                text == " " && self.press_in_dialog(at, platform)
            }
            Event::Mouse {
                action: MouseAction::Press { clicks },
                x,
                y,
                ..
            } => {
                let target = self.dialog_part_at(*x, *y, viewport);
                let target = target.unwrap_or(Target::Card);
                // The second press of a double click does what the main button does, on a row
                // that stays where it is.
                let is_clone =
                    matches!(&self.dialog, Some(own) if matches!(own.kind, Kind::Clone(_)));
                let stays = is_clone && matches!(target, Target::Row(_));
                self.pressed_in_box = !stays;
                let changed = self.press_dialog_at(target, (*x, *y), viewport, platform);
                let is_double = stays && *clicks == 2 && self.dialog.is_some();
                changed | (is_double && self.press_in_dialog(Target::Main, platform))
            }
            Event::Command(command) if edits_text(*command) => false,
            Event::Mouse { .. }
            | Event::ContextMenu(_)
            | Event::MiddlePress { .. }
            | Event::MenuKey
            | Event::Dropped(_) => false,
            _ => {
                let field = self.dialog.as_mut().and_then(Dialog::field_mut);
                match field.map(|field| edit_line(field, event, platform)) {
                    Some(Some(Edited::Text)) => {
                        self.dialog_typed(platform);
                        true
                    }
                    Some(Some(Edited::Caret)) => true,
                    Some(Some(Edited::Nothing)) => false,
                    // Another command closes it and runs as usual.
                    _ if matches!(event, Event::Command(_)) => {
                        self.close_dialog();
                        return None;
                    }
                    _ => false,
                }
            }
        })
    }

    /// How many rows the list of the open dialog shows, and how high they are.
    fn rows_of_dialog(&self, viewport: &Viewport) -> Option<(usize, f32)> {
        let laid = self.laid_dialog(self.dialog.as_ref()?, viewport, false);
        let (_, shown) = laid.list?;
        Some((shown, row_height(&laid.sheet)))
    }

    /// Goes by `key` to another row of the list whose field has the keys. Down opens the list
    /// of a value.
    fn step_in_list(&mut self, key: Key, viewport: &Viewport) -> bool {
        let Some((shown, _)) = self.rows_of_dialog(viewport) else {
            return false;
        };
        let Some(dialog) = &mut self.dialog else {
            return false;
        };
        let Some(list) = dialog.list_with_keys() else {
            return false;
        };
        let moved = list.step(key, shown);
        if let Kind::Clone(own) = &mut dialog.kind {
            own.follow_choice();
        }
        moved
    }

    /// Gives the keys to the part behind the one that has them, or to that before it, round
    /// the dialog.
    fn step_in_dialog(
        &mut self,
        forward: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(dialog) = &self.dialog else {
            return false;
        };
        let laid = self.laid_dialog(dialog, viewport, false);
        let stops = laid.sheet.chosen_from();
        let count = stops.len();
        let own = stops
            .iter()
            .position(|(target, ..)| *target == dialog.focus.at);
        let next = match (own, forward) {
            (Some(own), true) => (own + 1) % count.max(1),
            (Some(own), false) => (own + count - 1) % count.max(1),
            (None, true) => 0,
            (None, false) => count.saturating_sub(1),
        };
        let Some((target, ..)) = stops.get(next).copied() else {
            return false;
        };
        self.leave_dialog_part(target, true, platform);
        true
    }

    /// Gives the keys to `target`, `by_keys` or by a press, and does what the part that
    /// loses them does then.
    fn leave_dialog_part(&mut self, target: Target, by_keys: bool, platform: &mut dyn Platform) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let before = std::mem::replace(
            &mut dialog.focus,
            Focus {
                at: target,
                by_keys,
            },
        );
        let is_left = before.at == Target::Server && target != Target::Server;
        if is_left && !self.has_foreign_server() {
            self.look_at_server(platform);
        }
    }

    /// Right or left goes to the word beside the one that counts.
    fn turn_in_dialog(&mut self, forward: bool, platform: &mut dyn Platform) -> bool {
        let Some(dialog) = &self.dialog else {
            return false;
        };
        let next = match (&dialog.kind, dialog.focus.at) {
            (Kind::SignIn(_), Target::Service(own)) => match (own, forward) {
                (Service::GitHub, true) => Target::Service(Service::GitLab),
                (Service::GitLab, false) => Target::Service(Service::GitHub),
                _ => return false,
            },
            (Kind::Create(own), Target::Visible(seen)) => {
                let all = own.visibilities();
                let at = all.iter().position(|one| *one == seen).unwrap_or(0);
                let at = if forward { at + 1 } else { at.wrapping_sub(1) };
                match all.get(at) {
                    Some(next) => Target::Visible(*next),
                    None => return false,
                }
            }
            _ => return false,
        };
        self.press_in_dialog(next, platform)
    }

    /// The main button on `target` at the point `(x, y)`.
    fn press_dialog_at(
        &mut self,
        target: Target,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if target == Target::Card {
            return false;
        }
        if !self.is_dialog_field(target) {
            return self.press_in_dialog(target, platform);
        }
        let place = self.dialog.as_ref().and_then(|dialog| {
            let input = dialog.field_at(target)?;
            let sheet = self.laid_dialog(dialog, viewport, false).sheet;
            let shown = if target == Target::Token {
                input.masked()
            } else {
                input.clone()
            };
            Some(sheet.field(target)?.index_at(&shown, x, y, viewport))
        });
        self.leave_dialog_part(target, false, platform);
        let field = self.dialog.as_mut().and_then(Dialog::field_mut);
        if let Some((field, place)) = field.zip(place) {
            field.move_to(place, false);
        }
        true
    }

    /// Does what a press on `target` stands for; returns whether anything changed.
    fn press_in_dialog(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        if target == Target::Cancel {
            return self.close_dialog();
        }
        let Some(dialog) = &self.dialog else {
            return false;
        };
        match dialog.kind {
            Kind::SignIn(_) => self.press_in_sign_in(target, platform),
            Kind::Clone(_) => self.press_in_clone(target, platform),
            Kind::Create(_) => self.press_in_create(target, platform),
        }
    }

    /// Notes that something was typed into the field with the keys.
    fn dialog_typed(&mut self, platform: &mut dyn Platform) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let at = dialog.focus.at;
        match &mut dialog.kind {
            Kind::SignIn(own) => own.typed(at),
            Kind::Clone(own) => own.typed(at),
            Kind::Create(own) => own.typed(at),
        }
        if at == Target::Find {
            self.dialog_changed(platform);
        }
    }

    /// The list of the open dialog with its scroll bar.
    pub(super) fn dialog_list(&self, viewport: &Viewport) -> Option<bars::List> {
        let dialog = self.dialog.as_ref()?;
        let list = dialog.list()?;
        let (rows, shown) = self.laid_dialog(dialog, viewport, false).list?;
        let (count, first) = (list.rows().len(), list.choice(shown).first);
        Some(bars::List {
            rows,
            extent: Extent::of_rows(first, shown, count),
        })
    }

    /// The first row that the list of the open dialog shows.
    pub(super) fn dialog_first(&self) -> Option<usize> {
        self.dialog.as_ref()?.list().map(List::first)
    }

    /// Scrolls the list of the open dialog to the row nearest to `place`; returns whether it
    /// moved.
    pub(super) fn scroll_dialog_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        let shown = self.rows_of_dialog(viewport).map(|(shown, _)| shown);
        let list = self.dialog.as_mut().and_then(Dialog::list_mut);
        let moved = list.zip(shown).map(|(list, shown)| list.go(place, shown));
        moved.unwrap_or(false)
    }

    /// Draws the open dialog above everything else in `frame`: `viewport` is the part of
    /// `window` that the islands have.
    pub(super) fn draw_dialog(&self, window: &Viewport, viewport: &Viewport, frame: &mut Frame) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let Laid { sheet, card, .. } = self.laid_dialog(dialog, viewport, true);
        // What lay over the window lies below it now.
        frame.layers.push(Layer {
            quads: std::mem::take(&mut frame.quads),
            glyphs: std::mem::take(&mut frame.glyphs),
            icons: std::mem::take(&mut frame.icons),
            prints: std::mem::take(&mut frame.prints),
            ..Layer::default()
        });
        frame.layers.push(std::mem::take(&mut frame.overlay));
        let (left, top) = origin(window);
        let whole = Rect {
            x: -left,
            y: -top,
            ..window.area()
        };
        let mut ground = Layer::default();
        let palette = viewport.palette();
        ground.quads.push(Quad::new(whole, palette.veil));
        draw_box(card, viewport.chrome.radius, viewport, &mut ground);
        frame.layers.push(ground);
        let mut layers = sheet.into_layers();
        let mut told = Vec::new();
        for layer in &mut layers {
            told.append(&mut layer.parts);
            frame.overlay.caret = layer.caret.take().or(frame.overlay.caret);
        }
        frame.layers.append(&mut layers);
        if viewport.describes {
            // Only what lies in the dialog can be reached.
            frame.parts.clear();
            frame
                .layers
                .iter_mut()
                .for_each(|layer| layer.parts.clear());
            let name = self.name_of_dialog(dialog);
            let own = Part::new(Role::Group, name, card)
                .keyed("dialog")
                .with(told);
            frame.overlay.parts.push(own);
        }
    }

    /// What `dialog` is called.
    fn name_of_dialog(&self, dialog: &Dialog) -> String {
        match dialog.kind {
            Kind::SignIn(_) => self.word("Sign In", "Anmelden"),
            Kind::Clone(_) => self.word("Clone Repository", "Repository klonen"),
            Kind::Create(_) => self.word("New Repository", "Neues Repository"),
        }
    }

    /// Where `target` of the open dialog lies.
    #[cfg(test)]
    pub(super) fn dialog_place(&self, target: Target, viewport: &Viewport) -> Option<Rect> {
        let dialog = self.dialog.as_ref()?;
        self.laid_dialog(dialog, viewport, false)
            .sheet
            .area_of(target)
    }
}

#[cfg(test)]
mod tests;
