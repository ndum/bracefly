//! What the window does with a page of earlier states: it opens and closes it, hands it the
//! keys and the mouse, brings it up to what is known, and takes a difference back into the
//! file.

use super::super::document::{Document, Shared, Tab};
use super::super::page::{self};
use super::super::sides::Island;
use super::super::{Keys, Workspace};
use crate::chronicle::calendar::Moment;
use crate::chronicle::{self};
use crate::frame::Viewport;
use crate::scroll::{Offset, count};
use crate::ui::{App, Command, Event, Key, Platform};
use crate::view::Reformed;
use crate::work::Work;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::SystemTime;

use super::{Chosen, Kind, Page, Target, counted};
impl Workspace {
    /// The document that File History is about: that of the active tab, when it
    /// has a file.
    pub(super) fn file_with_history(&self) -> Option<Shared> {
        let tab = self.tabs.active()?;
        let document = match &tab.page {
            // The text of a page that no tab has cannot get anything back.
            Some(page::Page::Earlier(page)) if page.own.is_none() => page.file()?,
            Some(_) => return None,
            None => Rc::clone(&tab.doc),
        };
        let has_file = document.borrow().view.path.is_some();
        has_file.then_some(document)
    }

    /// Whether File History has a file to be about: the chosen one of the tree,
    /// while that has the keys, or that of the active tab.
    pub(in crate::workspace) fn has_history(&self) -> bool {
        if self.keys == Keys::Tree {
            return self.chosen_file().is_some();
        }
        self.file_with_history().is_some()
    }

    /// The chosen file of the tree.
    pub(in crate::workspace) fn chosen_file(&self) -> Option<std::path::PathBuf> {
        let tree = self.tree.as_ref()?;
        let row = tree.rows.get(tree.chosen)?;
        (!row.folder).then(|| row.path.clone())
    }

    /// File History, or with [`Kind::Commits`] Compare with Last Commit: goes to the
    /// page with what the file had before, or opens it beside the tab of the file,
    /// which opens as well where it has none. Returns whether the window changed.
    pub(in crate::workspace) fn show_history(
        &mut self,
        kind: Kind,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.keys == Keys::Tree {
            let Some(path) = self.chosen_file() else {
                return false;
            };
            if !self.open_path(&path, platform) {
                return true;
            }
        }
        let Some(file) = self.file_with_history() else {
            return false;
        };
        let is_it = |tab: &Tab| {
            let page = tab.earlier();
            page.is_some_and(|page| page.kind() == kind && page.is_of(&file))
        };
        if let Some(index) = self.tab_where(is_it) {
            self.choose_tab(index);
        } else {
            self.add(Rc::new(RefCell::new(Document::of_page())));
            if let Some(tab) = self.tabs.active_mut() {
                tab.page = Some(page::Page::Earlier(Box::new(Page::new(&file, kind))));
            }
        }
        self.keys = Keys::Text;
        true
    }

    /// Delete Local History: after a question, all of it goes.
    pub(in crate::workspace) fn delete_history(&self, platform: &mut dyn Platform) -> bool {
        let question = self.language.pick(
            "Delete the local history of all files?\n\
             \n\
             This cannot be undone.",
            "Lokalen Verlauf aller Dateien löschen?\n\
             \n\
             Dieser Vorgang kann nicht rückgängig gemacht werden.",
        );
        let delete = self.language.pick("Delete", "Löschen");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        if !platform.confirm_with_care(&question, &delete, &cancel) {
            return false;
        }
        // It can be tens of thousands of files.
        let chronicle = self.editor.borrow().chronicle.clone();
        platform.run_in_background(Box::new(move || {
            chronicle.delete();
            Some(Event::Tick)
        }));
        true
    }

    /// Closes the pages whose files have no tab in the window any more; returns
    /// whether there were any.
    fn close_lonely_histories(&mut self) -> bool {
        let is_lonely = |tab: &Tab| {
            tab.earlier().is_some_and(|page| {
                let mut tabs = self.tabs.iter();
                let has_file = tabs.any(|tab| tab.page.is_none() && page.is_of(&tab.doc));
                page.kind.is_of_file() && !has_file
            })
        };
        let lonely: Vec<u64> = { self.tabs.iter() }
            .filter(|tab| is_lonely(tab))
            .map(|tab| tab.id)
            .collect();
        for id in &lonely {
            if let Some(index) = self.place_of_tab(*id) {
                self.remove(index, false);
            }
        }
        !lonely.is_empty()
    }

    /// After an event: brings the pages that show up to what the history, the server of a
    /// request and the texts are now. Returns whether anything changed.
    pub(in crate::workspace) fn follow_histories(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.close_lonely_histories();
        changed |= self.follow_requests_on_pages(platform);
        let islands: Vec<Island> = self.text_islands(viewport).collect();
        let (chronicle, language) = (self.editor.borrow().chronicle.clone(), self.language);
        let followed = self.followed.clone();
        for island in islands {
            if self.earlier_on(island.side).is_none() {
                continue;
            }
            let (_, view) = self.comparison_on(&island);
            match self.earlier_on(island.side).map(Page::kind) {
                Some(Kind::Commits) => {
                    changed |= self.follow_commits(island.side, &view, platform);
                    continue;
                }
                Some(Kind::Changes | Kind::Commit | Kind::Request) => {
                    changed |= self.follow_files(island.side, &view, platform);
                    continue;
                }
                _ => {}
            }
            let Some(page) = self.earlier_mut_on(island.side) else {
                continue;
            };
            // The times wait for the text, which says the one to begin with.
            let is_there = |file: Shared| !file.borrow().is_being_read();
            if !page.file().is_some_and(is_there) {
                continue;
            }
            let listed = page.layout(&view, language).listed();
            let moment_of = |at: i64| {
                let at = at.div_euclid(1000);
                Moment::of(at, platform.ahead_of_greenwich(at))
            };
            let now = moment_of(chronicle::millis(SystemTime::now()));
            let number = chronicle.number();
            let is_read =
                |(before, known): &(Moment, u64)| before.days == now.days && *known == number;
            if !page.now.as_ref().is_some_and(is_read) {
                page.read((&chronicle, &followed), number, now, moment_of, listed);
                changed = true;
            }
            changed |= page.take_sizes();
            changed |= page.refresh(&view, language);
            let uncounted = page.uncounted(listed);
            if page.counting.is_none() && !uncounted.is_empty() {
                let (counting, task) = Work::prepared(0, |_| counted(uncounted));
                page.counting = Some(counting);
                platform.run_in_background(Box::new(move || {
                    task();
                    Some(Event::Tick)
                }));
            }
        }
        changed
    }

    /// Hands `event` to the page, which is the active one, lies in `view` and has the
    /// keys. `None` for an event that is not the page's, otherwise whether anything
    /// changed.
    pub(in crate::workspace) fn history_event(
        &mut self,
        event: &Event,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match event {
            Event::Key { key, modifiers } if !modifiers.control && !modifiers.alt => {
                self.key_in_history(*key, view, platform)
            }
            Event::Command(Command::Undo | Command::Redo) => {
                Some(self.undo_in_history(event, view, platform))
            }
            Event::Command(command) => self.key_in_history(command.list_key()?, view, platform),
            Event::Text(_) => Some(false),
            _ => None,
        }
    }

    /// Whether the active page shows a place where both texts differ.
    pub(in crate::workspace) fn has_differences(&self) -> bool {
        let page = self.earlier_on(self.tabs.side());
        let chosen = page.and_then(|page| page.chosen.as_ref());
        chosen.is_some_and(|chosen| chosen.both.count() > 0)
    }

    /// Next Difference, and with `forward` false Previous Difference; returns
    /// whether the window changed.
    pub(in crate::workspace) fn go_to_difference(
        &mut self,
        forward: bool,
        viewport: &Viewport,
    ) -> bool {
        let (_, view) = self.comparison_on(&self.active_island(viewport));
        let language = self.language;
        let page = self.earlier_mut_on(self.tabs.side());
        page.is_some_and(|page| {
            let layout = page.layout(&view, language);
            page.go(forward, &layout)
        })
    }

    /// A press on `target` of the active page, which lies in `view`.
    pub(in crate::workspace) fn press_in_history(
        &mut self,
        target: Target,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let language = self.language;
        let Some(page) = self.earlier_mut_on(self.tabs.side()) else {
            return false;
        };
        let layout = page.layout(view, language);
        match target {
            Target::Time(index) => {
                page.choose(index, layout.listed());
                page.refresh(view, language);
                true
            }
            Target::Previous => page.go(false, &layout),
            Target::Next => page.go(true, &layout),
            Target::Whole => self.take_back(None, view, platform),
            Target::Place(place) => self.take_back(Some(place), view, platform),
        }
    }

    /// The key `key` on the active page, which lies in `view`; `None` for one that
    /// is not the page's.
    pub(in crate::workspace) fn key_in_history(
        &mut self,
        key: Key,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let language = self.language;
        let page = self.earlier_mut_on(self.tabs.side())?;
        let layout = page.layout(view, language);
        let last = page.last_down(&layout);
        #[expect(clippy::cast_precision_loss, reason = "the rows of a window")]
        let by_page = (count(layout.room()).max(2) - 1) as f32;
        let place = page.place;
        match key {
            Key::Up | Key::Down => {
                let index = page.chosen_entry()?;
                let index = if key == Key::Up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1).filter(|index| *index < page.entries.len())
                };
                let Some(index) = index else {
                    return Some(false);
                };
                page.choose(index, layout.listed());
                page.refresh(view, language);
            }
            Key::PageUp => page.down = page.down.moved(-by_page, last),
            Key::PageDown => page.down = page.down.moved(by_page, last),
            Key::Home => page.down = Offset::default(),
            Key::End => page.down = Offset::at(last),
            Key::Left | Key::Right => {
                let by = if key == Key::Left { -4.0 } else { 4.0 };
                let last = page.last_across(&layout, view.text.cell_width);
                page.across = page.across.moved(by, last);
            }
            Key::Enter => return Some(self.take_back(Some(place), view, platform)),
            _ => return None,
        }
        Some(true)
    }

    /// Gives the file of the active page the lines of the chosen state at the
    /// place `place`, or with `None` all of them, as one step of Undo. Returns
    /// whether the window changed.
    pub(super) fn take_back(
        &mut self,
        place: Option<usize>,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let language = self.language;
        self.open_file_of_page(platform);
        let Some(page) = self.earlier_mut_on(self.tabs.side()) else {
            return false;
        };
        // Another window can have changed the text just now.
        if page.compare() {
            return true;
        }
        if !page.can_take_back() {
            return false;
        }
        let is_meant = page.chosen_entry().map(|index| page.version_of(index));
        // The text of another commit shows until that of the chosen one is read.
        let is_meant = |chosen: &&Chosen| Some(&chosen.version_before) == is_meant.as_ref();
        let Some(chosen) = page.chosen.as_ref().filter(is_meant) else {
            return false;
        };
        let count = chosen.both.count();
        if count == 0 || place.is_some_and(|place| place >= count) {
            return false;
        }
        {
            let Some(file) = page.file() else {
                return false;
            };
            let mut document = file.borrow_mut();
            if document.refuses() {
                return true;
            }
            let text = document.view.text.clone();
            let ending = document.view.line_ending;
            let text = chosen
                .both
                .taken_back(place, &chosen.view.text, &text, ending);
            let Some(reformed) = Reformed::of(&document.view.text, &text) else {
                return false;
            };
            document.view.reform(reformed);
            document.edited();
        }
        if let Some(place) = place {
            page.place = place;
        }
        page.refresh(view, language);
        true
    }

    /// Undo and Redo while the page has the keys: those of its file. A step that a
    /// replacing in several files made stays for the tab of the file, which asks
    /// about all of them.
    fn undo_in_history(&self, event: &Event, view: &Viewport, platform: &mut dyn Platform) -> bool {
        let Some(page) = self.earlier_on(self.tabs.side()) else {
            return false;
        };
        let is_its = |tab: &&Tab| tab.page.is_none() && page.is_of(&tab.doc);
        let Some(tab) = self.tabs.iter().find(is_its) else {
            return false;
        };
        let mut document = tab.doc_mut();
        let states = if *event == Event::Command(Command::Undo) {
            Some(document.view.history_state())
        } else {
            document.view.redo_state()
        };
        let is_of_files = document
            .replaced
            .iter()
            .any(|(_, state)| Some(*state) == states);
        // The bar of the file says why nothing changes.
        if is_of_files || document.refuses() {
            return !is_of_files;
        }
        let own = document.view_of(tab.id);
        let before = own.history_state();
        let changed = own.handle(event, view, platform);
        if own.history_state() != before {
            document.edited();
        }
        changed
    }
}
