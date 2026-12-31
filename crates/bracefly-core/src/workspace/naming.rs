//! The commands that change the entries of the file tree. New File and New
//! Folder type the name into a new first row of the chosen folder, Rename into
//! the chosen row: Enter keeps the name, Escape drops it, and a click or a
//! command elsewhere keeps a valid name and drops any other. Delete moves the
//! chosen entry to the system's trash without a question, as Finder and
//! Explorer do; the trash is the undo. Where Windows has none, it asks itself
//! before it deletes for good.
//!
//! Before an entry moves, the texts of its files that have unsaved changes or a
//! running write are written at once through the editor's writer, whose lock
//! makes every older write of the old path skip. With automatic saving switched
//! off, a rename leaves unsaved changes unsaved. A file that another program
//! changed or removed is never written here: it moves as it is, and its tab
//! keeps its text and its bar. Renaming moves the texts with their files in
//! every window, and the trash closes the tabs of this one whose texts it has.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::document::{Document, Shared};
use super::fields::{self, Edited, TextPlaces};
use super::input::Input;
use super::overlay::row_height;
use super::saving::has_a_tab;
use super::search::edits_text;
use super::tree::{Tree, moved_path};
use super::{Keys, Workspace, outside};
use crate::file::file_key;
use crate::frame::{Fill, Frame, Layer, Quad, Rect, Viewport};
use crate::near;
use crate::spelling::{composed, is_same};
use crate::system_error::SystemError;
use crate::ui::{Command, Event, Key, Language, MouseAction, Platform};
use crate::view::TextView;

/// What the name field is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Naming {
    NewFile,
    NewFolder,
    Rename,
}

/// The name field: a row of the tree where a name is typed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Field {
    pub(super) naming: Naming,
    /// The folder a new entry goes into, or the entry to rename.
    pub(super) target: PathBuf,
    /// The row of the tree that shows the field.
    pub(super) row: usize,
    /// The name typed so far.
    input: Input,
    /// Whether the name cannot be used: not valid on both systems, or
    /// taken in its folder.
    pub(super) invalid: bool,
}

impl Field {
    /// A field for `naming` that starts with `name`; renaming selects the
    /// name without its extension, as Explorer and VS Code do.
    fn new(naming: Naming, target: PathBuf, row: usize, name: &str) -> Self {
        let mut input = Input::starting_with(name);
        let name = input.text();
        if let Some(dot) = name.rfind('.').filter(|dot| *dot > 0) {
            input.move_to(0, false);
            input.move_to(name[..dot].chars().count(), true);
        }
        let mut field = Self {
            naming,
            target,
            row,
            input,
            invalid: false,
        };
        field.check();
        field
    }

    /// The field that is typed in.
    pub(super) const fn input_mut(&mut self) -> &mut Input {
        &mut self.input
    }

    /// The name typed so far.
    pub(super) fn text(&self) -> String {
        self.input.text()
    }

    /// Hands `event` to the text of the field; returns whether the window
    /// changed.
    fn edit(&mut self, event: &Event, platform: &mut dyn Platform) -> bool {
        let edited = fields::edit_line(&mut self.input, event, platform);
        if edited == Some(Edited::Text) {
            self.check();
        }
        matches!(edited, Some(Edited::Text | Edited::Caret))
    }

    /// The path that the entry gets with the name.
    fn destination(&self) -> Option<PathBuf> {
        let folder = match self.naming {
            Naming::Rename => self.target.parent()?,
            Naming::NewFile | Naming::NewFolder => &self.target,
        };
        Some(folder.join(self.text()))
    }

    /// Notes whether the name can be used; an empty name is not marked.
    fn check(&mut self) {
        let name = self.text();
        self.invalid = !name.is_empty() && (!valid_name(&name) || self.taken());
    }

    /// Whether another entry of the folder has the name already; an entry
    /// renamed to its own name clashes with nothing, and in another case only
    /// where the folder has an entry for each.
    fn taken(&self) -> bool {
        let name = self.text();
        if self.naming == Naming::Rename
            && let Some(own) = self.target.file_name().map(OsStr::to_string_lossy)
            && composed(&own).to_lowercase() == composed(&name).to_lowercase()
        {
            return !is_same(&own, &name)
                && self
                    .target
                    .parent()
                    .is_some_and(|folder| has(folder, &name));
        }
        self.destination()
            .is_some_and(|destination| destination.symlink_metadata().is_ok())
    }
}

/// Whether `folder` lists an entry spelled `name`.
fn has(folder: &Path, name: &str) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|entry| is_same(&entry.file_name().to_string_lossy(), name))
        })
    })
}

/// Whether `name` can name a file or folder on both systems: not empty, not `.`
/// or `..`, without a separator, a control character or a character that
/// Windows forbids, not ending in a dot or a space, and not a device name of
/// Windows, also with an extension.
pub(super) fn valid_name(name: &str) -> bool {
    const FORBIDDEN: &[char] = &['/', '\\', '<', '>', ':', '"', '|', '?', '*'];
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|character| character.is_control() || FORBIDDEN.contains(&character))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    let numbered = (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.chars().count() == 4
        && stem
            .chars()
            .last()
            .is_some_and(|last| last.is_ascii_digit() || "¹²³".contains(last));
    !(numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL"))
}

/// The messages of the commands, in English and German.
struct Texts {
    create_file: String,
    create_folder: String,
    rename: String,
    trash: String,
    unsaved: String,
}

fn texts(language: Language) -> Texts {
    let text = |english: &str, german: &str| language.pick(english, german).into_owned();
    Texts {
        create_file: text(
            "The file could not be created:",
            "Die Datei konnte nicht erstellt werden:",
        ),
        create_folder: text(
            "The folder could not be created:",
            "Der Ordner konnte nicht erstellt werden:",
        ),
        rename: text(
            "The item could not be renamed:",
            "Das Element konnte nicht umbenannt werden:",
        ),
        trash: text(
            "The item could not be moved to the trash:",
            "Das Element konnte nicht in den Papierkorb verschoben werden:",
        ),
        unsaved: text(
            "An open file in this folder contains changes that could not be saved. The operation \
             was cancelled.",
            "Eine geöffnete Datei in diesem Ordner enthält Änderungen, die nicht gespeichert \
             werden konnten. Der Vorgang wurde abgebrochen.",
        ),
    }
}

/// What a box says of a file that could not be made because of `error`.
pub(super) fn not_created(error: io::Error, language: Language) -> String {
    SystemError::from(error).after(&texts(language).create_file, language)
}

/// Lets those of `paths` that lie at or below `from` follow the entry there,
/// which moved to `to`.
fn follow_move<'a>(paths: impl IntoIterator<Item = &'a mut PathBuf>, from: &Path, to: &Path) {
    for path in paths {
        if let Some(moved) = moved_path(path, from, to) {
            *path = moved;
        }
    }
}

impl Workspace {
    /// New File and New Folder: a name field as the first row of the chosen
    /// folder, or with the text focused of the active file's folder; New File
    /// without a folder opens a new text.
    pub(super) fn begin_new(
        &mut self,
        naming: Naming,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.tree.is_none() {
            if naming == Naming::NewFile {
                let properties = self.conventions().without_file();
                self.add_new(Document::new(TextView::without_file(properties), None));
                self.keys = Keys::Text;
                return true;
            }
            platform.show_info(&self.language.pick(
                "No folder is open. Open a folder first.",
                "Es ist kein Ordner geöffnet. Zuerst einen Ordner öffnen.",
            ));
            return false;
        }
        let shown = Self::tree_rows(viewport);
        if self.keys != Keys::Tree {
            self.reveal_active(shown);
        }
        let folder = self.tree.as_ref().map(Tree::folder_for_new);
        if folder.is_some_and(|folder| !self.may_follow(&folder, platform)) {
            return false;
        }
        let Some(tree) = &mut self.tree else {
            return false;
        };
        tree.visible = true;
        self.changes.is_open = false;
        let folder = tree.folder_for_new();
        let row = tree.add_new_row(&folder, naming == Naming::NewFolder, shown);
        self.field = Some(Field::new(naming, folder, row, ""));
        self.keys = Keys::Tree;
        true
    }

    /// Rename (Shift+F6, ⇧ F6): a name field on the chosen row, or with the
    /// text focused on the row of the active file.
    pub(super) fn begin_rename(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.choose_entry(viewport, platform) {
            return false;
        }
        let Some(tree) = &mut self.tree else {
            return false;
        };
        let Some(row) = tree.rows.get(tree.chosen).filter(|row| row.depth > 0) else {
            return false;
        };
        self.field = Some(Field::new(
            Naming::Rename,
            row.path.clone(),
            tree.chosen,
            &row.name,
        ));
        tree.visible = true;
        self.changes.is_open = false;
        self.keys = Keys::Tree;
        true
    }

    /// Where the active tab's file lies in the tree, whether its row shows or
    /// not; `None` for a file outside the folder and for a text without one.
    pub(super) fn active_in_tree(&self) -> Option<PathBuf> {
        let root = &self.tree.as_ref()?.root;
        let own = self.active_path()?;
        let rest = below(&own, root).or_else(|| below(&real(&own)?, &real(root)?))?;
        Some(if rest.as_os_str().is_empty() {
            root.clone()
        } else {
            root.join(rest)
        })
    }

    /// Whether Rename and Move to Trash have an entry to work on: the chosen
    /// one of the tree while that has the keys, else the file of the active
    /// tab, if the folder has it.
    pub(super) fn has_entry(&self) -> bool {
        if self.keys == Keys::Tree {
            let tree = self.tree.as_ref();
            let row = tree.and_then(|tree| tree.rows.get(tree.chosen));
            return row.is_some_and(|row| row.depth > 0);
        }
        self.active_in_tree().is_some()
    }

    /// Chooses the file of the active tab in the tree, unless the tree has the keys and with
    /// them an entry of its own. When the folder does not have that file, it says so and
    /// returns `false`.
    fn choose_entry(&mut self, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        let is_there = self.keys == Keys::Tree || self.reveal_active(Self::tree_rows(viewport));
        if !is_there {
            self.tell_outside(platform);
        }
        is_there
    }

    /// Says why they do nothing with the file of the active tab.
    fn tell_outside(&self, platform: &mut dyn Platform) {
        let name = self.active_path();
        let name = name.as_deref().and_then(Path::file_name);
        let Some(name) = name.map(OsStr::to_string_lossy) else {
            return;
        };
        let english = format!(
            "{name} is not in the open folder and cannot be renamed or moved to the trash here."
        );
        let german = format!(
            "{name} liegt nicht im geöffneten Ordner und kann hier weder umbenannt noch in den \
             Papierkorb verschoben werden."
        );
        platform.show_info(&self.language.pick(&english, &german));
    }

    /// Whether the height `y` over the tree is that of the name field.
    pub(super) fn is_over_name(&self, y: f32, viewport: &Viewport) -> bool {
        let row = self.field.as_ref().map(|field| field.row);
        row.is_some() && row == self.tree_row_at(y, viewport)
    }

    /// Chooses the row of the active tab's file, opening the folders down to
    /// it; returns whether the tree has it.
    fn reveal_active(&mut self, shown: usize) -> bool {
        let Some(place) = self.active_in_tree() else {
            return false;
        };
        self.tree
            .as_mut()
            .is_some_and(|tree| tree.reveal(&place, shown))
    }

    /// An event while the name field is open; `None` lets the event go on
    /// as usual, after the field has ended where the event leaves it.
    pub(super) fn field_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let field = self.field.as_mut()?;
        match event {
            Event::Key { key, .. } => match key {
                Key::Enter if field.text().is_empty() => {
                    Some(self.end_field(false, viewport, platform))
                }
                Key::Enter => {
                    // Another program can have taken the name since it was
                    // typed. An unusable one stays in the field, marked red.
                    let was_invalid = field.invalid;
                    field.check();
                    if field.invalid {
                        return Some(!was_invalid);
                    }
                    Some(self.end_field(true, viewport, platform))
                }
                Key::Escape => Some(self.end_field(false, viewport, platform)),
                _ => Some(field.edit(event, platform)),
            },
            Event::Text(_)
            | Event::Command(
                Command::Cut
                | Command::Copy
                | Command::Paste
                | Command::SelectAll
                | Command::Undo
                | Command::Redo,
            ) => Some(field.edit(event, platform)),
            // The other commands of a text wait, and Home, End and the Page
            // keys of macOS have nothing to scroll here.
            Event::Command(command) if edits_text(*command) || command.list_key().is_some() => {
                Some(false)
            }
            Event::Command(_)
            | Event::ContextMenu(_)
            | Event::MiddlePress { .. }
            | Event::Dropped(_) => {
                self.end_field(true, viewport, platform);
                None
            }
            Event::Mouse {
                action: MouseAction::Press { clicks },
                x,
                y,
                ..
            } => {
                if *x >= self.tree_width(viewport) {
                    self.end_field(true, viewport, platform);
                    return None;
                }
                let row = self.tree_row_at(*y, viewport);
                if row.is_some() && row == self.field.as_ref().map(|field| field.row) {
                    return Some(false);
                }
                // The press chooses its row after the field has ended, by
                // its path, since ending the field changes the rows.
                let tree = self.tree.as_ref()?;
                let pressed = row.map(|index| tree.rows[index].path.clone());
                self.end_field(true, viewport, platform);
                let index = pressed.and_then(|path| {
                    self.tree
                        .as_ref()
                        .and_then(|tree| tree.rows.iter().position(|row| row.path == path))
                });
                Some(match index {
                    Some(index) => self.click_row(index, *clicks, viewport, platform),
                    None => true,
                })
            }
            Event::Mouse { .. } => Some(false),
            // The wheel and the key for the menus; news does not come here.
            _ => None,
        }
    }

    /// Ends the name field: with `keep` a usable name is carried out, any
    /// other dropped. Returns whether the window changed.
    pub(super) fn end_field(
        &mut self,
        keep: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(mut field) = self.field.take() else {
            return false;
        };
        let shown = Self::tree_rows(viewport);
        let name = field.text();
        // Another program can have taken the name since it was typed.
        field.check();
        // A link can have come into the way since the field opened.
        let is_away = || { field.target.parent() }.is_some_and(|folder| self.leads_away(folder));
        if !keep || name.is_empty() || field.invalid || is_away() {
            if let Some(tree) = &mut self.tree {
                tree.rebuild();
            }
            return true;
        }
        let texts = texts(self.language);
        match field.naming {
            Naming::NewFile => {
                let path = field.target.join(&name);
                let created = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path);
                if let Some(tree) = &mut self.tree {
                    tree.rebuild();
                    tree.choose_path(&path, shown);
                }
                match created {
                    Ok(_) => {
                        self.open_path(&path, platform);
                    }
                    Err(error) => platform.show_error(&not_created(error, self.language)),
                }
            }
            Naming::NewFolder => {
                let path = field.target.join(&name);
                let created = std::fs::create_dir(&path);
                if let Some(tree) = &mut self.tree {
                    tree.rebuild();
                    tree.choose_path(&path, shown);
                }
                if let Err(error) = created {
                    let error = SystemError::from(error);
                    platform.show_error(&error.after(&texts.create_folder, self.language));
                }
            }
            Naming::Rename => self.rename(&field.target, &name, shown, platform),
        }
        true
    }

    /// Renames the entry at `from` to `name` in its folder; the tabs of its
    /// files, the lists of recent and closed files, the replacings that can
    /// be taken back and the open folders follow it.
    fn rename(&mut self, from: &Path, name: &str, shown: usize, platform: &mut dyn Platform) {
        // The files that a replacing writes are renamed after it.
        self.finish_at(from);
        let texts = texts(self.language);
        // The same name in the spelling of the disk stays as it is.
        let own = from.file_name().map(OsStr::to_string_lossy);
        let is_own = own.is_some_and(|own| is_same(&own, name));
        let other = from.parent().map(|folder| folder.join(name));
        let Some(to) = (if is_own {
            Some(from.to_path_buf())
        } else {
            other
        }) else {
            return;
        };
        let moved = self.documents_at(from);
        // Whoever renames a link asks for nothing behind it.
        let key = (!self.leads_away(from)).then(|| file_key(from)).flatten();
        let is_automatic = self.settings().save_pause().is_some();
        // A tab whose file is gone still has its name.
        let is_near = !self.leads_away(&to);
        let other = { self.editor.borrow() }.document_at(&to, |_| is_near);
        let has_other = other.is_some_and(|other| {
            let mut own = moved.iter();
            !own.any(|(document, _)| Rc::ptr_eq(document, &other))
        });
        let outcome = if to == from {
            Ok(())
        } else if has_other {
            Err(has_a_tab(&to, self.language))
        } else if !self.write_first(&moved, is_automatic, platform) {
            Err(texts.unsaved)
        } else {
            let renamed = if near::means_another(from) {
                Err(SystemError::InvalidName)
            } else {
                platform.rename(from, &to)
            };
            renamed.map_err(|error| error.after(&texts.rename, self.language))
        };
        if let Err(message) = &outcome {
            platform.show_error(message);
        } else {
            let mut conventions = self.conventions();
            for (document, rest) in moved {
                let mut doc = document.borrow_mut();
                let path = join(&to, &rest);
                let properties = conventions.of(&path);
                doc.view.set_path(path, properties);
                doc.note_end();
                doc.told = None;
            }
            let mut editor = self.editor.borrow_mut();
            editor.replacings.moved(from, &to);
            // Whatever is kept of a file behind a link stays where that is.
            if is_near {
                editor.keep_moved(from, &to);
            }
            editor.breakpoints.moved(from, &to);
            follow_move(&mut editor.recent_paths, from, &to);
            let folders = editor.searches.iter_mut();
            follow_move(
                folders.filter_map(|searches| searches.folder.as_mut()),
                from,
                &to,
            );
            editor.moves.push((from.to_path_buf(), to.clone()));
            // The history goes along, beside the window: a folder can have many
            // files.
            let chronicle = editor.chronicle.clone();
            drop(editor);
            if let Some(key) = key.filter(|_| chronicle.keeps()) {
                let to = to.clone();
                platform.run_in_background(Box::new(move || {
                    chronicle.moved(&key, &to);
                    Some(Event::Tick)
                }));
            }
            self.follow_moves();
            // Each window follows with its next event.
            for window in self.editor.borrow().other_windows(self.id) {
                platform.post_to_window(window, Event::FilesChanged);
            }
        }
        if let Some(tree) = &mut self.tree {
            tree.rebuild();
            tree.choose_path(if outcome.is_ok() { &to } else { from }, shown);
        }
    }

    /// Follows the entries renamed in any window since the last event: the
    /// lists of closed and recent files, the places of Back and Forward, and
    /// the tree with its open folders. When the folder of the window itself
    /// moved, what was found in it is looked for again.
    pub(super) fn follow_moves(&mut self) {
        let moves = self.editor.borrow().moves[self.moves..].to_vec();
        self.moves += moves.len();
        for (from, to) in &moves {
            self.jumps.moved(from, to);
            follow_move(self.closed.iter_mut().map(|tab| &mut tab.path), from, to);
            follow_move(&mut self.history, from, to);
            if self.tree.as_mut().is_some_and(|tree| tree.moved(from, to)) {
                self.search_moved_folder();
            }
        }
    }

    /// Move to Trash (Delete in the tree, ⌘ ⌫ on macOS): moves the chosen
    /// entry, or with the text focused the active file, to the trash and closes
    /// the tabs of its files. Returns whether the window changed.
    pub(super) fn trash_chosen(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.choose_entry(viewport, platform) {
            return false;
        }
        let Some(tree) = &self.tree else {
            return false;
        };
        let index = tree.chosen;
        let Some(path) = tree
            .rows
            .get(index)
            .filter(|row| row.depth > 0)
            .map(|row| row.path.clone())
        else {
            return false;
        };
        let has_changed = self.trash_entry(&path, platform);
        if let Some(tree) = self.tree.as_mut().filter(|_| has_changed) {
            let last = tree.rows.len().saturating_sub(1);
            tree.choose(index.min(last), Self::tree_rows(viewport));
        }
        has_changed
    }

    /// Moves the entry at `path` to the trash and closes the tabs of its files. Returns
    /// whether the window changed.
    pub(super) fn trash_entry(&mut self, path: &Path, platform: &mut dyn Platform) -> bool {
        let path = path.to_path_buf();
        if { path.parent() }.is_some_and(|folder| !self.may_follow(folder, platform)) {
            return true;
        }
        self.finish_at(&path);
        let texts = texts(self.language);
        let moved = self.documents_at(&path);
        // The tabs close without a question, so the trash gets their texts.
        if !self.write_first(&moved, true, platform) {
            platform.show_error(&texts.unsaved);
            return true;
        }
        let moved_away = if near::means_another(&path) {
            Err(SystemError::InvalidName)
        } else {
            platform.move_to_trash(&path)
        };
        match moved_away {
            Ok(true) => {}
            // The user said no to the system.
            Ok(false) => return true,
            Err(error) => {
                platform.show_error(&error.after(&texts.trash, self.language));
                return true;
            }
        }
        for (document, _) in moved {
            // The trash has what another program wrote, and the tab the only
            // copy of its text.
            if document.borrow().outside.is_some() {
                let own = document.borrow().view.path.clone();
                if !own.is_some_and(|own| self.leads_away(&own)) {
                    outside::look(&mut document.borrow_mut());
                }
                continue;
            }
            let tabs = self.tabs.iter();
            let tabs = tabs.filter(|tab| Rc::ptr_eq(&tab.doc, &document));
            let tabs: Vec<u64> = tabs.map(|tab| tab.id).collect();
            // The steps of a file that comes back from the trash are kept once
            // nothing but its tab holds the text.
            drop(document);
            for id in tabs {
                if let Some(index) = self.place_of_tab(id) {
                    self.remove(index, false);
                }
            }
        }
        {
            let mut editor = self.editor.borrow_mut();
            editor
                .recent_paths
                .retain(|recent| !recent.starts_with(&path));
            editor.breakpoints.forget(&path);
        }
        self.history.retain(|known| !known.starts_with(&path));
        if let Some(tree) = &mut self.tree {
            tree.forget(&path);
            tree.rebuild();
        }
        true
    }

    /// The documents of the files at or below `path` in every window, each
    /// with its place below it. A link at `path` is meant itself: what it
    /// leads to stays where it is.
    fn documents_at(&self, path: &Path) -> Vec<(Shared, PathBuf)> {
        let folder = { path.parent() }.filter(|folder| !self.leads_away(folder));
        let folder = folder.and_then(real);
        let entry = folder.zip(path.file_name());
        let entry = entry.map(|(folder, name)| folder.join(name));
        let editor = self.editor.borrow();
        editor
            .documents()
            .filter_map(|document| {
                let own = document.borrow().view.path.clone()?;
                let rest = below(&own, path);
                let is_near = || !self.leads_away(&own);
                let rest =
                    rest.or_else(|| below(&is_near().then(|| real(&own))??, entry.as_deref()?));
                Some((document, rest?))
            })
            .collect()
    }

    /// Writes the texts `moving` that have a running write at once, before
    /// their files move, and with `all` those with unsaved changes, too;
    /// returns whether all of them were written that may be. What another
    /// program did to a file waits for the user.
    fn write_first(
        &self,
        moving: &[(Shared, PathBuf)],
        all: bool,
        platform: &mut dyn Platform,
    ) -> bool {
        moving.iter().all(|(document, _)| {
            let (is_waiting, is_due) = {
                let doc = document.borrow();
                let is_due = doc.saving.is_some() || all && doc.view.modified;
                (doc.outside.is_some(), is_due)
            };
            is_waiting
                || !is_due
                || self.save_by(document, None, platform) == Some(true)
                || document.borrow().outside.is_some()
        })
    }

    /// Where the name field is that begins at `left` on the row at `top` of the tree: its
    /// box, and its text.
    fn places_of_name(&self, (left, top): (f32, f32), viewport: &Viewport) -> (Rect, TextPlaces) {
        let cell = viewport.interface.cell_width;
        let right = self.tree_width(viewport) - viewport.chrome.inset;
        let line = viewport.scale.round().max(1.0);
        let start = left - 0.25 * cell;
        let field_box = Rect {
            x: start,
            y: top,
            width: (right - line - start).max(cell),
            height: row_height(viewport),
        };
        let text = TextPlaces {
            left,
            right: start + field_box.width - 0.25 * cell,
            top: top + (viewport.chrome.air / 2.0).round(),
            lines: 1,
        };
        (field_box, text)
    }

    /// Where the text of the name field lies in the window.
    pub(super) fn place_in_tree(&self, viewport: &Viewport) -> Option<TextPlaces> {
        let (tree, field) = self.tree.as_ref().zip(self.field.as_ref())?;
        let row = tree.rows.get(field.row)?;
        let shown = field.row.checked_sub(tree.first)?;
        let [.., left] = Self::parts_of_row(row.depth, viewport);
        let corner = (left, Self::row_top(shown, viewport));
        Some(self.places_of_name(corner, viewport).1)
    }

    /// Draws the name field `field`, which begins at `x` on the row at `top`.
    pub(super) fn draw_field(
        &self,
        field: &Field,
        x: f32,
        top: f32,
        viewport: &Viewport,
        frame: &mut Frame,
    ) {
        let palette = viewport.palette();
        let line = viewport.scale.round().max(1.0);
        let (field_box, text) = self.places_of_name((x, top), viewport);
        let mut layer = Layer::default();
        let radius = viewport.chrome.corner;
        let ground = Quad::round(field_box, palette.field, radius);
        layer.quads.push(ground);
        text.draw(&field.input, true, viewport, 0.0, &mut layer);
        if viewport.describes {
            let name = self.word("Name", "Name");
            let own = text.described((&name, field_box), &field.input, true, viewport, 0.0);
            layer.parts.push(own.wrong(field.invalid));
        }
        let edge = if field.invalid {
            for glyph in &mut layer.glyphs {
                glyph.color = palette.failed;
            }
            palette.failed
        } else {
            palette.accent
        };
        // The edge lies over the ends of the caret, which can be as high as
        // the row.
        let ring = Quad::round(field_box, edge, radius).filled(Fill::Edge(line));
        layer.quads.push(ring);
        frame.append(&mut layer);
    }
}

/// The place of `path` below `base`: empty for `base` itself, `None` when it
/// lies elsewhere. A link lies where its name is, wherever it leads, so the
/// paths are compared as they are first; in another spelling the final ones
/// decide.
fn below(path: &Path, base: &Path) -> Option<PathBuf> {
    path.strip_prefix(base).ok().map(Path::to_path_buf)
}

/// The final path of what lies at `path`.
fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// `rest` below `base`, or `base` for an empty `rest`.
fn join(base: &Path, rest: &Path) -> PathBuf {
    if rest.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(rest)
    }
}

#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod tests {
    use super::{Field, Naming, valid_name};
    use crate::frame::{Fill, Rect, Viewport};
    use crate::testing::TestPlatform;
    use crate::ui::{App, Command, Event, Key, Modifiers};
    use crate::workspace::driven::{Driven, folder, window};
    use std::path::PathBuf;

    impl Field {
        fn press(&mut self, key: Key, modifiers: Modifiers) {
            let event = Event::Key { key, modifiers };
            self.edit(&event, &mut TestPlatform::default());
        }

        fn typed(&mut self, text: &str) {
            let event = Event::Text(text.into());
            self.edit(&event, &mut TestPlatform::default());
        }
    }

    #[test]
    fn names_valid_on_both_systems() {
        for name in [
            "a.txt",
            ".gitignore",
            "Makefile",
            "console.d",
            "COM10",
            "x y",
        ] {
            assert!(valid_name(name), "{name}");
        }
        // A device name stays reserved with an extension: con.d is CON.
        for name in [
            "", ".", "..", "a/b", "a\\b", "a:b", "a?", "end.", "end ", "CON", "con.d", "nul.txt",
            "Com1", "lpt9.log", "tab\t",
        ] {
            assert!(!valid_name(name), "{name:?}");
        }
    }

    #[test]
    fn the_field_selects_the_stem_and_edits_like_a_text_field() {
        let place = PathBuf::from("no-such-folder-of-the-tests").join("notes.txt");
        let mut field = Field::new(Naming::Rename, place, 3, "notes.txt");
        assert_eq!(field.input.selected(), "notes");
        field.typed("todo");
        assert_eq!(field.text(), "todo.txt");
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        field.press(Key::End, shift);
        assert_eq!(field.input.selected(), ".txt");
        field.press(Key::Backspace, Modifiers::default());
        assert_eq!(field.text(), "todo");
        field.press(Key::Home, Modifiers::default());
        field.press(Key::Delete, Modifiers::default());
        assert_eq!(field.text(), "odo");
        field.typed("a/");
        assert!(field.invalid);
        // Undo takes back what was typed into the field.
        let undo = Event::Command(Command::Undo);
        assert!(field.edit(&undo, &mut TestPlatform::default()));
        assert_eq!((field.text().as_str(), field.invalid), ("odo", false));
        field.typed("a/");
        field.input.select_all();
        field.typed(".hidden");
        assert!(!field.invalid);
        // A name that starts with its only dot is selected whole.
        let whole = Field::new(Naming::Rename, PathBuf::from("x"), 0, ".env");
        assert_eq!(whole.input.selected(), ".env");
    }

    #[test]
    fn control_goes_by_words() {
        let place = PathBuf::from("no-such-folder-of-the-tests").join("old notes.txt");
        let mut field = Field::new(Naming::Rename, place, 0, "old notes.txt");
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let both = Modifiers {
            shift: true,
            ..control
        };
        // On from the caret at the end of the selected stem.
        field.press(Key::Left, control);
        assert_eq!(field.input.selection(), (4, 4));
        field.press(Key::Left, control);
        assert_eq!(field.input.caret(), 0);
        field.press(Key::Right, both);
        assert_eq!(field.input.selected(), "old");
        field.press(Key::Right, control);
        assert_eq!(field.input.selection(), (9, 9));
        field.press(Key::Backspace, control);
        assert_eq!(field.text(), "old .txt");
        assert_eq!(field.input.caret(), 4);
        // The point is a word of its own, and so is what follows it.
        for left in ["old txt", "old "] {
            field.press(Key::Delete, control);
            assert_eq!(field.text(), left);
        }
        // Of a selection only what is selected goes.
        field.press(Key::Home, Modifiers::default());
        field.press(
            Key::Right,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        );
        field.press(Key::Delete, control);
        assert_eq!(field.text(), "ld ");
    }

    #[test]
    fn a_name_shows_in_its_field_as_in_the_tree() {
        // A letter with an accent in two characters, and an emoji.
        let name = "e\u{301}t\u{1F389}.txt";
        let place = folder("name-field", &[(name, "")]);
        let mut driven = Driven::new(&place);
        let shown = |driven: &mut Driven, viewport: &Viewport| {
            let frame = driven.workspace.frame(viewport);
            let glyphs = frame.glyphs.iter().filter(|glyph| {
                let row = viewport.interface.line_height;
                (row..2.0 * row).contains(&glyph.baseline) && glyph.x < 240.0
            });
            let glyphs = glyphs.map(|glyph| (glyph.character, glyph.x));
            (glyphs.collect::<Vec<_>>(), frame.quads)
        };
        let (in_tree, _) = shown(&mut driven, &window());
        assert_eq!(in_tree.len(), 8);
        driven.choose_in_tree(name);
        driven.run(Command::Rename);
        let (glyphs, quads) = shown(&mut driven, &window());
        assert_eq!(glyphs, in_tree);
        // The part before the extension is selected, the caret at its end, and
        // the edge lies over both.
        let palette = window().palette();
        let first = in_tree[0].1;
        let row = |x: f32, width: f32| Rect {
            x: first + x,
            y: 16.0,
            width,
            height: 16.0,
        };
        let whole = row(-2.0, 225.0);
        let expected = [
            (palette.field, whole),
            (palette.selection, row(0.0, 8.0)),
            (palette.selection, row(8.0, 8.0)),
            (palette.selection, row(16.0, 16.0)),
            (palette.cursor, row(32.0, 2.0)),
            (palette.accent, whole),
        ];
        let quads: Vec<_> = quads.iter().map(|quad| (quad.color, quad.rect)).collect();
        let field = quads.iter().position(|(_, rect)| *rect == whole);
        let field = field.expect("the field");
        assert_eq!(quads[field..field + expected.len()], expected);
        // Delete takes the accent with its letter. Undo and Redo count for the
        // name, whose field stays.
        driven.key(Key::Home);
        driven.key(Key::Delete);
        for (command, expected) in [
            (None, "t\u{1F389}.txt"),
            (Some(Command::Undo), name),
            (Some(Command::Redo), "t\u{1F389}.txt"),
        ] {
            if let Some(command) = command {
                driven.run(command);
            }
            let field = driven.workspace.field.as_ref().expect("a field");
            assert_eq!(field.text(), expected, "{command:?}");
        }
    }

    #[test]
    fn a_name_that_cannot_be_used_is_red_with_its_edge() {
        let place = folder("name-in-red", &[("a.txt", "")]);
        let mut driven = Driven::new(&place);
        driven.choose_in_tree("a.txt");
        driven.run(Command::Rename);
        let palette = window().palette();
        // The colours of the letters in the row of the tree, which is 256
        // pixels wide, and of the line around the field.
        let mut colors = |typed: &str| {
            driven.run(Command::SelectAll);
            driven.typed(typed);
            let frame = driven.workspace.frame(&window());
            let in_row = |y: f32| (16.0..32.0).contains(&y);
            let letters = frame.glyphs.iter();
            let letters = letters.filter(|glyph| in_row(glyph.baseline) && glyph.x < 255.0);
            let lines = frame.quads.iter();
            let lines = lines.filter(|quad| {
                in_row(quad.rect.y) && quad.rect.x < 255.0 && quad.fill == Fill::Edge(1.0)
            });
            (
                letters.map(|glyph| glyph.color).collect::<Vec<_>>(),
                lines.map(|quad| quad.color).collect::<Vec<_>>(),
            )
        };
        let (letters, lines) = colors("bc");
        assert_eq!(letters.len(), 2);
        assert!(!letters.contains(&palette.failed));
        assert_eq!(lines, [palette.accent]);
        assert_eq!(
            colors("b/"),
            (vec![palette.failed; 2], vec![palette.failed])
        );
    }
}
