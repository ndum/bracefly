//! The keys and the mouse on the page of the settings: the search, the way through the
//! rows, a number that is typed, and what a press on a part of a row does.

use super::super::chooser::Kind;
use super::super::fields::contains;
use super::super::fields::{Edited, edit_line};
use super::super::input::Input;
use super::super::search::edits_text;
use super::super::{Keys, Workspace};
use crate::frame::Viewport;
use crate::scroll::Offset;
use crate::settings::{Edit, SETTINGS, Section};
use crate::ui::{Command, Event, Key, MouseAction, Platform};

use super::{Focus, Page, Part, Row, Target, gather_fonts};
/// What a key or a press does to the chosen row.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Edit(Edit),
    /// Begins typing its number: with this text, or with the number as it is,
    /// all of it selected.
    Type(Option<String>),
    /// What Enter does, whichever fits the row.
    Go,
}

/// Whether `command` leaves a number alone that is being typed: those of its
/// field, and those that wait for a text while a field has the keys.
const fn stays_typing(command: Command) -> bool {
    edits_text(command)
        || is_of_field(command)
        || command.list_key().is_some()
        || matches!(command, Command::Binding(_))
}

/// Whether `command` is one of a text field.
const fn is_of_field(command: Command) -> bool {
    matches!(
        command,
        Command::Cut
            | Command::Copy
            | Command::Paste
            | Command::SelectAll
            | Command::Undo
            | Command::Redo
    )
}

impl Workspace {
    /// Ends the typing of a number, which counts if the setting takes it;
    /// returns whether one was being typed.
    pub(in crate::workspace) fn take_typed(&mut self, platform: &mut dyn Platform) -> bool {
        let value = self.typed_value();
        let page = self.page_mut();
        if page.and_then(|page| page.typed.take()).is_none() {
            return false;
        }
        if let Some(value) = value {
            self.edit_setting(&Edit::To(value), platform);
        }
        true
    }

    /// Ends the typing of a number before `event` when the user goes
    /// elsewhere with it. A press on the page itself does that once what it
    /// is on is known, because the page shows other things after the typing.
    pub(in crate::workspace) fn settle_typed(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        if !self.is_typing_number() {
            return;
        }
        let is_elsewhere = match event {
            Event::Command(command) => !stays_typing(*command),
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => {
                let area = self.page_area_on(&self.active_island(viewport));
                !area.is_some_and(|(area, _)| contains(&area, *x, *y))
            }
            Event::MiddlePress { .. } | Event::ContextMenu(_) | Event::Dropped(_) => true,
            _ => false,
        };
        if is_elsewhere {
            self.take_typed(platform);
        }
    }

    /// Find while the page is the active one: its search gets the keys, with
    /// everything in it selected. While the shortcuts show it is theirs first, and once
    /// that has the keys the one above the sections. Returns whether there is such a
    /// page.
    pub(in crate::workspace) fn find_in_settings(&mut self) -> bool {
        let Some(page) = self.page_mut() else {
            return false;
        };
        let own = Focus::Row(Row::Shortcut);
        let is_theirs = page.shows_shortcuts() && page.focus != own;
        page.focus = if is_theirs { own } else { Focus::Find };
        page.by_keys = true;
        if let Some(find) = page.search_mut() {
            find.select_all();
        }
        self.keys = Keys::Text;
        true
    }

    /// Hands `event` to the page, which is the active one and has the keys. The
    /// viewports are those of the window and of the page. `None` for an event that
    /// is not the page's, otherwise whether anything changed.
    pub(in crate::workspace) fn settings_event(
        &mut self,
        event: &Event,
        views: (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if self.is_typing_number() {
            return self.type_number(event, views.1, platform);
        }
        match event {
            Event::Key { key, modifiers } => {
                let own = if modifiers.control {
                    None
                } else {
                    self.key_in_settings(*key, modifiers.shift, views, platform)
                };
                own.or_else(|| self.edit_search(event, platform))
            }
            Event::Text(text) => {
                if self.page()?.is_in_search() {
                    return self.edit_search(event, platform);
                }
                Some(self.type_in_settings(text, views, platform))
            }
            Event::Command(command) => match command.list_key() {
                Some(key) => self.key_in_settings(key, false, views, platform),
                None => self.edit_search(event, platform),
            },
            _ => None,
        }
    }

    /// Hands `event` to the search that has the keys.
    fn edit_search(&mut self, event: &Event, platform: &mut dyn Platform) -> Option<bool> {
        let page = self.page_mut()?;
        let edited = edit_line(page.search_mut()?, event, platform)?;
        if edited == Edited::Text {
            page.search_changed();
        }
        Some(edited != Edited::Nothing)
    }

    /// Something typed while the keys are not in a field: Space does what Enter
    /// does, a digit begins the number of a setting, and the rest is searched.
    fn type_in_settings(
        &mut self,
        text: &str,
        views: (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> bool {
        if text == " " {
            let enter = self.key_in_settings(Key::Enter, false, views, platform);
            return enter.unwrap_or(false);
        }
        let begins = |character: char| character.is_ascii_digit() || matches!(character, '.' | ',');
        let chosen = self.page().and_then(Page::chosen);
        if text.starts_with(begins) && chosen.is_some_and(|index| SETTINGS[index].is_number()) {
            return self.act(&Act::Type(Some(text.to_owned())), views, platform);
        }
        if text.chars().all(char::is_control) {
            return false;
        }
        if let Some(page) = self.page_mut() {
            page.search_for(text);
        }
        true
    }

    /// The key `key` while no number is typed; `None` for one that is not the
    /// page's, which can be one of its search. From then on it shows where the keys
    /// are.
    fn key_in_settings(
        &mut self,
        key: Key,
        shift: bool,
        views: (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let by_keys = std::mem::replace(&mut self.page_mut()?.by_keys, true);
        let changed = self.follow_key(key, shift, views, platform);
        if changed.is_none()
            && let Some(page) = self.page_mut()
        {
            page.by_keys = by_keys;
        }
        changed.map(|changed| changed || !by_keys)
    }

    /// What that key does.
    fn follow_key(
        &mut self,
        key: Key,
        shift: bool,
        views: (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let (around, view) = (self.around(self.tabs.side()), views.1);
        let page = self.page_mut()?;
        let is_searching = !page.find.is_empty();
        if key == Key::Escape {
            if is_searching {
                page.find = Input::default();
                page.focus = Focus::Find;
            } else if page.shows_shortcuts() && page.shortcuts.clear() {
                page.focus = Focus::Row(Row::Shortcut);
            } else {
                return None;
            }
            page.down = Offset::default();
            return Some(true);
        }
        match page.focus {
            Focus::Find => match key {
                Key::Tab if shift => Some(false),
                Key::Down | Key::Tab | Key::Enter if is_searching => {
                    Some(page.step(true, view, &around))
                }
                Key::Down | Key::Tab => {
                    page.focus = Focus::Sections;
                    Some(true)
                }
                Key::PageUp | Key::PageDown => Some(page.scroll_by_key(key, view, &around)),
                _ => None,
            },
            Focus::Sections => {
                let all = Section::ALL;
                let place = all.iter().position(|own| *own == page.section)?;
                let next = match key {
                    Key::Tab if shift => {
                        page.focus = Focus::Find;
                        return Some(true);
                    }
                    Key::Up if place == 0 => {
                        page.focus = Focus::Find;
                        return Some(true);
                    }
                    Key::Up => place - 1,
                    Key::Down => (place + 1).min(all.len() - 1),
                    Key::Home => 0,
                    Key::End => all.len() - 1,
                    Key::Right | Key::Enter | Key::Tab => {
                        return Some(page.step(true, view, &around));
                    }
                    Key::PageUp | Key::PageDown => {
                        return Some(page.scroll_by_key(key, view, &around));
                    }
                    _ => return None,
                };
                if next == place {
                    return Some(false);
                }
                page.show(all[next]);
                Some(true)
            }
            Focus::Row(Row::Shortcut) => match key {
                Key::Tab if shift => Some(page.step(false, view, &around)),
                Key::Up => Some(page.step(false, view, &around)),
                Key::Down | Key::Tab => Some(page.step(true, view, &around)),
                Key::PageUp | Key::PageDown => Some(page.scroll_by_key(key, view, &around)),
                Key::Enter => Some(false),
                _ => None,
            },
            // The commands below the button are nothing to choose.
            Focus::Row(Row::Press)
                if matches!(key, Key::Home | Key::End | Key::PageUp | Key::PageDown) =>
            {
                Some(page.scroll_by_key(key, view, &around))
            }
            Focus::Row(_) => match key {
                Key::Up => Some(page.step(false, view, &around)),
                Key::Tab if shift => Some(page.step(false, view, &around)),
                Key::Down | Key::Tab => Some(page.step(true, view, &around)),
                Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                    Some(page.jump(key, view, &around))
                }
                Key::Left => Some(self.act(&Act::Edit(Edit::Down), views, platform)),
                Key::Right => Some(self.act(&Act::Edit(Edit::Up), views, platform)),
                Key::Delete | Key::Backspace => {
                    Some(self.act(&Act::Edit(Edit::Reset), views, platform))
                }
                Key::Enter => Some(self.act(&Act::Go, views, platform)),
                _ => None,
            },
        }
    }

    /// Does `act` to the chosen row, which comes into sight for it unless the mouse
    /// did it; returns whether anything changed.
    fn act(
        &mut self,
        act: &Act,
        (window, view): (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(page) = self.page() else {
            return false;
        };
        let by_keys = page.by_keys;
        let index = match page.focus {
            Focus::Row(Row::Setting(index)) => index,
            Focus::Row(Row::Command(command) | Row::Offer(command)) => {
                let runs = *act == Act::Go;
                return runs && self.handle_event(&Event::Command(command), window, platform);
            }
            Focus::Row(Row::Language(index)) => return self.act_on_language(index, act, view),
            Focus::Row(Row::Folder(index)) => {
                return *act == Act::Go && self.show_folder_of(index, platform);
            }
            Focus::Row(Row::Account(index)) => {
                return match act {
                    Act::Go => self.sign_in_anew(index) || self.sign_out(index, platform),
                    Act::Edit(Edit::Reset) => self.sign_out(index, platform),
                    Act::Edit(_) | Act::Type(_) => false,
                };
            }
            Focus::Row(Row::Press) => return *act == Act::Go && self.wait_for_shortcut(),
            Focus::Row(Row::Need(place, task)) => {
                return match act {
                    Act::Go => self.do_with_need(place, task, window, platform),
                    Act::Edit(Edit::Reset) => self.forget_program(place, platform),
                    Act::Edit(Edit::Down) => self.leave_need(view),
                    Act::Edit(_) | Act::Type(_) => false,
                };
            }
            Focus::Find | Focus::Sections | Focus::Row(Row::Shortcut) => return false,
        };
        let setting = &SETTINGS[index];
        match act {
            Act::Go if setting.has_list() => {
                if by_keys {
                    self.reveal_chosen(view);
                }
                if setting.is_font() {
                    gather_fonts(platform);
                }
                return self.open_chooser(Kind::Names(index), window, platform);
            }
            Act::Go if !setting.is_number() => self.edit_setting(&Edit::Next, platform),
            Act::Edit(edit) => self.edit_setting(edit, platform),
            Act::Go | Act::Type(_) if setting.is_number() => {
                let number = setting.text(&self.settings(), self.language);
                let mut input = Input::starting_with(&number);
                if let Act::Type(Some(typed)) = act {
                    input.insert(typed, true);
                }
                if let Some(page) = self.page_mut() {
                    page.typed = Some(input);
                }
            }
            Act::Go | Act::Type(_) => return false,
        }
        if by_keys {
            self.reveal_chosen(view);
        }
        true
    }

    /// Does `act` to the languages of row `index`: Enter and a press open or close
    /// them, Right opens and Left closes. Where the search found them it leads to their
    /// section.
    fn act_on_language(&mut self, index: usize, act: &Act, view: &Viewport) -> bool {
        let around = self.around(self.tabs.side());
        let Some(page) = self.page_mut() else {
            return false;
        };
        let is_found = !page.find.is_empty();
        let is_open = match act {
            Act::Go if is_found => true,
            Act::Go => !page.languages.is_open(index),
            Act::Edit(Edit::Up) if !is_found => true,
            Act::Edit(Edit::Down) if !is_found => false,
            _ => return false,
        };
        if is_found {
            page.show(Section::Languages);
        }
        let changed = page.languages.set_open(index, is_open);
        page.reveal(view, &around);
        changed || is_found
    }

    /// Goes from a button of the open languages back to them.
    fn leave_need(&mut self, view: &Viewport) -> bool {
        let around = self.around(self.tabs.side());
        let Some(page) = self.page_mut() else {
            return false;
        };
        let mut all = 0..page.languages.rows.len();
        let is_open = |index: &usize| page.languages.is_open(*index);
        // Git has a section of its own without rows.
        let open = all.find(|index| page.section == Section::Languages && is_open(index));
        open.is_some_and(|index| page.go_to(Focus::Row(Row::Language(index)), view, &around))
    }

    /// Scrolls the page so that the chosen row shows.
    fn reveal_chosen(&mut self, view: &Viewport) {
        let around = self.around(self.tabs.side());
        if let Some(page) = self.page_mut() {
            page.reveal(view, &around);
        }
    }

    /// An event while a number is typed: the field takes the typing and the
    /// keys of a text field; Enter ends the typing when the setting takes the
    /// number, Up, Down and Tab go on to another row.
    fn type_number(
        &mut self,
        event: &Event,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if let Event::Key { key, modifiers } = event {
            match key {
                Key::Escape => {
                    self.page_mut()?.typed = None;
                    return Some(true);
                }
                Key::Enter => {
                    return Some(self.typed_value().is_some() && self.take_typed(platform));
                }
                Key::Up | Key::Down | Key::Tab => {
                    self.take_typed(platform);
                    let around = self.around(self.tabs.side());
                    let forward = *key == Key::Down || *key == Key::Tab && !modifiers.shift;
                    let page = self.page_mut()?;
                    page.by_keys = true;
                    page.step(forward, view, &around);
                    return Some(true);
                }
                _ => {}
            }
        }
        let input = self.page_mut()?.typed.as_mut()?;
        Some(edit_line(input, event, platform)? != Edited::Nothing)
    }

    /// A press on `target` at a point of the page; `extend` selects in a field up
    /// to it. The viewports are those of the window and of the page.
    pub(in crate::workspace) fn press_in_settings(
        &mut self,
        target: Option<Target>,
        (at, extend): ((f32, f32), bool),
        views: (&Viewport, &Viewport),
        platform: &mut dyn Platform,
    ) -> bool {
        let waited = self.stop_waiting();
        if let Some(target) = target
            && self.page().is_some_and(|page| page.is_field(target))
        {
            if target == Target::Find {
                self.take_typed(platform);
            }
            self.put_caret(target, at, extend, views.1);
            return true;
        }
        let ended = self.take_typed(platform) || waited;
        let Some(page) = self.page_mut() else {
            return ended;
        };
        let (row, part) = match target {
            Some(Target::Section(section)) => {
                page.focus = Focus::Sections;
                page.by_keys = false;
                page.show(section);
                return true;
            }
            // The button that waits for a shortcut ends that, too.
            Some(Target::Row(Row::Press, _)) if waited => return true,
            Some(Target::Row(row, part)) => (row, part),
            Some(Target::Find) | None => return ended,
        };
        page.focus = Focus::Row(row);
        page.by_keys = false;
        // The whole row of a language opens it, but not that of one that was found.
        let opens = matches!(row, Row::Language(_)) && page.find.is_empty();
        let act = match part {
            Part::Itself if opens => Act::Go,
            Part::Itself => return true,
            Part::Back => Act::Edit(Edit::Reset),
            Part::Less => Act::Edit(Edit::Down),
            Part::More => Act::Edit(Edit::Up),
            Part::Number => Act::Type(None),
            Part::Word(number) => Act::Edit(Edit::Word(number)),
            Part::Main => Act::Go,
        };
        self.act(&act, views, platform);
        true
    }

    /// Puts the caret of the field `target` where a press at the point `(x, y)` of
    /// the page has it.
    fn put_caret(&mut self, target: Target, (x, y): (f32, f32), extend: bool, view: &Viewport) {
        let around = self.around(self.tabs.side());
        let Some(page) = self.page_mut() else {
            return;
        };
        let places = page.laid(view, &around).field(target);
        let search = match target {
            Target::Find => Some(Focus::Find),
            Target::Row(Row::Shortcut, _) => Some(Focus::Row(Row::Shortcut)),
            _ => None,
        };
        if let Some(focus) = search {
            page.focus = focus;
            page.by_keys = true;
        }
        if let Some((places, input)) = places.zip(page.field_mut()) {
            let index = places.index_at(input, x, y, view);
            input.move_to(index, extend);
        }
    }
}
