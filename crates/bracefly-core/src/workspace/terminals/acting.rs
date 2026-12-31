//! The commands and the keys of the terminals, their menus, and what is copied and pasted.

use super::super::Workspace;
use super::super::menus::joined;
use super::{Selection, Unit};
use crate::frame::Viewport;
use crate::terminal::screen::Place;
use crate::terminal::{self, Shell};
use crate::ui::{Binding, Command, Key, MenuEntry, Modifiers, Platform};

impl Workspace {
    /// A command of the terminals, or one that means something of their own
    /// while they have the keys.
    pub(super) fn terminal_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match command {
            Command::ToggleTerminal => {
                return Some(self.toggle_terminal(viewport, platform));
            }
            Command::NewTerminal => {
                return Some(self.start_terminal(None, None, viewport, platform));
            }
            Command::StartShell(index) => {
                return Some(self.start_terminal(Some(index.into()), None, viewport, platform));
            }
            Command::OpenInTerminal => {
                let folder = self.folder_of_the_keys();
                let may = { folder.as_ref() }.is_none_or(|own| self.may_follow(own, platform));
                return Some(may && self.start_terminal(None, folder, viewport, platform));
            }
            Command::CloseTerminal => {
                let active = self.terminals.active;
                let has_any = self.terminals.has_any();
                return Some(has_any && self.close_terminal(active, platform));
            }
            Command::ClearTerminal => return Some(self.clear_terminal()),
            Command::NextTerminal | Command::PreviousTerminal => {
                let count = self.terminals.tabs.len();
                let steps = if command == Command::NextTerminal {
                    1
                } else {
                    count.saturating_sub(1)
                };
                let next = (self.terminals.active + steps).checked_rem(count);
                return Some(next.is_some_and(|next| self.show_terminal(next)));
            }
            _ => {}
        }
        if !self.has_terminal_keys() || self.terminals.active().is_none() {
            return None;
        }
        match command {
            Command::Copy => Some(self.copy_from_terminal(platform)),
            Command::Paste => Some(self.paste_into_terminal(platform)),
            Command::SelectAll => {
                let tab = self.terminals.active_mut()?;
                let all = {
                    let lines = tab.terminal.look().screen.lines();
                    let place = |line: u64, column: usize| Place { line, column };
                    (place(lines.start, 0), place(lines.end - 1, usize::MAX))
                };
                tab.selection = Some(Selection {
                    first: all,
                    all,
                    unit: Unit::Line,
                });
                Some(true)
            }
            // The shells know this one by Control+U.
            Command::Binding(Binding::DeleteToLineStart) => {
                Some(self.terminals.active_mut()?.send(vec![0x15]))
            }
            // Home, End and the Page keys of macOS, which only scroll there.
            other if other.list_key().is_some() => self.scroll_by_key(other.list_key()?),
            _ => None,
        }
    }

    /// What the shortcut of `command` means while a terminal has the keys:
    /// those of the tabs are for the terminals, and `None` is one that goes to
    /// the program in it. That gets every key that `is_known` to programs but
    /// those that it could not tell from others and those of the parts of the
    /// window.
    pub(in crate::workspace) fn shortcut_in_terminal(
        &self,
        command: Command,
        is_known: bool,
    ) -> Option<Command> {
        let is_output = self.terminals.shows_output;
        let has_several = self.terminals.tabs.len() > 1 && !is_output;
        match command {
            Command::CloseTab if is_output => Some(Command::ToggleDebugger),
            Command::CloseTab => Some(Command::CloseTerminal),
            Command::ReopenClosedTab => Some(Command::NewTerminal),
            Command::SwitchTab if has_several => Some(Command::NextTerminal),
            Command::SwitchTabBack if has_several => Some(Command::PreviousTerminal),
            Command::NextTab if has_several && !is_known => Some(Command::NextTerminal),
            Command::PreviousTab if has_several && !is_known => Some(Command::PreviousTerminal),
            // On macOS this key takes back the line up to the cursor.
            Command::DeleteLine if !is_known => Some(Command::Binding(Binding::DeleteToLineStart)),
            Command::Copy if is_known && !self.has_terminal_selection() => None,
            Command::Copy
            | Command::Paste
            | Command::ToggleTerminal
            | Command::ToggleFileTree
            | Command::CommandPalette
            | Command::QuickOpen
            | Command::SearchEverywhere
            | Command::FindInFolder
            | Command::ReplaceInFolder
            | Command::Settings
            | Command::SwitchTab
            | Command::SwitchTabBack
            | Command::Back
            | Command::Forward
            | Command::LargerFont
            | Command::SmallerFont
            | Command::ToggleDebugger
            | Command::Run
            | Command::Debug
            | Command::Stop => Some(command),
            // While the program stands it reads no keys.
            Command::Resume | Command::StepOver | Command::StepInto | Command::StepOut
                if self.is_standing() =>
            {
                Some(command)
            }
            _ => (!is_known).then_some(command),
        }
    }

    fn copy_from_terminal(&mut self, platform: &mut dyn Platform) -> bool {
        let is_there = self.copy_selected(platform);
        if let Some(tab) = self.terminals.active_mut().filter(|_| is_there) {
            // The same key stops the program the next time.
            tab.selection = None;
        }
        is_there
    }

    /// Puts what is selected in the terminal on the clipboard; returns whether it is
    /// there.
    pub(super) fn copy_selected(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let Some(Selection { all, .. }) = tab.selected() else {
            return false;
        };
        let text = tab.terminal.look().screen.text(all.0, all.1);
        platform.set_clipboard_text(&text)
    }

    /// Pastes the text of the clipboard. Where the shell would run each line of
    /// it at once, the user is asked.
    fn paste_into_terminal(&mut self, platform: &mut dyn Platform) -> bool {
        let language = self.language;
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let Some(text) = platform.clipboard_text().filter(|text| !text.is_empty()) else {
            return false;
        };
        let mut modes = *tab.terminal.look().screen.modes();
        // Whatever a program or a file writes can switch the marks on. A shell that does not
        // know them would run each line all the same.
        modes.marks_pasted &= tab.knows_marks || tab.terminal.runs().is_some();
        // Every end of a line runs what stands before it, whichever of the signs it is.
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        if !modes.marks_pasted {
            // The user runs the last line.
            text.truncate(text.trim_end().len());
        }
        let lines = text.trim_end().lines().count();
        if !modes.marks_pasted && text.contains('\n') {
            let english = format!(
                "Paste {lines} lines into the terminal?\n\
                 \n\
                 The shell may execute them immediately."
            );
            let german = format!(
                "{lines} Zeilen ins Terminal einfügen?\n\
                 \n\
                 Die Shell führt sie möglicherweise sofort aus."
            );
            let question = language.pick(&english, &german);
            let action = language.pick("Paste", "Einfügen");
            let cancel = language.pick("Cancel", "Abbrechen");
            if !platform.confirm_with_care(&question, &action, &cancel) {
                return false;
            }
        }
        tab.send(terminal::pasted(&text, &modes))
    }

    /// A key while a terminal has the keys.
    pub(super) fn terminal_key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Modifiers {
            shift,
            control,
            alt,
        } = modifiers;
        match (key, control, shift, alt) {
            (Key::Insert, false, true, false) => return Some(self.paste_into_terminal(platform)),
            (Key::Insert, true, false, false) => return Some(self.copy_from_terminal(platform)),
            (Key::PageUp | Key::PageDown, false, true, false)
            | (Key::Home | Key::End, true, true, false) => {
                if let Some(changed) = self.scroll_by_key(key) {
                    return Some(changed);
                }
            }
            // ⌘ ↑ and ⌘ ↓ lead to the ends, which the system says like this.
            (Key::Home | Key::End, true, false, false) if platform.has_keys_of_macos() => {
                return Some(self.scroll_by_key(key).unwrap_or(false));
            }
            _ => {}
        }
        let has_ended = self.terminals.active()?.terminal.has_ended();
        if has_ended {
            // Nobody is there to get a key: the usual one ends what is left.
            if !matches!(key, Key::Enter | Key::Escape) {
                return Some(false);
            }
            if self.terminals.shows_output {
                return Some(self.hide_lower());
            }
            self.drop_terminal(self.terminals.active);
            return Some(true);
        }
        let tab = self.terminals.active_mut()?;
        let modes = *tab.terminal.look().screen.modes();
        // The shells of macOS know the words by the older keys only.
        let word = match key {
            Key::Left if alt && !shift && !control => Some(b'b'),
            Key::Right if alt && !shift && !control => Some(b'f'),
            _ => None,
        };
        let bytes = match word.filter(|_| platform.has_keys_of_macos()) {
            Some(letter) => vec![0x1B, letter],
            None => terminal::key(key, modifiers, &modes)?,
        };
        Some(tab.send(bytes))
    }

    /// Scrolls by a page or to an end. A program that fills the screen has no
    /// lines above it and gets the key itself.
    fn scroll_by_key(&mut self, key: Key) -> Option<bool> {
        let tab = self.terminals.active_mut()?;
        let rows = tab.terminal.size().rows;
        if tab.terminal.look().screen.is_second() {
            return None;
        }
        let page = i64::from(rows).max(2) - 1;
        let rows = usize::from(rows);
        Some(match key {
            Key::PageUp => tab.scroll(-page, rows),
            Key::PageDown => tab.scroll(page, rows),
            Key::Home => tab.scroll(i64::MIN, rows),
            _ => tab.scroll(i64::MAX, rows),
        })
    }

    /// The menu of the shells for the title bar, where there is a choice.
    pub(in crate::workspace) fn shells_menu(
        &mut self,
        platform: &dyn Platform,
    ) -> Option<MenuEntry> {
        let entries = self.shell_entries(platform);
        let name = self
            .language
            .pick("New Terminal With", "Neues Terminal mit")
            .into_owned();
        (entries.len() > 1).then_some(MenuEntry::Menu(name, entries))
    }

    /// The shells as entries of a menu, which start one each.
    pub(super) fn shell_entries(&mut self, platform: &dyn Platform) -> Vec<MenuEntry> {
        let shells = self.shells(platform).iter().zip(0..);
        let entry = |(shell, index): (&Shell, u8)| MenuEntry::Command {
            command: Command::StartShell(index),
            name: shell.name.clone(),
            is_on: false,
            can_run: true,
        };
        shells.map(entry).collect()
    }

    /// The menu of the terminal for the secondary button, which gives it the
    /// keys.
    pub(in crate::workspace) fn terminal_menu(&mut self) -> Vec<MenuEntry> {
        self.enter_terminal();
        let own: [&[Command]; 2] = if self.terminals.shows_output {
            [
                &[Command::Run, Command::Debug, Command::Stop],
                &[Command::ToggleDebugger],
            ]
        } else {
            [
                &[
                    Command::NewTerminal,
                    Command::ClearTerminal,
                    Command::CloseTerminal,
                ],
                &[Command::ToggleTerminal],
            ]
        };
        joined([
            self.entries(&[Command::Copy, Command::Paste, Command::SelectAll]),
            self.entries(own[0]),
            self.entries(own[1]),
        ])
    }

    /// Whether something is selected in the active terminal.
    pub(in crate::workspace) fn has_terminal_selection(&self) -> bool {
        self.terminals
            .active()
            .is_some_and(|tab| tab.selected().is_some())
    }
}
