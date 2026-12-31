//! Saving. A file is saved automatically a pause after its text last changed
//! ([`super::pause`]), and when the window or its tab loses the focus. The
//! write runs in the background on a snapshot of the text; what has to know how
//! it ended, as closing a tab does ([`super::closing`]), waits for it. With
//! automatic saving switched off nothing is saved by itself. A failed save
//! shows a bar above the text ([`super::notice`]), marks the tab, and stops
//! automatic saving for the file until a save of it succeeds.
//!
//! A text that its encoding cannot hold is not saved until it can, and one that
//! is locked ([`super::locks`]) not at all. Save As writes the text under
//! another name first and gives its tab that name once the file has it. Every
//! save tidies the text first where `.editorconfig` asks for it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::document::{Document, Saving, Shared};
use super::outside::{self, Outside};
use super::pause::Unsaved;
use super::{Workspace, editor, notice};
use crate::chronicle::{self, Former};
use crate::file::{Lock, TextFile, WriteError};
use crate::panics;
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::system_error::SystemError;
use crate::ui::{Event, Language, Platform};
use crate::work::Work;

/// Why a text does not get the name `path`: another tab has it, which would
/// give one file two texts.
pub(super) fn has_a_tab(path: &Path, language: Language) -> String {
    let refused = language.pick(
        "The file is open in another tab. Close that tab first, or choose another name.",
        "Die Datei ist in einem anderen Tab geöffnet. Zuerst diesen Tab schließen oder einen \
         anderen Namen wählen.",
    );
    format!("{}: {refused}", path.display())
}

/// Whatever the write of `doc` in the background tells at its end no longer
/// counts. A change of the file that was reported meanwhile is checked now.
fn forget_saving(doc: &mut Document) {
    doc.saving = None;
    doc.again = false;
    outside::check_again(doc);
}

/// The text of the file at `path` that is about to be written over, for the local
/// history; nothing without a file, or for one that is not kept.
pub(super) fn former_text(path: &Path) -> Vec<Former> {
    let read = || {
        let stamp = FileStamp::of(path).ok()?;
        let file = std::fs::read(path).ok()?;
        let file = TextFile::decode(&file).ok().filter(|file| !file.lossy)?;
        Some(Former {
            text: file.text,
            since: stamp.modified,
            is_own: false,
        })
    };
    let is_small = std::fs::metadata(path).is_ok_and(|found| found.len() <= 1 << 22);
    is_small.then(read).flatten().into_iter().collect()
}

/// `text` for the local history, as the editor saved it into a file that has
/// `stamp` since; `None` for a write that another one overtook.
fn saved_text(text: &Rope, stamp: Option<FileStamp>) -> Option<Former> {
    let stamp = stamp.filter(|_| chronicle::has_room_for(text))?;
    Some(Former {
        text: text.clone(),
        since: stamp.modified,
        is_own: true,
    })
}

/// Whether the text of `doc` must not be written into its file, because bytes
/// of the file would be lost or there is no text at all; the bar then tells
/// why.
fn loses_bytes(doc: &mut Document) -> bool {
    let lock = doc.locked();
    let is_lossy = matches!(lock, Some(Lock::Lossy | Lock::NotText | Lock::Unread));
    is_lossy && doc.refuses()
}

/// Since when the text of `doc` waits to be saved, by itself or not; `None`
/// when it has no changes to save or something is in the way.
pub(super) fn waits_since(doc: &mut Document) -> Option<Unsaved> {
    if !doc.view.modified {
        // The character that the encoding lacks is gone again.
        doc.failure
            .take_if(|failure| matches!(failure, WriteError::Lacking(_)));
        return None;
    }
    let may_write = match &doc.failure {
        None => true,
        // With the next change it can be gone.
        Some(WriteError::Lacking(_)) => true,
        // It waits for the user.
        Some(_) => false,
    };
    let is_free = doc.view.path.is_some()
        && doc.saving.is_none()
        // What another program did waits for the user, too.
        && doc.outside.is_none()
        && doc.lock.is_none();
    doc.unsaved.filter(|_| may_write && is_free)
}

impl Workspace {
    /// Marks tab `index` as due to be saved now, after a loss of focus.
    pub(super) fn save_soon(&self, index: usize) {
        let is_automatic = self.settings().save_pause().is_some();
        if let Some(tab) = self.tabs.get(index).filter(|_| is_automatic) {
            let mut doc = tab.doc_mut();
            if doc.view.modified {
                doc.unsaved = Some(Unsaved::at_once(doc.unsaved, Instant::now()));
            }
        }
    }

    /// Starts the writes that are due: a file with unsaved changes after the
    /// pause, unless [`waits_since`] says that it is not to be saved. Returns
    /// whether a text changed with that, and how long until the next one is
    /// due.
    pub(super) fn schedule_saves(&self, platform: &mut dyn Platform) -> (bool, Option<Duration>) {
        let now = Instant::now();
        let pause = self.settings().save_pause();
        let (mut changed, mut next) = (false, None::<Duration>);
        for index in 0..self.tabs.len() {
            let (since, length) = {
                let mut doc = self.tabs[index].doc_mut();
                (waits_since(&mut doc), doc.view.text.len_bytes())
            };
            let (Some(since), Some(pause)) = (since, pause) else {
                continue;
            };
            let due = since.due(length, pause);
            if due <= now {
                changed |= self.start_save(index, platform);
            } else {
                let wait = due - now;
                next = Some(next.map_or(wait, |next| next.min(wait)));
            }
        }
        (changed, next)
    }

    /// Writes the text of tab `index` in the background, as
    /// [`Self::write_soon`] does.
    pub(super) fn start_save(&self, index: usize, platform: &mut dyn Platform) -> bool {
        let tab = self.tabs.get(index);
        tab.is_some_and(|tab| self.write_soon(&tab.doc, platform))
    }

    /// Writes the text of `document` in the background; when a write of it
    /// runs, once that one has ended. Returns whether the text changed, because
    /// it is tidied for the file first.
    pub(super) fn write_soon(&self, document: &Shared, platform: &mut dyn Platform) -> bool {
        let mut doc = document.borrow_mut();
        let Some(path) = doc.view.path.clone() else {
            return false;
        };
        if loses_bytes(&mut doc) {
            return false;
        }
        if self.leads_away(&path) {
            outside::note_gone(&mut doc);
            return false;
        }
        if doc.saving.is_some() {
            doc.again = true;
            return false;
        }
        let (writer, number, keeper) = {
            let mut editor = self.editor.borrow_mut();
            (
                editor.writer(platform),
                editor.next_write(),
                editor.keeper(),
            )
        };
        let changed = doc.tidy();
        let file = doc.view.text_file();
        let version = doc.view.version();
        let known = doc.known();
        let mut texts = doc.take_former();
        let writes_over = std::mem::take(&mut doc.writes_over) && keeper.keeps();
        let write = move |_: &_| {
            if writes_over {
                texts.extend(former_text(&path));
            }
            let written = writer.write(&file, &path, number, Some(known));
            // Whoever waits for the write has the history as well. Nothing that
            // is wrong with that is wrong with the save.
            let _ = panics::contained(|| {
                texts.extend(saved_text(
                    &file.text,
                    written.as_ref().ok().copied().flatten(),
                ));
                keeper.keep(&path, &texts);
            });
            written
        };
        let (work, task) = Work::prepared(0, write);
        doc.last_write = Some(number);
        doc.saving = Some(Saving {
            number,
            window: self.id,
            version,
            work,
        });
        doc.unsaved = None;
        drop(doc);
        platform.run_in_background(Box::new(move || {
            task();
            Some(Event::Saved { number })
        }));
        changed
    }

    /// The end of write `number` in the background, for whichever window shows
    /// the file now; returns whether the window changed.
    pub(super) fn saved(&self, number: u64, platform: &mut dyn Platform) -> bool {
        // One that a window waited for is noted already.
        let document = self.editor.borrow().document_saving(number);
        let Some(document) = document else {
            return false;
        };
        self.note_end(&document, platform);
        true
    }

    /// Notes what came of the write of `document`, if that has ended, and
    /// begins the next one when that was asked for meanwhile.
    fn note_end(&self, document: &Shared, platform: &mut dyn Platform) {
        let again = {
            let mut doc = document.borrow_mut();
            let Some(saving) = doc.saving.take() else {
                return;
            };
            let outcome = match saving.work.end() {
                Ok(outcome) => outcome,
                Err(work) => {
                    doc.saving = Some(Saving { work, ..saving });
                    return;
                }
            };
            // Without a stamp a newer write wrote the file and tells its own
            // end.
            if outcome != Ok(None) {
                doc.note_write(saving.version, outcome);
            }
            std::mem::take(&mut doc.again)
        };
        if again {
            self.write_soon(document, platform);
        }
        // A change reported during the write is checked now that the write's
        // stamp is known.
        outside::check_again(&mut document.borrow_mut());
    }

    /// Saves the text of `document` and waits for that until `until` or,
    /// without that, to its end. Returns whether the file has the text then, or
    /// `None` while it is still being written. A failure shows on the bar, and
    /// so does what another program did to the file since.
    pub(super) fn save_by(
        &self,
        document: &Shared,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let is_under_way = {
            let doc = document.borrow();
            let saving = doc.saving.as_ref();
            saving.is_some_and(|saving| saving.version == doc.view.version())
        };
        if !is_under_way {
            self.write_soon(document, platform);
        }
        self.written_by(document, until, platform)
    }

    /// Waits for the writes of `document` that are under way until `until`
    /// or, without that, to their ends; returns what [`Self::save_by`] does.
    pub(super) fn written_by(
        &self,
        document: &Shared,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        loop {
            {
                let doc = document.borrow();
                let Some(saving) = &doc.saving else {
                    return Some(!doc.view.modified);
                };
                if !saving.work.wait(until) {
                    return None;
                }
            }
            self.note_end(document, platform);
        }
    }

    /// The window closed: nobody is told any more of the end of a write that
    /// it began and that no later one made up for. The windows that show the
    /// file save what is left to save.
    pub(super) fn give_up_saves(&self, platform: &mut dyn Platform) {
        let documents = self.editor.borrow().documents_saved_by(self.id);
        if documents.is_empty() {
            return;
        }
        for document in documents {
            let mut doc = document.borrow_mut();
            forget_saving(&mut doc);
            if doc.view.modified {
                doc.wait_for_pause();
            }
        }
        let others = self.editor.borrow().other_windows(self.id);
        for window in others {
            platform.post_to_window(window, Event::TextsChanged);
        }
    }

    /// Save: every tab with unsaved changes, a new text after its name in the
    /// system's dialog. A file that another program changed or removed is
    /// written only from the active tab, and even without changes. Returns
    /// whether the window changed.
    pub(super) fn save_all(&mut self, platform: &mut dyn Platform) -> bool {
        let mut changed = false;
        for index in 0..self.tabs.len() {
            let (outside, modified, has_path) = {
                let doc = self.tabs[index].doc();
                (doc.outside, doc.view.modified, doc.view.path.is_some())
            };
            if let Some(outside) = outside {
                let wanted = modified || outside == Outside::Gone;
                if index == self.tabs.active_index() && wanted {
                    self.write_back(index, platform);
                    changed = true;
                }
                continue;
            }
            // One that is formatted first is saved then, and one on both sides
            // once.
            if !modified
                || self.formats_first(&self.tabs[index].doc)
                || !self.stands_for_text(index)
            {
                continue;
            }
            if has_path {
                changed |= self.start_save(index, platform);
            } else {
                self.activate(index);
                self.save_as(index, platform);
                changed = true;
            }
        }
        changed
    }

    /// After `event`: brings what other programs gave the open files into the
    /// local history, has that tidied when it is time, and tells what could not be
    /// deleted.
    pub(super) fn follow_history(&self, event: &Event, platform: &mut dyn Platform) {
        for tab in self.tabs.iter() {
            let mut doc = tab.doc_mut();
            let texts = doc.take_found();
            if texts.is_empty() {
                continue;
            }
            let (keeper, path) = (self.editor.borrow().keeper(), doc.view.path.clone());
            drop(doc);
            if let Some(path) = path.filter(|_| keeper.keeps()) {
                platform.run_in_background(Box::new(move || {
                    keeper.keep(&path, &texts);
                    Some(Event::Tick)
                }));
            }
        }
        let chronicle = self.editor.borrow().chronicle.clone();
        if let Some(error) = chronicle.take_trouble() {
            let failed = self.language.pick(
                "The local history could not be deleted completely",
                "Der lokale Verlauf konnte nicht vollständig gelöscht werden",
            );
            platform.show_error(&SystemError::from(error).after(&failed, self.language));
        }
        // After a save or when the user goes elsewhere there is time for it, also
        // for what was kept before the setting was switched off.
        let is_time = matches!(event, Event::Saved { .. } | Event::Focus(false));
        if is_time && chronicle.wants_tidying() {
            platform.run_in_background(Box::new(move || {
                chronicle.tidy();
                None
            }));
        }
    }

    /// The path that the dialog of Save As starts with: that of the file, or
    /// for a new text its name in the folder of the window.
    fn suggested_path(&self, document: &Document) -> PathBuf {
        let view = &document.view;
        view.path.clone().unwrap_or_else(|| {
            let root = self.tree.as_ref().map(|tree| tree.root.as_path());
            root.unwrap_or(Path::new(""))
                .join(document.name(self.language))
        })
    }

    /// Save As, also for a text without a file: writes the text of tab `index`
    /// under a name that the user chooses, which the tab has from then on. A
    /// failure is told in a box and changes nothing, and so is the choice of a
    /// file that another tab shows, which would have two texts then. Returns
    /// whether the text is in its file.
    pub(super) fn save_as(&mut self, index: usize, platform: &mut dyn Platform) -> bool {
        let document = Rc::clone(&self.tabs[index].doc);
        let lock = document.borrow().locked();
        if matches!(lock, Some(Lock::NotText | Lock::Own | Lock::Unread)) {
            return false;
        }
        // Saving can tidy a text, which would break a file that is none.
        if document.borrow().is_made_text() {
            document.borrow_mut().refuses();
            return false;
        }
        let suggested = self.suggested_path(&document.borrow());
        let every_file = self.language.pick("All Files", "Alle Dateien");
        let Some(path) = platform.choose_file_to_save(&suggested, &every_file) else {
            return false;
        };
        self.follow_chosen(&path);
        let path = editor::spelled(&path);
        self.finish_at(&path);
        let shown = self.editor.borrow_mut().find_document(&path);
        if let Some(shown) = shown {
            if Rc::ptr_eq(&shown, &document) {
                // Its own file: that is a save.
                self.write_back(index, platform);
                return self.written_by(&document, None, platform) == Some(true);
            }
            if !self.lets_go(&shown, platform) {
                platform.show_error(&has_a_tab(&path, self.language));
                return false;
            }
        }
        let (writer, number) = {
            let mut editor = self.editor.borrow_mut();
            (editor.writer(platform), editor.next_write())
        };
        let properties = self.conventions().of(&path);
        let view = document.borrow().view_for(&path, properties);
        // The dialog has asked before it takes the name of a file. What stood in
        // that goes into the history.
        let keeper = self.editor.borrow().keeper();
        let mut texts = if keeper.keeps() {
            former_text(&path)
        } else {
            Vec::new()
        };
        match writer.write(&view.text_file(), &path, number, None) {
            Ok(stamp) => {
                let stamp = stamp.or_else(|| FileStamp::of(&path).ok());
                texts.extend(saved_text(&view.text, stamp));
                keeper.keep(&path, &texts);
                document.borrow_mut().saved_as(view, stamp);
                self.remember(&path);
                self.note_used(path);
                true
            }
            Err(error) => {
                let reason = notice::reason(&error, self.language);
                platform.show_error(&format!("{}: {reason}", path.display()));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
