//! The settings in a tab of their own: at the left the sections with a search above
//! them, at the right the rows of one section in cards, each with its name, a
//! sentence and its control. While something stands in the search, everything that
//! it finds takes the place of the section. The section of the keyboard shortcuts
//! has a search of its own. A window has one such tab at most, and the session does
//! not keep it.
//!
//! A change counts at once in every window and goes into the settings file.
//! Only a number that is being typed waits until the typing ends: with Enter,
//! or when the user goes elsewhere. Escape drops it, as leaving does with one
//! that the setting does not take.
//!
//! Every control works with the mouse and with the keys. Tab goes from the search
//! to the sections and on to the rows, Up and Down go through both, and what is
//! typed goes into the search from wherever one is. Left and Right change a
//! setting, and Delete puts its default back. Space and Enter take the next word,
//! open the list of fonts or begin typing the number, as a digit does.
//!
//! The settings themselves, with their sections, names, words and steps, are in
//! the table of [`crate::settings`]; [`content`] puts together what shows of them.

mod about;
mod content;
mod handling;
mod languages;
mod sample;
mod shortcuts;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use super::document::{Document, Tab};
use super::fields::TextPlaces;
use super::input::Input;
use super::page::{self, Way};
use super::pointer::Spot;
use super::repository::Server;
use super::sides::{Island, Side};
use super::{Keys, Workspace, title};
use crate::chronicle::seconds_now;
use crate::fonts::CODE_FONT;
use crate::frame::{Frame, Rect, Viewport};
use crate::scroll::{Extent, Offset, count};
use crate::settings::{Edit, SETTINGS, Section, Settings};
use crate::theme::schemes::SCHEMES;
use crate::toml::Value;
use crate::ui::{Command, Event, Key, Language, Platform, Wheel};
use about::About;
use content::Laid;
use languages::{Languages, Task};
use shortcuts::Shortcuts;

/// A row that one can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// A setting, by its place in [`SETTINGS`].
    Setting(usize),
    /// A button that runs this command.
    Command(Command),
    /// The same in the open row of a language, where the page has another one for the
    /// command further down.
    Offer(Command),
    /// Some languages, by the place of their row.
    Language(usize),
    /// A button for a program that the open one of those needs.
    Need(usize, Task),
    /// Something that the editor keeps in a folder, by its place among those.
    Folder(usize),
    /// A server at which the user is signed in, by its place among those.
    Account(usize),
    /// The field that finds shortcuts, and the button that waits for the keys of
    /// one.
    Shortcut,
    Press,
}

/// What the arrow that puts the default back is called.
pub(super) const BACK: (&str, &str) = ("Reset to Default", "Auf Standard zurücksetzen");

/// A part of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The row itself, beside its controls.
    Itself,
    /// The arrow that puts the default back.
    Back,
    /// The buttons of a number, and the number.
    Less,
    More,
    Number,
    /// One of the words, by its number.
    Word(usize),
    /// What does the same as Enter: a switch, a name from a list, a button.
    Main,
}

/// A part of the page that answers to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// The field of the search.
    Find,
    /// A section in the list of them.
    Section(Section),
    Row(Row, Part),
}

/// What on the page has the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Find,
    Sections,
    Row(Row),
}

/// What the page shows of the window that it is in.
#[derive(Debug)]
pub(super) struct Around {
    settings: Settings,
    language: Language,
    /// The name of the first shell that the computer has.
    shell: String,
    /// The folder in which the programs were looked for, and whether it is one of
    /// the window.
    root: PathBuf,
    has_folder: bool,
    /// Whether the windows work with Git, and the servers at which the user is signed in.
    uses_git: bool,
    /// Whether this build knows where newer versions of it are.
    has_updates: bool,
    servers: Vec<Server>,
    /// The present time in seconds since 1970.
    now: i64,
    /// Whether the page has the keys.
    has_keys: bool,
    /// What of it is under the pointer.
    over: Option<Target>,
}

/// The page in its tab.
#[derive(Debug)]
pub(super) struct Page {
    section: Section,
    /// What is searched.
    find: Input,
    focus: Focus,
    /// Whether the keys went there and not the mouse, which shows where they are.
    by_keys: bool,
    /// How far the rows and the sections are scrolled, in lines.
    down: Offset,
    beside: Offset,
    /// The number of the chosen setting while it is typed.
    typed: Option<Input>,
    /// The size of the page and the height of all rows when it was looked at last,
    /// and whether the chosen one showed then.
    seen: ((u32, u32, f32), bool),
    /// The names of the fonts to choose from.
    fonts: Vec<String>,
    /// The commands with their shortcuts, and what is looked for among them.
    shortcuts: Shortcuts,
    /// What it knows of the languages.
    languages: Languages,
    /// What it knows of the program.
    about: About,
}

impl Page {
    /// The page with its first section, and the font that ships with the editor.
    fn new() -> Self {
        Self {
            section: Section::default(),
            find: Input::default(),
            focus: Focus::Find,
            by_keys: true,
            down: Offset::default(),
            beside: Offset::default(),
            typed: None,
            seen: ((0, 0, 0.0), true),
            fonts: listed(&[]),
            shortcuts: Shortcuts::default(),
            languages: Languages::default(),
            about: About::default(),
        }
    }

    /// How far its rows and its sections are scrolled, for the bars.
    pub(super) const fn scrolled(&self) -> (Offset, Offset) {
        (self.down, self.beside)
    }

    /// Whether a number is being typed.
    const fn is_typing(&self) -> bool {
        self.typed.is_some()
    }

    /// The setting whose row has the keys.
    const fn chosen(&self) -> Option<usize> {
        match self.focus {
            Focus::Row(Row::Setting(index)) => Some(index),
            _ => None,
        }
    }

    /// Whether one of its searches has the keys.
    const fn is_in_search(&self) -> bool {
        matches!(self.focus, Focus::Find | Focus::Row(Row::Shortcut))
    }

    /// Which part of the page is the field that has the keys.
    pub(super) const fn field_with_keys(&self) -> Option<Target> {
        match self.focus {
            Focus::Find => Some(Target::Find),
            Focus::Row(row @ Row::Shortcut) => Some(Target::Row(row, Part::Itself)),
            Focus::Row(row) if self.is_typing() => Some(Target::Row(row, Part::Number)),
            _ => None,
        }
    }

    /// The field that has the keys.
    const fn field_mut(&mut self) -> Option<&mut Input> {
        if self.is_in_search() {
            self.search_mut()
        } else {
            self.typed.as_mut()
        }
    }

    /// Whether `target` is a field that one can put the caret into.
    pub(super) fn is_field(&self, target: Target) -> bool {
        match target {
            Target::Find | Target::Row(Row::Shortcut, _) => true,
            Target::Row(Row::Setting(index), Part::Number) => {
                self.is_typing() && self.chosen() == Some(index)
            }
            _ => false,
        }
    }

    /// The shortcut of `command`.
    fn shortcut(&self, command: Command) -> Option<&str> {
        self.shortcuts.label(command)
    }

    /// The page as it is drawn in its part `view` of the window.
    pub(super) fn draw(&self, view: &Viewport, around: &Around) -> Frame {
        Frame {
            background: view.palette().background,
            layers: Laid::new(self, view, around, true).into_layers(),
            ..Frame::default()
        }
    }

    /// The same without drawing it, for the places on it.
    fn laid<'a>(&'a self, view: &'a Viewport, around: &'a Around) -> Laid<'a> {
        Laid::new(self, view, around, false)
    }

    /// What lies at the point `(x, y)`.
    pub(super) fn target_at(
        &self,
        (x, y): (f32, f32),
        view: &Viewport,
        around: &Around,
    ) -> Option<Target> {
        self.laid(view, around).at(x, y)
    }

    /// Shows `section` from its start.
    fn show(&mut self, section: Section) {
        self.section = section;
        self.find = Input::default();
        self.shortcuts.clear();
        self.down = Offset::default();
    }

    /// Gives the search the keys, with `text` typed behind what is there: the one of
    /// the shortcuts while they show, and otherwise the one above the sections.
    fn search_for(&mut self, text: &str) {
        self.focus = if self.shows_shortcuts() {
            Focus::Row(Row::Shortcut)
        } else {
            Focus::Find
        };
        self.by_keys = true;
        let Some(find) = self.search_mut() else {
            return;
        };
        find.move_to(find.text().chars().count(), false);
        if find.insert(text, true) {
            self.search_changed();
        }
    }

    /// What is searched changed: it shows from its start.
    fn search_changed(&mut self) {
        self.down = Offset::default();
        if self.focus != Focus::Find {
            self.shortcuts.typed();
        }
    }

    /// Keeps the page within its ends.
    fn settle(&mut self, view: &Viewport, around: &Around) {
        let laid = self.laid(view, around);
        let last = (laid.last(Way::Down), laid.last(Way::Beside));
        self.down = self.down.moved(0.0, last.0);
        self.beside = self.beside.moved(0.0, last.1);
    }

    /// Scrolls no further than needed so that the chosen row shows, with the
    /// heading above the first one of a card.
    fn reveal(&mut self, view: &Viewport, around: &Around) {
        let Focus::Row(row) = self.focus else {
            return;
        };
        let laid = self.laid(view, around);
        let Some((top, bottom)) = laid.edges_of(row) else {
            return;
        };
        let (line, height, first) = (laid.line(), laid.height(), laid.is_first(row));
        let (above, below) = laid.margins();
        let last = laid.last(Way::Down);
        let start = (self.down.place() * f64::from(line)).round();
        // The edges count from the top of the page as it is scrolled now.
        let (top, bottom) = (f64::from(top) + start, f64::from(bottom) + start);
        let (above, height) = (f64::from(above), f64::from(height));
        let mut place = start;
        if bottom + f64::from(below) > place + height {
            place = bottom + f64::from(below) - height;
        }
        if top - above < place {
            place = top - above;
        }
        // In a very low window its upper edge goes before the heading.
        if top > place + height / 2.0 && bottom > place + height {
            place = top;
        }
        if first {
            place = place.min(if bottom <= height { 0.0 } else { place });
        }
        if (place - start).abs() > 0.5 {
            self.down = Offset::to(place / f64::from(line), last);
        }
    }

    /// Goes to the row next to the chosen one, `forward` or back, and from the first
    /// one back to where the keys were before. The chosen one shows then, also where
    /// it stays the same. Returns whether anything changed.
    fn step(&mut self, forward: bool, view: &Viewport, around: &Around) -> bool {
        let rows = self.laid(view, around).rows();
        let place = match self.focus {
            Focus::Row(row) => rows.iter().position(|own| *own == row),
            _ => None,
        };
        let next = match (place, forward) {
            (Some(place), true) => rows.get(place + 1),
            (Some(place), false) => place.checked_sub(1).and_then(|place| rows.get(place)),
            (None, _) => rows.first(),
        };
        let focus = match next {
            Some(row) => Focus::Row(*row),
            None if forward => self.focus,
            None if self.find.is_empty() => Focus::Sections,
            None => Focus::Find,
        };
        self.go_to(focus, view, around)
    }

    /// Gives the keys to `focus`, which shows then; returns whether anything
    /// changed.
    fn go_to(&mut self, focus: Focus, view: &Viewport, around: &Around) -> bool {
        let before = (self.focus, self.down);
        self.focus = focus;
        self.reveal(view, around);
        before != (self.focus, self.down)
    }

    /// Goes to the first or the last row, or to one about a page further.
    fn jump(&mut self, key: Key, view: &Viewport, around: &Around) -> bool {
        let laid = self.laid(view, around);
        let rows = laid.rows();
        let Focus::Row(chosen) = self.focus else {
            return false;
        };
        let place = rows.iter().position(|own| *own == chosen).unwrap_or(0);
        let last = rows.len().saturating_sub(1);
        let edge = |index: usize| laid.edges_of(rows[index]).map_or(0.0, |(top, _)| top);
        let page = (laid.height() - 2.0 * laid.line()).max(laid.line());
        let next = match key {
            Key::Home => 0,
            Key::End => last,
            Key::PageDown => {
                let further = |index: &usize| edge(*index) <= edge(place) + page;
                let far = (0..rows.len()).rev().find(further).unwrap_or(last);
                far.max(place + 1).min(last)
            }
            _ => {
                let back = |index: &usize| edge(*index) + page >= edge(place);
                let far = (0..rows.len()).find(back).unwrap_or(0);
                far.min(place.saturating_sub(1))
            }
        };
        let Some(row) = rows.get(next) else {
            return false;
        };
        self.go_to(Focus::Row(*row), view, around)
    }

    /// Scrolls the rows by most of what shows of them, or to one of both ends.
    fn scroll_by_key(&mut self, key: Key, view: &Viewport, around: &Around) -> bool {
        let laid = self.laid(view, around);
        let last = laid.last(Way::Down);
        #[expect(clippy::cast_precision_loss, reason = "the lines of a window")]
        let page = (count(laid.height() / laid.line()).max(2) - 1) as f32;
        let before = self.down;
        self.down = match key {
            Key::Home => Offset::default(),
            Key::End => Offset::at(last),
            Key::PageUp => before.moved(-page, last),
            _ => before.moved(page, last),
        };
        before != self.down
    }

    /// The wheel over the point `(x, y)`; returns whether anything moved.
    pub(super) fn scroll(
        &mut self,
        wheel: &Wheel,
        (x, y): (f32, f32),
        view: &Viewport,
        around: &Around,
    ) -> bool {
        let laid = self.laid(view, around);
        let way = laid.way_at(x, y);
        let (last, line) = (laid.last(way), laid.line());
        let rows = wheel.rows(count(laid.height() / line).max(1), line);
        let place = match way {
            Way::Beside => &mut self.beside,
            Way::Down | Way::Across => &mut self.down,
        };
        let before = *place;
        *place = before.moved(rows, last);
        before != *place
    }

    /// Where `way` lies on the page, and how far it is; `None` for a way that it
    /// does not have.
    pub(super) fn part(
        &self,
        way: Way,
        view: &Viewport,
        around: &Around,
    ) -> Option<(Rect, Option<Extent>)> {
        let place = match way {
            Way::Beside => self.beside,
            Way::Down => self.down,
            Way::Across => return None,
        };
        let laid = self.laid(view, around);
        let last = laid.last(way);
        #[expect(clippy::cast_precision_loss, reason = "the lines of a page")]
        let extent = (last > 0).then(|| Extent {
            shown: f64::from(laid.height() / laid.line()),
            place: place.place(),
            last: last as f64,
        });
        Some((laid.area(way), extent))
    }

    /// Scrolls `way` to `place`, as its bar does; returns whether it moved.
    pub(super) fn scroll_to(
        &mut self,
        way: Way,
        place: f64,
        view: &Viewport,
        around: &Around,
    ) -> bool {
        let last = self.laid(view, around).last(way);
        let own = match way {
            Way::Beside => &mut self.beside,
            Way::Down => &mut self.down,
            Way::Across => return false,
        };
        let before = *own;
        *own = Offset::to(place, last);
        before != *own
    }
}

/// The names of `installed` fonts as the list has them: the font that ships
/// with the editor first, which goes before an installed one of its name, and
/// the others by name.
fn listed(installed: &[String]) -> Vec<String> {
    let is_other = |name: &&String| !name.eq_ignore_ascii_case(CODE_FONT);
    let mut others: Vec<String> = installed.iter().filter(is_other).cloned().collect();
    others.sort_by_cached_key(|name| name.to_lowercase());
    others.dedup();
    others.insert(0, CODE_FONT.to_owned());
    others
}

/// Has the installed fonts for the list gathered on a thread.
fn gather_fonts(platform: &mut dyn Platform) {
    let gather = platform.fonts_of_one_width();
    platform.run_in_background(Box::new(move || Some(Event::Fonts(gather()))));
}

impl Workspace {
    /// The page, when its tab is the active one.
    pub(super) fn page(&self) -> Option<&Page> {
        self.settings_on(self.tabs.side())
    }

    /// The page, when it shows on `side`.
    fn settings_on(&self, side: Side) -> Option<&Page> {
        match self.tab_on(side)?.page.as_ref()? {
            page::Page::Settings(page) => Some(page),
            page::Page::Earlier(_) | page::Page::Request(_) | page::Page::News(_) => None,
        }
    }

    fn page_mut(&mut self) -> Option<&mut Page> {
        match self.page_mut_on(self.tabs.side())? {
            page::Page::Settings(page) => Some(page),
            page::Page::Earlier(_) | page::Page::Request(_) | page::Page::News(_) => None,
        }
    }

    /// What the page on `side` shows of the window.
    pub(super) fn around(&self, side: Side) -> Around {
        let over = match self.pointer.spot() {
            Some(Spot::Page(own, page::Target::Settings(target))) if own == side => Some(target),
            _ => None,
        };
        Around {
            settings: self.settings(),
            language: self.language,
            shell: self.first_shell().to_owned(),
            root: self.folder_of_needs(),
            has_folder: self.usual_folder().is_some(),
            uses_git: self.uses_git(),
            has_updates: self.editor.borrow().has_updates(),
            servers: self.known_servers(),
            now: seconds_now(),
            has_keys: self.has_keys_on(side),
            over,
        }
    }

    /// The field on the page that has the keys: a search, or the number that is being
    /// typed.
    pub(super) fn page_field(&mut self) -> Option<&mut Input> {
        if !self.has_page_field() {
            return None;
        }
        self.page_mut()?.field_mut()
    }

    /// Where the text of the field `target` of the page lies in the window.
    pub(super) fn place_on_page(&self, target: Target, viewport: &Viewport) -> Option<TextPlaces> {
        let island = self.active_island(viewport);
        let (area, view) = self.page_area_on(&island)?;
        let around = self.around(island.side);
        let field = self.page()?.laid(&view, &around).field(target)?;
        Some(field.moved((area.x, area.y)))
    }

    /// Whether there is such a field.
    pub(super) fn has_page_field(&self) -> bool {
        let is_field = |page: &Page| page.is_typing() || page.is_in_search();
        self.keys == Keys::Text && self.page().is_some_and(is_field)
    }

    /// Whether a number is being typed on the page.
    pub(super) fn is_typing_number(&self) -> bool {
        self.page().is_some_and(Page::is_typing)
    }

    /// Settings: goes to the tab of the settings, or opens it.
    pub(super) fn open_settings(&mut self, platform: &mut dyn Platform) -> bool {
        let is_it = |tab: &Tab| matches!(tab.page, Some(page::Page::Settings(_)));
        match self.tabs.iter().position(is_it) {
            Some(index) => self.choose_tab(index),
            None => {
                self.add(Rc::new(RefCell::new(Document::of_page())));
                if let Some(tab) = self.tabs.active_mut() {
                    tab.page = Some(page::Page::Settings(Box::new(Page::new())));
                }
                self.keys = Keys::Text;
            }
        }
        self.learn_shortcuts(platform);
        self.learn_languages();
        // The lists are there when the user opens them.
        gather_fonts(platform);
        self.shells(platform);
        true
    }

    /// Learns the shortcuts of all commands for the page, in the language of the
    /// interface.
    pub(super) fn learn_shortcuts(&mut self, platform: &dyn Platform) {
        let language = self.language;
        let Some(page) = self.settings_tab() else {
            return;
        };
        let commands = title::menus(language).flat_map(|(_, commands)| commands);
        let shortcut = |command| Some((command, platform.shortcut_label(command, language)?));
        page.shortcuts.learn(commands.filter_map(shortcut));
    }

    /// The page, whether its tab is the active one or not.
    fn settings_tab(&mut self) -> Option<&mut Page> {
        self.tabs.iter_mut().find_map(|tab| match &mut tab.page {
            Some(page::Page::Settings(page)) => Some(&mut **page),
            _ => None,
        })
    }

    /// The fonts for the list arrived; returns whether anything that shows
    /// changed.
    pub(super) fn fonts_gathered(&mut self, names: &[String], viewport: &Viewport) -> bool {
        let Some(page) = self.settings_tab() else {
            return false;
        };
        page.fonts = listed(names);
        let is_open = self.lists_fonts();
        if is_open {
            self.refill_chooser(viewport);
        }
        is_open
    }

    /// The names that the setting `index` can have, for its list: an empty one comes
    /// first where it can be as in the editor.
    pub(super) fn names_of(&self, index: usize) -> Vec<String> {
        let setting = &SETTINGS[index];
        let mut names = if setting.is_font() {
            self.page().map_or_else(Vec::new, |page| page.fonts.clone())
        } else if setting.is_shell() {
            self.shell_names()
        } else {
            SCHEMES.iter().map(|(name, _)| (*name).to_owned()).collect()
        };
        if setting.follows() {
            names.insert(0, String::new());
        }
        names
    }

    /// Whether `name` is the one that the setting `index` has.
    pub(super) fn is_name_set(&self, index: usize, name: &str) -> bool {
        let setting = &SETTINGS[index];
        if setting.is_shell() {
            return self.is_shell_set(name);
        }
        setting.is_called(name, &self.settings())
    }

    /// Takes the name `name` for the chosen setting from its list.
    pub(super) fn take_name(&self, name: &str, platform: &mut dyn Platform) {
        self.edit_setting(&Edit::To(Value::String(name.to_owned())), platform);
    }

    /// Changes the chosen setting.
    fn edit_setting(&self, edit: &Edit, platform: &mut dyn Platform) {
        if let Some(index) = self.page().and_then(Page::chosen) {
            let setting = &SETTINGS[index];
            self.change_settings(|settings| setting.edited(settings, edit), platform);
        }
    }

    /// The value of the number that is being typed, if its setting takes it.
    fn typed_value(&self) -> Option<Value> {
        let page = self.page()?;
        SETTINGS[page.chosen()?].typed(&page.typed.as_ref()?.text())
    }

    /// Keeps the page scrolled no further than it goes, on whichever side it
    /// shows. The chosen row stays in sight when the page gets another size or
    /// other rows, unless the user scrolled away from it.
    pub(super) fn follow_page(&mut self, viewport: &Viewport) {
        // It gets the keys that it waits for only while it has them.
        if !self.waits_for_shortcut() {
            self.stop_waiting();
        }
        let has_page = |island: &Island| self.settings_on(island.side).is_some();
        let Some(island) = self.text_islands(viewport).find(has_page) else {
            return;
        };
        let (_, view) = self.area_below_bars(&island);
        let around = self.around(island.side);
        let Some(page::Page::Settings(page)) = self.page_mut_on(island.side) else {
            return;
        };
        let size = (view.width, view.height, page.laid(&view, &around).total());
        if page.seen.0 != size && page.seen.1 {
            page.reveal(&view, &around);
        }
        page.settle(&view, &around);
        let laid = page.laid(&view, &around);
        let shows = match page.focus {
            // Nothing shows in a window without room.
            Focus::Row(row) if laid.height() >= laid.line() => laid.is_in_sight(row),
            Focus::Row(_) => page.seen.1,
            Focus::Find | Focus::Sections => true,
        };
        page.seen = (size, shows);
    }
}

#[cfg(test)]
mod tests;
