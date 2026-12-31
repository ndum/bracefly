//! What the user types for a text that is not there yet.
//!
//! A large file is read beside the windows ([`super::unread`]). What is typed
//! for its text meanwhile waits in the window: characters, keys and commands.
//! Once the text is there they are handled in their order, each as if it came
//! now, wherever the keys are by then. They are dropped with their tab, when
//! it closes or another one shows. The mouse does not wait, because it is for
//! what shows.
//!
//! A large text is searched beside the window, too ([`super::search`]), so
//! that what was typed behind a search waits for its end as well.

use std::collections::VecDeque;

use super::chooser::Chooser;
use super::dialog::Dialog;
use super::document::Tab;
use super::naming::Field;
use super::search::Awaited;
use super::searches::Recall;
use super::{Keys, Workspace};
use crate::frame::Viewport;
use crate::ui::{Command, Event, Platform};

/// What the user typed for a text before it was there.
#[derive(Debug, Default)]
pub(super) struct TypedAhead {
    /// The number of the tab with that text.
    tab: u64,
    /// The keys, the characters and the commands, in their order.
    events: VecDeque<Event>,
    /// What the first of them waits for once the text is there.
    awaited: Option<Awaited>,
}

/// The part of the window that has the keys when the text has not.
struct Elsewhere {
    keys: Keys,
    chooser: Option<Chooser>,
    dialog: Option<Dialog>,
    field: Option<Field>,
    recall: Option<Recall>,
}

/// Whether `event` comes from the keyboard or a menu.
const fn is_typed(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { .. } | Event::Text(_) | Event::Command(_)
    )
}

/// Whether `command` opens a field, a list or a dialog for the active text,
/// searches in it, marks a line of it, formats it or shows it on the other side
/// as well.
const fn opens_for_text(command: Command) -> bool {
    matches!(
        command,
        Command::Find
            | Command::FindNext
            | Command::FindPrevious
            | Command::Replace
            | Command::GoToLine
            | Command::Outline
            | Command::ChangeLanguage
            | Command::ChangeEncoding
            | Command::ChangeLineEnding
            | Command::ChangeIndentation
            | Command::SaveAs
            | Command::ToggleBreakpoint
            | Command::Format
            | Command::OpenBeside
            | Command::FileHistory
            | Command::CompareWithCommit
            | Command::NextChange
            | Command::PreviousChange
            | Command::RevertChange
    )
}

impl Workspace {
    /// Keeps `event`, which is for the active text, while that is being read
    /// or something typed before it waits; returns whether it did. The mouse
    /// is for what shows and does not wait.
    pub(super) fn keep_for_text(&mut self, event: &Event) -> bool {
        let waits = |tab: &&Tab| self.has_typed_ahead() || tab.doc().is_being_read();
        let tab = self.tabs.active().filter(waits);
        let Some(tab) = tab.filter(|_| is_typed(event)) else {
            return false;
        };
        self.typed_ahead.tab = tab.id;
        self.typed_ahead.events.push_back(event.clone());
        true
    }

    /// The same for a command that opens something for the active text, whoever
    /// has the keys, which go to the text then: what is typed next is for it
    /// as well. In the tree File History and Compare with Last Commit are about the
    /// file that is chosen there.
    pub(super) fn keep_opening(&mut self, event: &Event) -> bool {
        let is_in_tree = self.keys == Keys::Tree;
        let is_for_tree = |command: Command| {
            is_in_tree && matches!(command, Command::FileHistory | Command::CompareWithCommit)
        };
        let opens = matches!(event, Event::Command(command) if opens_for_text(*command)
            && !is_for_tree(*command));
        let is_kept = opens && self.keep_for_text(event);
        if is_kept {
            self.keys = Keys::Text;
        }
        is_kept
    }

    /// Whether something waits for the active text.
    pub(super) const fn has_typed_ahead(&self) -> bool {
        !self.typed_ahead.events.is_empty()
    }

    /// Whether the text or its search bar has the keys, and no box, name field
    /// or list above them.
    fn is_in_text(&self) -> bool {
        self.keys == Keys::Text && !self.is_covered()
    }

    /// Whether `event` is typed for the text behind something that waits.
    pub(super) fn is_behind_typed(&self, event: &Event) -> bool {
        is_typed(event) && self.has_typed_ahead() && self.is_in_text()
    }

    /// Hands on what was typed for the active text once that is there, each
    /// event as if it came now. Returns whether the window changed.
    ///
    /// A search of a large text runs beside the window, and whoever sees it
    /// can go on before it ends, which gives it up. Nobody saw this one when
    /// the next key came, so that one waits for its end, which is an event.
    pub(super) fn hand_on_typed(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.has_typed_ahead() {
            return false;
        }
        // The text can have come through another window, and the place where
        // this one is to stand in it goes before what was typed there.
        let mut changed = self.follow_readings() | self.follow_wanted(viewport);
        let Some(mut ahead) = self.take_typed_ahead() else {
            return changed;
        };
        // What the user went on to meanwhile gets the keys back.
        let elsewhere = (!self.is_in_text()).then(|| Elsewhere {
            keys: std::mem::take(&mut self.keys),
            chooser: self.chooser.take(),
            dialog: self.dialog.take(),
            field: self.field.take(),
            recall: self.recall.take(),
        });
        while let Some(event) = ahead
            .events
            .pop_front_if(|event| !self.search_holds_up(event))
        {
            changed |= self.handle_one(&event, viewport, platform);
        }
        if !ahead.events.is_empty() {
            ahead.awaited = self.awaited();
            self.typed_ahead = ahead;
        }
        if let Some(elsewhere) = elsewhere {
            self.keys = elsewhere.keys;
            self.chooser = elsewhere.chooser;
            self.dialog = elsewhere.dialog;
            self.field = elsewhere.field;
            self.recall = elsewhere.recall;
        }
        changed
    }

    /// Takes what was typed for the active text once it can be handed on.
    /// It is dropped when the user went to another tab, when the file has no
    /// text, and when the search that it waited for was given up: the user
    /// went on from another place then, such as that of a click.
    fn take_typed_ahead(&mut self) -> Option<TypedAhead> {
        let first = self.typed_ahead.events.front()?;
        let is_own = |tab: &&Tab| tab.id == self.typed_ahead.tab;
        let tab = self.tabs.active().filter(is_own);
        if tab.is_some_and(|tab| tab.doc().is_being_read() || self.search_holds_up(first)) {
            return None;
        }
        let is_text = tab.is_some_and(|tab| tab.doc().is_text());
        let ahead = std::mem::take(&mut self.typed_ahead);
        let has_found = ahead.awaited.is_none_or(|awaited| self.has_found(awaited));
        (is_text && has_found).then_some(ahead)
    }
}

#[cfg(test)]
mod tests;
