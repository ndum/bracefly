//! Opening files and folders in a window: from the tree, the lists and the dialogs
//! of the system, from the command line, and from later starts. A file that a tab
//! shows already is never opened a second time.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::document::{Document, Shared, Tab};
use super::preview::Preview;
use super::quick_open::HISTORY;
use super::session::TabRecord;
use super::sides::Side;
use super::unread::Wanted;
use super::{Keys, Workspace, editor};
use crate::editorconfig::Conventions;
use crate::file::file_key;
use crate::near;
use crate::reading::Unreadable;
use crate::ui::{Event, Platform};
use crate::view::TextView;

/// Why a file named from outside did not open.
#[derive(Debug)]
pub(super) enum Unopened {
    /// It cannot be read.
    Unreadable(Unreadable),
    /// It is not there, and neither is the folder to create it in.
    NoFolder,
}

impl Workspace {
    /// Has the cursor of the active tab and the top of its window stand where
    /// `tab` had them, once the text is there.
    pub(super) fn place_as(&mut self, tab: &TabRecord) {
        if let Some(shown) = self.tabs.active_mut() {
            shown.wanted = Some(Wanted::Tab(tab.clone()));
            shown.preview.mode = tab.preview;
            shown.take_place();
        }
    }

    /// Opens the file at `path`, named at the start, as a tab, which gets the
    /// keys, also after the folder it is in; a file that cannot be read is
    /// told once the window shows.
    pub(super) fn open_at_start(&mut self, path: &Path) {
        let mut conventions = self.conventions();
        if let Err(reason) = self.go_to_file(path, |window, path| {
            window.open_from_outside(path, &mut conventions)
        }) {
            self.unopened.push((editor::spelled(path), reason));
        }
    }

    /// Adds a tab for `path` from outside: the command line, Open with, a later
    /// start. A file that does not exist opens as an empty tab with that name,
    /// which the first save creates, when its folder exists.
    pub(super) fn open_from_outside(
        &mut self,
        path: &Path,
        conventions: &mut Conventions,
    ) -> Result<(), Unopened> {
        let missing = std::fs::symlink_metadata(path)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        if !missing {
            let opened = self.open_document(path, conventions);
            return opened.map_err(|error| Unopened::Unreadable(error.into()));
        }
        match path.parent() {
            Some(folder) if folder.is_dir() => {
                let shown = self.editor.borrow_mut().find_document(path);
                match shown {
                    Some(doc) => self.add(doc),
                    None => {
                        let properties = conventions.of(path);
                        let view = TextView::new_file(path.to_path_buf(), properties);
                        self.add_new(Document::new(view, None));
                    }
                }
                Ok(())
            }
            _ => Err(Unopened::NoFolder),
        }
    }

    /// What a box says about the file at `path`, which did not open for
    /// `reason`.
    pub(super) fn unopened_text(&self, path: &Path, reason: &Unopened) -> String {
        match reason {
            Unopened::Unreadable(reason) => self.unreadable(path, reason),
            Unopened::NoFolder => {
                let folder = path.parent().unwrap_or(Path::new("")).display();
                let english = format!("The folder {folder} does not exist.");
                let german = format!("Der Ordner {folder} existiert nicht.");
                let missing = self.language.pick(&english, &german);
                format!("{}: {missing}", path.display())
            }
        }
    }

    /// Adds a tab for `doc` after the active one and activates it.
    pub(super) fn add(&mut self, doc: Shared) {
        let side = self.tabs.side();
        let place = self.tabs.active_index() + 1 - self.tabs.of(side).start;
        self.add_at((side, place), doc);
    }

    /// Adds a tab for `doc` on a side, so many places from its start, and
    /// activates it.
    pub(super) fn add_at(&mut self, (side, place): (Side, usize), doc: Shared) {
        let id = self.editor.borrow_mut().next_id();
        if let Some(path) = &doc.borrow().view.path {
            self.jumps.opened(id, path);
        }
        let tab = Tab {
            id,
            doc,
            used: 0,
            bar: None,
            closed_bar: None,
            page: None,
            wanted: None,
            preview: Preview::default(),
        };
        let index = self.tabs.insert(side, place, tab);
        self.activate(index);
    }

    /// Adds a tab for `document`, which no tab shows yet, as [`Self::add`]
    /// does. It gets what is kept of its file since the last tab with it
    /// closed, now or once its text is there.
    pub(super) fn add_new(&mut self, mut document: Document) {
        let mut editor = self.editor.borrow_mut();
        document.view.share_clip(&editor.clip);
        document.reader = editor.reader.clone();
        document.followed = editor.followed.clone();
        if document.unread.is_none() {
            editor.give_back(&mut document, None);
        }
        let doc = Rc::new(RefCell::new(document));
        editor.add_document(&doc);
        drop(editor);
        self.add(doc);
    }

    /// Adds a tab for the file at `path`: the text that another window shows of
    /// it, at the start the one that an end without a goodbye left, or the
    /// file, which begins to be read now.
    ///
    /// # Errors
    ///
    /// As [`Document::open`].
    pub(super) fn open_document(
        &mut self,
        path: &Path,
        conventions: &mut Conventions,
    ) -> io::Result<()> {
        // Whoever has the word of the user for it asked before.
        if self.leads_away(path) {
            return Err(io::ErrorKind::NotFound.into());
        }
        let shown = self.editor.borrow_mut().find_document(path);
        match shown {
            Some(doc) => self.add(doc),
            None => {
                let (reader, has_steps) = {
                    let editor = self.editor.borrow();
                    (editor.reader.clone(), editor.keeps_steps(path))
                };
                let properties = conventions.of(path);
                let left = self.editor.borrow_mut().copies.take(path, &self.followed);
                self.add_new(match left {
                    Some(left) => Document::of_copy(left, properties, &reader)?,
                    None => Document::open(path, properties, &reader, has_steps)?,
                });
            }
        }
        self.closed.retain(|closed| closed.path != path);
        self.unreached.tabs.retain(|(_, tab)| tab.path != path);
        Ok(())
    }

    /// Makes tab `index` the active one; a box over the window, which was
    /// open for the tab active before, closes.
    pub(super) fn activate(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.chooser = None;
        self.recall = None;
        self.completing.end();
        if index != self.tabs.active_index() {
            // The tab left behind loses the focus and is saved.
            self.save_soon(self.tabs.active_index());
        }
        self.tabs.choose(index);
        self.uses += 1;
        self.tabs[index].used = self.uses;
        self.tabs.row_mut(self.tabs.side_of(index)).reveals = true;
        let path = self.tabs[index].doc().view.path.clone();
        if let Some(path) = path {
            self.note_used(path);
        }
    }

    /// Notes the file at `path` as the one used last, for quick open.
    pub(super) fn note_used(&mut self, path: PathBuf) {
        self.history.retain(|known| *known != path);
        self.history.insert(0, path);
        self.history.truncate(HISTORY);
    }

    /// Makes tab `index` the active one because the user chose it: its text
    /// gets the keys, which the tree or the panel may have had.
    pub(super) fn choose_tab(&mut self, index: usize) {
        self.activate(index);
        self.keys = Keys::Text;
    }

    /// The tab that shows the file at `path`, compared by the final path, so
    /// that two spellings of one file find the same tab. One on the side with
    /// the keys goes before one on the other.
    pub(super) fn find(&self, path: &Path) -> Option<usize> {
        let wanted = file_key(path)?;
        self.tab_where(|tab| tab.doc().key().is_some_and(|key| key == wanted))
    }

    /// Opens the file at `path` as [`Self::show_path`] does, or says why it
    /// cannot be read. Returns whether the window changed.
    pub(super) fn open_path(&mut self, path: &Path, platform: &mut dyn Platform) -> bool {
        if !self.may_follow(path, platform) {
            return false;
        }
        // Before anything takes the path for that of the file beside it.
        let shown = if near::means_another(path) {
            Err(io::ErrorKind::InvalidFilename.into())
        } else {
            self.show_path(path)
        };
        match shown {
            Ok(()) => true,
            Err(error) => {
                platform.show_error(&self.unreadable(path, &error.into()));
                false
            }
        }
    }

    /// Opens the file at `path` as a tab, or activates the tab that shows it
    /// already, and gives its text the keys.
    ///
    /// # Errors
    ///
    /// As [`Document::open`]; nothing has changed then.
    pub(super) fn show_path(&mut self, path: &Path) -> io::Result<()> {
        let mut conventions = self.conventions();
        self.go_to_file(path, |window, path| {
            window.open_document(path, &mut conventions)
        })?;
        // The rest of the event can be about its text, as when a press on the
        // status bar ends the name of a new file.
        self.follow_readings();
        Ok(())
    }

    /// Activates the tab that shows the file at `path` or has `open` add one, gives
    /// its text the keys and notes the file among those used last.
    ///
    /// # Errors
    ///
    /// As `open`; nothing has changed then.
    pub(super) fn go_to_file<E>(
        &mut self,
        path: &Path,
        open: impl FnOnce(&mut Self, &Path) -> Result<(), E>,
    ) -> Result<(), E> {
        let path = self.spelled(path);
        // `open` refuses one that leads away, and nothing else asks for it.
        let shown = if self.leads_away(&path) {
            None
        } else {
            self.finish_at(&path);
            self.find(&path)
        };
        match shown {
            Some(index) => self.activate(index),
            None => open(self, &path)?,
        }
        self.remember(&path);
        self.keys = Keys::Text;
        Ok(())
    }

    /// Open File: a file chosen in the system's dialog.
    pub(super) fn open_file(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(path) = platform.choose_file_to_open() else {
            return false;
        };
        self.follow_chosen(&path);
        self.open_path(&path, platform)
    }

    /// A folder to open from this window: in the window that shows it already,
    /// which can be this one and comes to the front, else in this window while
    /// it has none, else in a new window. Returns whether it opened here.
    pub(super) fn open_folder_window(&mut self, path: &Path, platform: &mut dyn Platform) -> bool {
        if !self.may_follow(path, platform) {
            return false;
        }
        let shown = self.editor.borrow().window_with_folder(path);
        match shown {
            Some(id) => {
                platform.raise_window(id);
                false
            }
            None if self.tree.is_none() => {
                self.open_folder(path);
                true
            }
            None => {
                let mut window = Self::with_editor(Rc::clone(&self.editor));
                window.open_folder(path);
                platform.open_window(Box::new(window), None);
                false
            }
        }
    }

    /// Folders and files dropped onto this window: files open here, a folder as
    /// Open opens it.
    pub(super) fn dropped(&mut self, paths: &[PathBuf], platform: &mut dyn Platform) -> bool {
        let mut changed = false;
        for path in paths {
            self.follow_chosen(path);
            changed |= if path.is_dir() {
                self.open_folder_window(path, platform)
            } else {
                self.open_path(path, platform)
            };
        }
        changed
    }

    /// Folders and files from outside: a folder as Open opens it, a file in the
    /// window of its folder or else the window used last, sent on there when
    /// that is another window; `wait` waits for the files' tabs. With `routed`,
    /// the files belong here. Without a path somebody started the editor that
    /// runs already, and sees its window.
    pub(super) fn open_paths(
        &mut self,
        paths: &[PathBuf],
        wait: Option<u64>,
        routed: bool,
        platform: &mut dyn Platform,
    ) -> bool {
        if paths.is_empty() {
            platform.raise_window(self.id);
        }
        let mut changed = false;
        let mut here = Vec::new();
        let mut elsewhere: Vec<(u64, Vec<PathBuf>)> = Vec::new();
        for path in paths {
            self.follow_chosen(path);
            if path.is_dir() && !routed {
                if self.open_folder_window(path, platform) {
                    platform.raise_window(self.id);
                    changed = true;
                }
                continue;
            }
            let target = if routed {
                self.id
            } else {
                self.editor.borrow().window_for_file(path, self.id)
            };
            if target == self.id {
                here.push(path.clone());
            } else {
                match elsewhere.iter_mut().find(|(id, _)| *id == target) {
                    Some((_, files)) => files.push(path.clone()),
                    None => elsewhere.push((target, vec![path.clone()])),
                }
            }
        }
        let sent = elsewhere.len();
        for (target, files) in elsewhere {
            platform.post_to_window(
                target,
                Event::OpenPaths {
                    paths: files,
                    wait,
                    routed: true,
                },
            );
            platform.raise_window(target);
        }
        let mut opened = Vec::new();
        let mut conventions = self.conventions();
        for path in here {
            let gone = self.go_to_file(&path, |window, path| {
                window.open_from_outside(path, &mut conventions)
            });
            match gone {
                Ok(()) => opened.push(Rc::clone(&self.tabs[self.tabs.active_index()].doc)),
                Err(reason) => {
                    let path = editor::spelled(&path);
                    platform.show_error(&self.unopened_text(&path, &reason));
                }
            }
            changed = true;
        }
        if !opened.is_empty() || routed {
            platform.raise_window(self.id);
        }
        // A file that could not be open holds up no waiting tool.
        if let Some(wait) = wait {
            self.editor
                .borrow_mut()
                .note_wait(wait, &opened, sent, routed);
        }
        changed
    }

    /// Open (Ctrl+O, ⌘ O): a folder, or on macOS also a file, chosen in the
    /// system's dialog.
    pub(super) fn open_chosen(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(path) = platform.choose_to_open() else {
            return false;
        };
        self.follow_chosen(&path);
        if path.is_dir() {
            self.open_folder_window(&path, platform)
        } else {
            self.open_path(&path, platform)
        }
    }

    /// Notes `path` among the folders and files opened last, for the page of an
    /// empty window.
    pub(super) fn remember(&self, path: &Path) {
        self.editor.borrow_mut().remember(path);
    }
}
