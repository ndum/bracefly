//! The main button in the fields of the window: those of the search bar, of the panel of
//! the folder search, of the box at the top, of the dialogs and of the page of the
//! settings, and the name that is typed in the tree. It selects there as in the text: a
//! press puts the caret, a second one selects the word and a third one the line, Shift
//! extends the selection up to the press, and a drag goes on from there.
//!
//! What a field belongs to only takes the press, which gives the field the keys. Where its
//! text lies and what the button selects in it is found here for all of them.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use super::bars::Part;
use super::chooser::Chooser;
use super::dialog::{self, Dialog};
use super::fields::{Reached, TextPlaces};
use super::input::Input;
use super::lower::Lower;
use super::naming::Field;
use super::pointer::Held;
use super::searches::Kind;
use super::{Workspace, settings_page};
use crate::frame::Viewport;
use crate::ui::{Event, Modifiers, MouseAction, Platform, PointerShape};
use crate::view::Unit;

/// How long a drag that is held beyond the edge of a field takes for each cluster or line.
const PACE: Duration = Duration::from_millis(50);

/// What a field belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    /// The open dialog, of which this part is the field.
    Dialog(dialog::Target),
    /// The box at the top.
    Chooser,
    /// The row of the tree where a name is typed.
    Tree,
    /// The panel of the folder search.
    Panel(Kind),
    /// The page of the settings, of which this part is the field.
    Page(settings_page::Target),
    /// The search bar.
    Bar(Kind),
}

impl Owner {
    /// Whether only the user may know what is typed in the field.
    fn is_secret(self) -> bool {
        self == Self::Dialog(dialog::Target::Token)
    }

    /// `input`, which is that of the field, as it shows there.
    fn seen(self, input: &Input) -> Cow<'_, Input> {
        if self.is_secret() {
            Cow::Owned(input.masked())
        } else {
            Cow::Borrowed(input)
        }
    }
}

/// A field in which the main button is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct HeldField {
    owner: Owner,
    unit: Unit,
    /// The start and the end of what the press selected, which stays selected.
    start: usize,
    end: usize,
    /// Where the pointer is while it is beyond an edge, and when the text moves on.
    beyond: Option<((f32, f32), Instant)>,
}

impl HeldField {
    /// How long it takes from `now` until the text moves on.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        let (_, due) = self.beyond?;
        Some(due.saturating_duration_since(now))
    }
}

impl Workspace {
    /// What the field belongs to that has the keys.
    pub(super) fn owner_of_keys(&self) -> Option<Owner> {
        if self.dialog.is_some() {
            return self.dialog_field().map(Owner::Dialog);
        }
        if self.chooser.is_some() {
            return Some(Owner::Chooser);
        }
        if self.field.is_some() {
            return Some(Owner::Tree);
        }
        if self.is_in(Lower::Search) {
            return Some(Owner::Panel(self.panel.kind_with_keys()));
        }
        if self.has_page_field() {
            return self.page()?.field_with_keys().map(Owner::Page);
        }
        self.bar_kind().map(Owner::Bar)
    }

    /// The field that has the keys, on which the commands of a text work.
    pub(super) fn field_of_the_keys(&mut self) -> Option<&mut Input> {
        match self.owner_of_keys()? {
            Owner::Dialog(_) => self.dialog.as_mut().and_then(Dialog::field_mut),
            Owner::Chooser => self.chooser.as_mut().map(Chooser::input_mut),
            Owner::Tree => self.field.as_mut().map(Field::input_mut),
            Owner::Panel(_) => Some(self.panel.field_mut()),
            Owner::Page(_) => self.page_field(),
            Owner::Bar(kind) => Some(self.search.field_mut(kind)),
        }
    }

    /// Where the text of that field lies in the window.
    fn place_of_the_keys(&self, viewport: &Viewport) -> Option<TextPlaces> {
        match self.owner_of_keys()? {
            Owner::Dialog(target) => self.place_in_dialog(target, viewport),
            Owner::Chooser => self.place_in_chooser(viewport),
            Owner::Tree => self.place_in_tree(viewport),
            Owner::Panel(kind) => self.place_in_panel(kind, viewport),
            Owner::Page(target) => self.place_on_page(target, viewport),
            Owner::Bar(kind) => self.place_in_bar(kind, viewport),
        }
    }

    /// Whether the point `(x, y)` is over the text of a field. The text of a file, a terminal
    /// and the message of a commit show the same pointer and select by themselves.
    pub(super) fn is_over_field(&self, (x, y): (f32, f32), viewport: &Viewport) -> bool {
        let has_own = match self.part_at(x, y, viewport) {
            Some(Part::Text(side)) => self.page_area_on(&self.island(side, viewport)).is_none(),
            Some(Part::Lower) => self.shows_terminal(),
            Some(Part::Changes) => true,
            _ => false,
        };
        !has_own && self.shape_at(x, y, viewport) == PointerShape::Text
    }

    /// Where the point `at` is in the field with the keys; a press is always over what shows
    /// of its text.
    fn reached(&mut self, at: (f32, f32), is_press: bool, viewport: &Viewport) -> Option<Reached> {
        let owner = self.owner_of_keys()?;
        let places = self.place_of_the_keys(viewport)?;
        let at = if is_press {
            places.nearest_to(at, viewport)
        } else {
            at
        };
        let field = self.field_of_the_keys()?;
        Some(places.reached(&owner.seen(field), at, viewport))
    }

    /// Hands a press at `at` to what lies there, which gives its field the keys, and puts the
    /// caret of the field where the press is.
    pub(super) fn enter_field(
        &mut self,
        at: (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<Reached> {
        let press = Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x: at.0,
            y: at.1,
            modifiers: Modifiers::default(),
        };
        self.hand_on(&press, viewport, platform);
        let reached = self.reached(at, true, viewport)?;
        self.field_of_the_keys()?.move_to(reached.nearest, false);
        Some(reached)
    }

    /// A press of the main button on a field; `None` for every other event.
    pub(super) fn press_in_field(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Event::Mouse {
            action: MouseAction::Press { clicks },
            x,
            y,
            modifiers,
        } = *event
        else {
            return None;
        };
        if !self.is_over_field((x, y), viewport) {
            return None;
        }
        let before = self.owner_of_keys();
        let anchor = self.field_of_the_keys().map(|field| field.anchor());
        let reached = self.enter_field((x, y), viewport, platform);
        self.pointer.is_in_field = true;
        let Some((owner, reached)) = self.owner_of_keys().zip(reached) else {
            return Some(true);
        };
        let Some(field) = self.field_of_the_keys() else {
            return Some(true);
        };
        // The words of a token are nobody's business.
        let unit = match Unit::of(clicks) {
            Unit::Word if owner.is_secret() => Unit::Line,
            unit => unit,
        };
        let (start, end) = match anchor {
            Some(anchor) if modifiers.shift && unit == Unit::Character && before == Some(owner) => {
                field.select(anchor, reached.nearest);
                (anchor, anchor)
            }
            _ => {
                let own = field.unit_at((reached.nearest, reached.under), unit);
                field.select(own.start, own.end);
                (own.start, own.end)
            }
        };
        self.pointer.held = Some(Held::Field(HeldField {
            owner,
            unit,
            start,
            end,
            beyond: None,
        }));
        Some(true)
    }

    /// Extends the selection in the field that is `held` to the point `at`, at the time `now`.
    /// Beyond an edge the text moves on at its own pace, however often the pointer moves.
    /// Returns whether anything changed.
    pub(super) fn drag_in_field(
        &mut self,
        held: HeldField,
        at: (f32, f32),
        now: Instant,
        viewport: &Viewport,
    ) -> bool {
        self.pointer.held = None;
        // Another field has the keys by now, or none.
        if self.owner_of_keys() != Some(held.owner) {
            return false;
        }
        let Some(reached) = self.reached(at, false, viewport) else {
            return false;
        };
        let due = held.beyond.map(|(_, due)| due).filter(|due| *due > now);
        if let Some(due) = due.filter(|_| reached.is_beyond) {
            let beyond = Some((at, due));
            self.pointer.held = Some(Held::Field(HeldField { beyond, ..held }));
            return false;
        }
        let Some(field) = self.field_of_the_keys() else {
            return false;
        };
        let own = field.unit_at((reached.nearest, reached.under), held.unit);
        let (anchor, caret) = if own.start < held.start {
            (held.end, own.start)
        } else {
            (held.start, own.end)
        };
        let changed = field.ends() != (anchor, caret);
        field.select(anchor, caret);
        if reached.is_beyond {
            field.show(field.shown().from(reached.cells));
        }
        let beyond = reached.is_beyond.then(|| (at, now + PACE));
        self.pointer.held = Some(Held::Field(HeldField { beyond, ..held }));
        changed
    }

    /// Goes on with such a drag beyond an edge when it is time, at `now`.
    pub(super) fn drag_field_on(
        &mut self,
        held: HeldField,
        now: Instant,
        viewport: &Viewport,
    ) -> bool {
        match held.beyond {
            Some((at, due)) if due <= now => self.drag_in_field(held, at, now, viewport),
            _ => false,
        }
    }

    /// Notes which part shows of the text in the field with the keys, from which the next
    /// look at it starts.
    pub(super) fn follow_field(&mut self, viewport: &Viewport) {
        let owner = self.owner_of_keys();
        let Some((owner, places)) = owner.zip(self.place_of_the_keys(viewport)) else {
            return;
        };
        if let Some(field) = self.field_of_the_keys() {
            let shown = places.shown(&owner.seen(field), viewport);
            field.show(shown);
        }
    }
}

#[cfg(test)]
mod tests;
