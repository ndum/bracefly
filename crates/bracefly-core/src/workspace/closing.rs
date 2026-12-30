//! Closing tabs and the window. A tab with unsaved changes is saved first, and
//! a question comes only when that fails, when the text has no file, or when
//! automatic saving is off.
//!
//! A tab waits a tenth of a second for its save. When the write takes longer,
//! as with a large file or on a slow drive, the tab goes, and the window holds
//! on to its text until the write has ended ([`Closing`]). A write that fails
//! by then brings the tab back to its place, where the bar tells why. No box
//! does that at once, because the keys that the user is typing could answer it;
//! closing the tab again asks. A window waits for every write to its end.
//!
//! The files that a window writes for a replacing in a folder can be
//! thousands. It stays open until they are there, and then closes by itself,
//! unless the user goes on working meanwhile ([`Leaving`]).
//!
//! The folder of a window can close while the window stays ([`folder`]).

mod folder;

use std::borrow::Cow;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::document::{Shared, Tab};
use super::lower::Lower;
use super::saving::waits_since;
use super::sides::Side;
use super::{Look, Workspace, search};
use crate::save::Version;
use crate::ui::{Event, Language, MouseAction, Platform, SaveChoice, SaveQuestion};

/// What closes after its questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    Window,
    /// The folder of the window, which stays.
    Folder,
}

impl Goes {
    /// What the questions call it.
    pub(super) fn name(self, language: Language) -> Cow<'static, str> {
        match self {
            Self::Window => language.pick("window", "Fenster"),
            Self::Folder => language.pick("folder", "Ordner"),
        }
    }
}

/// Whether a tab may close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    /// Not now: the user wants to keep it, or its text cannot be saved.
    No,
    /// At once: nothing of its text is left to save.
    Yes,
    /// Out of sight, while its text is still being written.
    Written,
}

/// A window in which nobody is typing: how many tabs were activated, the text
/// of the active one, and what else shows. Another one afterwards tells that
/// the user did something there.
type Rest = (u64, Option<Version>, Look);

/// What closes by itself once the files of the replacings are there that a
/// window asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaving {
    /// The window.
    Window,
    /// Every window, as Quit has it, while [`Editor::quits_later`] says so.
    ///
    /// [`Editor::quits_later`]: super::editor::Editor::quits_later
    Editor,
    /// The folder of the window.
    Folder,
}

/// Whether the user goes on working with `event`. The fingers can still be
/// moving on a touchpad after the window was closed, and the button of the
/// mouse that closed it is let go.
const fn goes_on_working(event: &Event) -> bool {
    match event {
        Event::Scroll { .. } => false,
        Event::Mouse { action, .. } => matches!(action, MouseAction::Press { .. }),
        _ => event.is_input(),
    }
}

/// A tab that closed while its text is still being written.
#[derive(Debug)]
pub(super) struct Closing {
    pub(super) tab: Tab,
    /// The side on which it stood, and the numbers of the tabs before it there.
    side: Side,
    before: Vec<u64>,
    /// The window without it, unless something was being typed there.
    rest: Option<Rest>,
}

impl Workspace {
    /// Until when what the user asks for now holds the window, as tabs that
    /// close and wait for the saves of their texts.
    pub(super) fn patience(&self) -> Option<Instant> {
        let patience = self.editor.borrow().patience;
        patience.map(|patience| Instant::now() + patience)
    }

    /// Closes tab `index`, as [`Self::may_close`] lets it; the tab used before
    /// becomes active. Returns whether it was closed.
    pub(super) fn close(&mut self, index: usize, platform: &mut dyn Platform) -> bool {
        let until = self.patience();
        self.close_by(index, until, platform)
    }

    /// The same, waiting for its write until `until` or, without that, to its
    /// end.
    fn close_by(
        &mut self,
        index: usize,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> bool {
        if index >= self.tabs.len() {
            return false;
        }
        // A text that stays on the other side needs no save and no question.
        let is_alone = self.twin(index).is_none();
        let leave = if is_alone {
            self.may_close(index, until, platform)
        } else {
            Leave::Yes
        };
        if leave == Leave::No {
            return false;
        }
        let side = self.tabs.side_of(index);
        let before = &self.tabs[self.tabs.of(side).start..index];
        let before = before.iter().map(|tab| tab.id).collect();
        // A file that stays open on the other side has not closed.
        let tab = self.take_out(index, is_alone);
        // The other tabs of the text see to its save.
        if leave == Leave::Written && Rc::strong_count(&tab.doc) == 1 {
            let rest = self.rest();
            self.closing.push(Closing {
                tab,
                side,
                before,
                rest,
            });
        } else {
            self.let_go(&tab);
        }
        true
    }

    /// Whether tab `index` may close: a file with unsaved changes is written
    /// first, also when it was locked before, and the question comes only when
    /// that fails or the text has no file. With automatic saving switched off
    /// it comes for every text that the user has not asked to save as it
    /// stands. The answer to save a text without a file, or one whose file is
    /// locked, asks for a name; a save that fails keeps the tab, and its bar
    /// tells why. The writes are waited for until `until` or, without that, to
    /// their ends.
    fn may_close(
        &mut self,
        index: usize,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> Leave {
        let is_automatic = self.settings().save_pause().is_some();
        let document = Rc::clone(&self.tabs[index].doc);
        let (unsaved, writable) = {
            let doc = document.borrow();
            let saving = doc.saving.as_ref();
            let is_asked_for =
                saving.is_some_and(|saving| doc.again || saving.version == doc.view.version());
            (
                // A write that runs while the text is as the file had it
                // writes what was undone since.
                doc.view.modified || saving.is_some(),
                // A file that another program changed or removed is not written
                // without the user: the question comes.
                doc.view.path.is_some() && doc.outside.is_none() && (is_automatic || is_asked_for),
            )
        };
        if !unsaved {
            return Leave::Yes;
        }
        if writable {
            match self.save_by(&document, until, platform) {
                Some(true) => return Leave::Yes,
                Some(false) => {}
                None => return Leave::Written,
            }
        }
        self.activate(index);
        let (name, has_file) = {
            let doc = document.borrow();
            let has_file = doc.view.path.is_some() && doc.locked().is_none();
            (doc.name(self.language), has_file)
        };
        let is_saved = match platform.ask_to_save(&SaveQuestion::new(&name, self.language)) {
            SaveChoice::Save if has_file => {
                self.write_back(index, platform);
                self.written_by(&document, until, platform)
            }
            SaveChoice::Save => Some(self.save_as(index, platform)),
            SaveChoice::Discard => Some(true),
            SaveChoice::Cancel => Some(false),
        };
        match is_saved {
            Some(true) => Leave::Yes,
            Some(false) => Leave::No,
            None => Leave::Written,
        }
    }

    /// Whether the window may close, after its questions: about what is not
    /// saved and, when it `asks_for_programs`, about those that run in its
    /// terminals.
    pub(super) fn may_close_window(
        &mut self,
        asks_for_programs: bool,
        platform: &mut dyn Platform,
    ) -> bool {
        self.take_typed(platform);
        let goes = Goes::Window;
        if !self.settle_own(self.patience(), platform) {
            self.close_later(goes, platform);
            return false;
        }
        let may_end = !asks_for_programs || self.may_end_terminals(goes, platform);
        // What Git does ends in any case, but only the user can say that it may.
        let may_end = may_end && (!asks_for_programs || self.may_end_git(goes, platform));
        let close = may_end && self.may_close_all(platform);
        if close {
            self.end_git(goes);
        }
        if !close {
            let mut editor = self.editor.borrow_mut();
            editor.quitting = false;
            editor.updates.starts_again = false;
        }
        // What was saved, or could not be, shows in the others, too.
        if self.tell_others(platform) {
            self.keep_up();
        }
        close
    }

    /// Whether the window may close: every tab, and those that closed while
    /// their texts are still being written.
    pub(super) fn may_close_all(&mut self, platform: &mut dyn Platform) -> bool {
        self.follow_closing(None, platform);
        let all: Vec<u64> = self.tabs.iter().map(|tab| tab.id).collect();
        self.may_close_each(&all, platform)
    }

    /// Whether every one of the tabs with the numbers `tabs` may close, until a
    /// question is cancelled.
    fn may_close_each(&mut self, tabs: &[u64], platform: &mut dyn Platform) -> bool {
        tabs.iter().all(|id| {
            self.place_of_tab(*id).is_none_or(|index| {
                // A text on both sides is asked about once.
                !self.stands_for_text(index) || self.may_close(index, None, platform) != Leave::No
            })
        })
    }

    /// The window or its folder closes by itself once the files are there that
    /// the window still writes for a replacing. The panel, which says so, opens.
    pub(super) fn close_later(&mut self, goes: Goes, platform: &mut dyn Platform) {
        let mut editor = self.editor.borrow_mut();
        self.leaving = Some(match goes {
            Goes::Folder => Leaving::Folder,
            Goes::Window if std::mem::take(&mut editor.quitting) => {
                editor.quits_later = true;
                Leaving::Editor
            }
            Goes::Window => Leaving::Window,
        });
        drop(editor);
        self.show_lower(Lower::Search);
        // From now on it looks how far they are.
        platform.wake_after(Duration::ZERO);
    }

    /// What closes once the files of the window are there.
    pub(super) fn leaves(&self) -> Option<Goes> {
        match self.leaving? {
            Leaving::Window => Some(Goes::Window),
            Leaving::Editor => { self.editor.borrow().quits_later }.then_some(Goes::Window),
            Leaving::Folder => Some(Goes::Folder),
        }
    }

    /// Before `event` is handled: whoever goes on working with it keeps what
    /// waits for its files to close, and whoever does so in any window keeps all
    /// of them after Quit. Returns whether something was to close here.
    pub(super) fn stay(&mut self, event: &Event) -> bool {
        if !goes_on_working(event) {
            return false;
        }
        let mut editor = self.editor.borrow_mut();
        if std::mem::take(&mut editor.quits_later) {
            editor.updates.starts_again = false;
        }
        drop(editor);
        self.leaving.take().is_some()
    }

    /// Closes what waited for the files of the window, when they are there.
    /// Returns whether the window changed.
    pub(super) fn follow_leaving(&mut self, platform: &mut dyn Platform) -> bool {
        if self.leaving.is_none() || self.has_requests() {
            return false;
        }
        let quits = std::mem::take(&mut self.editor.borrow_mut().quits_later);
        match self.leaving.take() {
            Some(Leaving::Window) => platform.close_window(),
            Some(Leaving::Editor) if quits => drop(self.quit(platform)),
            Some(Leaving::Folder) => drop(self.close_folder(platform)),
            _ => {}
        }
        true
    }

    /// Removes tab `index` without a question; with `remember` its file is
    /// noted for Reopen Closed Tab. The tab used before becomes active.
    pub(super) fn remove(&mut self, index: usize, remember: bool) {
        let tab = self.take_out(index, remember);
        self.let_go(&tab);
    }

    /// Takes tab `index` out of the window, as [`Self::remove`] does, for the
    /// caller to let go of it.
    fn take_out(&mut self, index: usize, remember: bool) -> Tab {
        if self.tabs[index].bar.is_some() {
            self.remember_open_bar();
        }
        let active = self.tabs.active().map(|tab| tab.id);
        let tab = self.tabs.remove(index);
        {
            let doc = tab.doc();
            let view = doc.unread.is_none().then_some(&doc.view);
            self.jumps.closed(tab.id, doc.view.path.as_deref(), view);
        }
        if remember && let Some(record) = tab.record() {
            self.closed.retain(|closed| closed.path != record.path);
            self.closed.push(record);
        }
        if self.tabs.is_empty() {
            return tab;
        }
        let side = self.tabs.side();
        let reveals = self.tabs.row(side).reveals;
        self.activate(self.tabs.active_index());
        // The row of tabs stays where it is when the active one does, so
        // that several of the others can be closed one after the other.
        if self.tabs.active().map(|tab| tab.id) == active {
            self.tabs.row_mut(side).reveals = reveals;
        }
        tab
    }

    /// The editor keeps what outlives `tab`, which closed.
    fn let_go(&self, tab: &Tab) {
        self.editor.borrow_mut().keep(&tab.doc);
    }

    /// How the window is while nobody is typing in it; `None` when a box is
    /// open or a search field has the keys.
    fn rest(&self) -> Option<Rest> {
        let look = self.look();
        let active = self.tabs.active();
        let bar = active.and_then(|tab| tab.bar.as_ref());
        let is_typed_in = look.boxes.contains(&true) || bar.is_some_and(search::Bar::has_keys);
        let version = active.map(|tab| tab.doc().view.version());
        (!is_typed_in).then_some((self.uses, version, look))
    }

    /// Follows the texts of closed tabs that are still being written, waiting
    /// for them until `until` or, without that, to their ends: those that
    /// their files have by now go, and a tab whose text could not be saved
    /// comes back. Returns whether the window changed.
    pub(super) fn follow_closing(
        &mut self,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = false;
        for closing in std::mem::take(&mut self.closing) {
            let document = &closing.tab.doc;
            let is_saved = loop {
                // Where the file was opened again, that tab goes on with it.
                if Rc::strong_count(document) > 1 {
                    break Some(true);
                }
                let is_saved = self.written_by(document, until, platform);
                // The text changed since, as with a replacing in the folder.
                if is_saved != Some(false) || waits_since(&mut document.borrow_mut()).is_none() {
                    break is_saved;
                }
                self.write_soon(document, platform);
            };
            match is_saved {
                None => self.closing.push(closing),
                Some(true) => self.let_go(&closing.tab),
                Some(false) => {
                    self.bring_back(closing);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Lets go of `document` when only a tab that closed in this window shows
    /// it still and its text is written, for which it waits. Returns whether
    /// it did.
    pub(super) fn lets_go(&mut self, document: &Shared, platform: &mut dyn Platform) -> bool {
        let is_its = |closing: &Closing| Rc::ptr_eq(&closing.tab.doc, document);
        let goes = self.closing.iter().any(is_its)
            && self.written_by(document, None, platform) == Some(true);
        if goes {
            self.closing.retain(|closing| !is_its(closing));
        }
        goes
    }

    /// Brings back a tab whose text could not be saved after it had closed. It
    /// becomes the active one when the user did nothing in the window since,
    /// or when there is no other; a box that is open then stays open.
    fn bring_back(&mut self, closing: Closing) {
        let Closing {
            tab,
            side,
            before,
            rest,
        } = closing;
        let is_quiet = rest.is_some() && rest == self.rest();
        let path = tab.doc().view.path.clone();
        if let Some(path) = path {
            self.jumps.opened(tab.id, &path);
            self.closed.retain(|closed| closed.path != path);
        }
        let mut tabs = self.tabs[self.tabs.of(side)].iter();
        let last = tabs.rposition(|tab| before.contains(&tab.id));
        let place = last.map_or(0, |last| last + 1);
        let index = self.tabs.insert(side, place, tab);
        if is_quiet {
            self.activate(index);
        }
    }

    /// Close Tab: the active tab; without tabs the window.
    pub(super) fn close_active(&mut self, platform: &mut dyn Platform) -> bool {
        if self.tabs.is_empty() {
            platform.close_window();
            return false;
        }
        self.close(self.tabs.active_index(), platform)
    }

    /// Close Other Tabs: every tab beside the active one, until a question is
    /// cancelled. Those on the other side stay.
    pub(super) fn close_others(&mut self, platform: &mut dyn Platform) -> bool {
        let row = self.tabs.of(self.tabs.side());
        let others = row.filter(|index| *index != self.tabs.active_index());
        let others: Vec<u64> = others.map(|index| self.tabs[index].id).collect();
        self.close_every(|id| others.contains(&id), platform)
    }

    /// Close All Tabs: every tab, until a question is cancelled, and those that
    /// the session still has on a drive that is not there.
    pub(super) fn close_all(&mut self, platform: &mut dyn Platform) -> bool {
        self.unreached.tabs.clear();
        self.close_every(|_| true, platform)
    }

    /// Closes the tabs whose numbers `goes` lets go, the last one first, until
    /// one of them stays; together they wait as long as one.
    fn close_every(&mut self, goes: impl Fn(u64) -> bool, platform: &mut dyn Platform) -> bool {
        let until = self.patience();
        let mut changed = false;
        while let Some(last) = self.tabs.iter().rposition(|tab| goes(tab.id)) {
            if !self.close_by(last, until, platform) {
                break;
            }
            changed = true;
        }
        changed
    }

    /// Reopen Closed Tab: the file of the tab closed last that still opens, as
    /// it was in that tab.
    pub(super) fn reopen(&mut self, platform: &mut dyn Platform) -> bool {
        while let Some(tab) = self.closed.last().cloned() {
            if !(self.leads_away(&tab.path) || tab.path.exists()) {
                self.closed.pop();
                continue;
            }
            let is_open = self.find(&self.spelled(&tab.path)).is_some();
            let opened = self.open_path(tab.path.clone(), platform);
            // One that could not be read, or was open, is not tried again.
            self.closed.retain(|closed| closed.path != tab.path);
            if opened && !is_open {
                self.place_as(&tab);
            }
            return opened;
        }
        false
    }
}

#[cfg(test)]
mod tests;
