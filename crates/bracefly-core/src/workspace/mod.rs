//! The content of a window: the open files as tabs, each showing a [`TextView`]
//! of a document that the tabs of every window share, the tab bar above them in
//! [`tabs`], the folder beside them in [`tree`], what lies below the text in
//! [`lower`], the status bar in [`status`], and over everything the box of the
//! command palette, quick open and the lists of their kind in [`chooser`]. What
//! the windows share, the session among it, is in [`editor`].
//!
//! An event is either news, which [`Workspace::take_news`] takes whatever is
//! open, or something that the user did: then the parts are asked one after the
//! other, from the uppermost one on, and what none of them takes goes to the
//! active tab ([`Workspace::handle_event`]).

mod about;
#[cfg(test)]
mod any_use_tests;
mod bars;
mod bindings;
mod breakpoints;
mod changes;
mod chooser;
mod closing;
mod commanding;
mod completion;
#[cfg(test)]
mod composing_tests;
mod controls;
#[cfg(test)]
mod conventions_tests;
mod copies;
#[cfg(test)]
mod damaged_tests;
mod describing;
#[cfg(test)]
mod describing_tests;
mod dialog;
mod document;
mod dragged;
mod drawing;
#[cfg(test)]
mod driven;
mod earlier;
mod edges;
pub mod editor;
mod fields;
mod following;
mod formatting;
mod go_to_line;
mod handling;
mod input;
mod installing;
#[cfg(test)]
mod islands_tests;
mod jumps;
mod kept;
mod label;
mod languages;
#[cfg(test)]
mod links_tests;
mod locks;
mod lower;
mod menus;
#[cfg(test)]
mod mouse_tests;
mod naming;
mod notice;
mod opening;
mod outline;
mod outside;
mod overlay;
mod own_files;
mod page;
mod palette;
mod panel;
mod pause;
mod pointer;
mod preview;
mod quick_open;
mod rail;
mod reach;
#[cfg(test)]
mod reopen_tests;
mod replace_row;
mod replacings;
mod repository;
mod request;
mod running;
mod saving;
mod search;
mod searches;
mod selecting;
mod session;
mod settings_file;
mod settings_page;
mod sheet;
mod sides;
#[cfg(test)]
mod sizes_tests;
mod slot;
#[cfg(all(test, target_os = "macos"))]
mod spelling_tests;
mod start;
mod status;
mod tabs;
mod terminals;
#[cfg(test)]
mod tests;
mod tip;
mod title;
mod tree;
mod typed_ahead;
mod unread;
mod updating;
#[cfg(test)]
mod wheel_tests;
#[cfg(test)]
mod window_tests;
#[cfg(test)]
mod wrapping_tests;

use std::cell::{Ref, RefCell};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::composition::Composition;
use crate::frame::{Frame, Glyph, Viewport};
use crate::near::Followed;
use crate::ui::{App, Command, Event, Language, Platform, PointerShape, Style, TitlePart};
use crate::view::TextView;
use crate::watch::Watch;
use bars::{Bars, Scrolled};
use changes::ChangesView;
use chooser::Chooser;
use closing::{Closing, Leaving};
use completion::Completing;
use document::Tab;
use drawing::{INDENT, origin, shift};
use edges::Sizes;
use editor::{Editor, SharedEditor};
use formatting::Formatting;
use jumps::Jumps;
use lower::Lower;
use naming::Field;
use opening::Unopened;
use outline::Outlining;
use panel::Panel;
use pointer::Pointer;
use quick_open::Gathered;
use reach::{Reach, Unreached};
use repository::branches::{Branches, Cloning};
use repository::{Acting, Servers, Versions};
use running::Running;
use search::Search;
use searches::Recall;
use session::{TabRecord, WindowRecord};
use sides::{Side, Tabs};
use terminals::Terminals;
use tip::Tip;
use tree::Tree;
use typed_ahead::TypedAhead;

/// Who has the keys of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Keys {
    /// The active tab: its text, or a field of its search bar.
    #[default]
    Text,
    /// The file tree.
    Tree,
    /// The view of the changes in the place of the tree.
    Changes,
    /// What shows below the text: the panel of the folder search or the active
    /// terminal.
    Lower,
}

/// What shows of a window besides what its texts and its lists hold. An
/// event that changes it in passing has the window drawn again, whatever it
/// did otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    /// Whether the box at the top, the list of a search field, the name field
    /// of the tree and the field of a number on the page of the settings are
    /// open.
    boxes: [bool; 4],
    /// Whether that page waits for the keys of a shortcut.
    waits: bool,
    /// Whether a tab is held over a place where it can go, which shows.
    lands: bool,
    /// Who has the keys, and on which side.
    keys: Keys,
    side: Side,
    /// What the search bar of the active tab adds to that.
    bar: Option<search::Look>,
    /// How far the active text and the lists are scrolled.
    scrolled: Scrolled,
}

/// The tabs of a window and what belongs to the window as a whole.
#[derive(Debug, Default)]
pub struct Workspace {
    /// What the windows of the editor share.
    editor: SharedEditor,
    /// The number of the window in the editor.
    id: u64,
    /// The links to other computers that the user has agreed to, in any window.
    followed: Followed,
    /// The open files, and which of them show.
    tabs: Tabs,
    /// The tabs that closed while their texts are still being written.
    closing: Vec<Closing>,
    /// What closes once the files of replacings are there.
    leaving: Option<Leaving>,
    /// The tabs closed last, the latest last, for Reopen Closed Tab, each as
    /// the session would keep it; one whose file opens again leaves the list.
    closed: Vec<TabRecord>,
    /// What the session had on a drive that the start did not reach.
    unreached: Unreached,
    /// How many tabs the session had at the left when only some of the right
    /// side came back, which are the only side then. A copy of a text without a
    /// file can bring back the other one.
    lone_right: Option<usize>,
    /// The box at the top while it is open: the palette, quick open and the
    /// others of its kind.
    chooser: Option<Chooser>,
    /// The dialog over the window, in whose place no box is open.
    dialog: Option<dialog::Dialog>,
    /// Whether the main button went down in a box over the window, which may
    /// have closed it, or on what opened one, so that the second press of a
    /// double click does nothing.
    pressed_in_box: bool,
    /// Whether the user has decided about every text because the system wants
    /// to end the session, and did nothing since.
    is_decided: bool,
    /// The count of activations, which orders the tabs by their use.
    uses: u64,
    /// The language of the window's own texts.
    language: Language,
    /// The revision of the settings that the window follows, and that of the
    /// languages of the user.
    settings_seen: u64,
    languages_seen: u64,
    /// The folder of the window and its tree.
    tree: Option<Tree>,
    /// Who has the keys.
    keys: Keys,
    /// The commands that the page of an empty window names, with their shortcuts.
    hints: Vec<(String, Option<String>)>,
    /// The name field of the tree while a name is typed.
    field: Option<Field>,
    /// The files of the folder for quick open, gathered in the background.
    gathered: Gathered,
    /// The files of the tabs activated last, the latest first, for quick open
    /// and Recent Files.
    history: Vec<PathBuf>,
    /// The places that Back and Forward go to.
    jumps: Jumps,
    /// How many of the editor's renamed entries the lists of this window
    /// followed.
    moves: usize,
    /// The folders the platform layer was last asked to watch.
    watches: Vec<Watch>,
    /// What could not be opened at the start, told once the window shows and
    /// the language is known.
    unopened: Vec<(PathBuf, Unopened)>,
    /// The query and the options of the search in the file, which the bars of
    /// all tabs share.
    search: Search,
    /// What shows below the text: one part at a time.
    lower: Option<Lower>,
    /// The folder search and its panel.
    panel: Panel,
    /// The terminals.
    terminals: Terminals,
    /// The program that runs or is debugged.
    running: Running,
    /// The list of what a search field had before, while it is open.
    recall: Option<Recall>,
    /// The words that complete what somebody types.
    completing: Completing,
    /// What an input method composes at the moment.
    composition: Option<Composition>,
    /// The outline that is being made for the open box.
    outlining: Option<Outlining>,
    /// The texts that are being formatted.
    formatting: Formatting,
    /// What it knows of its repository, what it does with it, and the view of the
    /// changes in the place of the tree.
    versions: Versions,
    acting: Acting,
    branches: Branches,
    cloning: Option<Cloning>,
    servers: Servers,
    changes: ChangesView,
    /// Whether the last search of the folder was brought back already.
    search_brought_back: bool,
    /// What the pointer is over and what its main button holds.
    pointer: Pointer,
    /// The box that names what the pointer rests on.
    tip: Tip,
    /// The number of the tab whose text a step of a replacing changed that
    /// was asked for there, until its place shows.
    stepped: Option<u64>,
    /// How large the user wants the tree and what lies below the text.
    sizes: Sizes,
    /// The scroll bars that show.
    bars: Bars,
    /// What was typed for the active text while it is being read.
    typed_ahead: TypedAhead,
    /// The longest lists of characters of an earlier frame, emptied: the texts
    /// of the next one go into their memory.
    spare: Vec<Vec<Glyph>>,
    /// The menu of the title bar that is open, by its place there.
    open_menu: Option<usize>,
    /// Whether the window has the keyboard, for the look of its title bar.
    has_focus: bool,
}

impl Workspace {
    /// A window without tabs, the only window of an editor of its own.
    #[must_use]
    pub fn new() -> Self {
        Self::with_editor(Rc::new(RefCell::new(Editor::new(None))))
    }

    /// A window without tabs among the windows of `editor`.
    #[must_use]
    pub(crate) fn with_editor(editor: SharedEditor) -> Self {
        let (id, moves, sizes, language, followed) = {
            let mut shared = editor.borrow_mut();
            let (id, sizes) = (shared.next_id(), shared.sizes());
            shared.opened(id);
            let followed = shared.followed.clone();
            (id, shared.moves.len(), sizes, shared.language, followed)
        };
        Self {
            editor,
            id,
            followed,
            language,
            moves,
            sizes,
            ..Self::default()
        }
    }

    /// A window with the files at `paths` as tabs, all of them read, the first
    /// one active, and a folder among them in the window.
    ///
    /// # Errors
    ///
    /// The path and the error of the first file that cannot be read.
    pub fn open(paths: &[PathBuf]) -> Result<Self, (PathBuf, io::Error)> {
        let mut workspace = Self::new();
        let mut conventions = workspace.conventions();
        for path in paths {
            workspace.follow_chosen(path);
            // A folder opens in the window; files open as tabs.
            if path.is_dir() {
                workspace.open_folder(path);
                continue;
            }
            let path = editor::spelled(path);
            workspace
                .open_document(&path, &mut conventions)
                .map_err(|error| (path.clone(), error))?;
            workspace.remember(&path);
        }
        for tab in workspace.tabs.iter() {
            workspace.settle_text(&tab.doc);
        }
        if !workspace.tabs.is_empty() {
            workspace.activate(0);
        }
        Ok(workspace)
    }

    /// A window as the session kept it: its folder with its open folders, its
    /// tabs with their cursors, and the active tab; what no longer exists is
    /// left out, and what is beyond `reach` is left for the next start.
    fn restore(editor: &SharedEditor, record: &WindowRecord, reach: &Reach) -> Self {
        let mut workspace = Self::with_editor(Rc::clone(editor));
        workspace.sizes = record.sizes;
        workspace.running.starts.choice.clone_from(&record.start);
        workspace.changes.begin_with(&record.message);
        let folder = record.folder.as_ref();
        // One that a link leads to another computer by now waits as well.
        let mut seen = HashSet::new();
        let mut leads_away = |path: &Path| {
            let followed = &editor.borrow().followed;
            followed.far_link(path, &mut seen).is_some()
        };
        if let Some(folder) = folder.filter(|folder| !reach.has(folder) || leads_away(folder)) {
            workspace.unreached.folder = Some(folder.clone());
            workspace
                .unreached
                .open_folders
                .clone_from(&record.open_folders);
        } else if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
            workspace.open_folder(folder);
            if let Some(tree) = &mut workspace.tree {
                tree.open_folders(&record.open_folders);
            }
            workspace.keys = Keys::Text;
        }
        let (mut active, mut beside, mut left) = (None, None, 0);
        let mut conventions = workspace.conventions();
        for (index, tab) in record.tabs.iter().enumerate() {
            // With a copy, that waits, too.
            let is_away = leads_away(&tab.path);
            // Another program may have changed the case of a name meanwhile.
            let has_copy = !is_away && {
                let copies = &editor.borrow().copies;
                copies.has(&tab.path, &workspace.followed)
            };
            if is_away || !has_copy && !reach.has(&tab.path) {
                workspace.unreached.tabs.push((index, tab.clone()));
                continue;
            }
            // A text with a copy comes back at its place also without its file.
            if !(has_copy || tab.path.is_file())
                || workspace
                    .open_document(&editor::spelled(&tab.path), &mut conventions)
                    .is_err()
            {
                continue;
            }
            let shown = &workspace.tabs[workspace.tabs.active_index()];
            shown.doc_mut().view.choose(tab.choices);
            // The place goes by the rows that these give.
            workspace.place_as(tab);
            let place = workspace.tabs.active_index();
            if index == record.active {
                active = Some(place);
            } else if Some(index) == record.beside {
                beside = Some(place);
            }
            left += usize::from(tab.side == Side::Left);
        }
        workspace.tabs.part(left);
        let at_left = |tab: &&TabRecord| tab.side == Side::Left;
        let at_left = record.tabs.iter().filter(at_left).count();
        workspace.lone_right = (left == 0).then_some(at_left);
        // Without the active tab another one on its side has the keys, and in a
        // window with one side the first one.
        let active = active.or_else(|| {
            let tabs = &workspace.tabs;
            let gone = record.tabs.get(record.active);
            let shown = gone.and_then(|gone| tabs.shown(gone.side));
            let first = (!tabs.is_empty()).then_some(0);
            shown.filter(|_| tabs.has_two()).or(first)
        });
        for index in [beside, active].into_iter().flatten() {
            workspace.activate(index);
        }
        workspace
    }

    /// The number of tabs.
    #[cfg(test)]
    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The view of the active tab, with the tab's cursors in it.
    #[must_use]
    pub fn active_view(&self) -> Option<Ref<'_, TextView>> {
        let tab = self.tabs.active()?;
        tab.doc_mut().view_of(tab.id);
        Some(Ref::map(tab.doc(), |doc| &doc.view))
    }

    /// The active tab and the version of its text, by which one knows whether
    /// that changed.
    fn active_version(&self) -> Option<(u64, u64)> {
        let tab = self.tabs.active()?;
        let version = tab.doc_mut().view_of(tab.id).text_version();
        Some((tab.id, version))
    }

    /// The file of the active tab.
    fn active_path(&self) -> Option<PathBuf> {
        self.tabs
            .active()
            .and_then(|tab| tab.doc().view.path.clone())
    }

    /// The file that the active tab is about: its own, or the one whose earlier
    /// states it shows.
    fn shown_path(&self) -> Option<PathBuf> {
        let tab = self.tabs.active()?;
        let file = tab.earlier().map(earlier::Page::file);
        match file {
            Some(file) => file?.borrow().view.path.clone(),
            None => tab.doc().view.path.clone(),
        }
    }

    /// Register and Unregister: the platform changes the user's settings, and a
    /// box says what changed or what failed.
    fn register(&self, on: bool, platform: &mut dyn Platform) -> bool {
        let language = self.language;
        match (platform.register(on), on) {
            // The user cancelled the system's question; nothing changed.
            (Ok(None), _) => {}
            (Ok(Some(open_with)), true) => {
                let message = if open_with {
                    language.pick(
                        "Bracefly has been registered. It is available in Open With for text \
                         files, and as the command bracefly in new terminals.",
                        "Bracefly wurde registriert. Es steht für Textdateien unter Öffnen mit \
                         und in neuen Terminals als Befehl bracefly zur Verfügung.",
                    )
                } else {
                    language.pick(
                        "Bracefly has been registered. It is available as the command bracefly in \
                         new terminals.",
                        "Bracefly wurde registriert. Es steht in neuen Terminals als Befehl \
                         bracefly zur Verfügung.",
                    )
                };
                platform.show_info(&message);
            }
            (Ok(Some(open_with)), false) => {
                let message = if open_with {
                    language.pick(
                        "The registration has been removed. Bracefly is no longer available in \
                         Open With or as a command in new terminals.",
                        "Die Registrierung wurde aufgehoben. Bracefly steht unter Öffnen mit und \
                         in neuen Terminals nicht mehr zur Verfügung.",
                    )
                } else {
                    language.pick(
                        "The registration has been removed. Bracefly is no longer available as a \
                         command in new terminals.",
                        "Die Registrierung wurde aufgehoben. Bracefly steht in neuen Terminals \
                         nicht mehr als Befehl zur Verfügung.",
                    )
                };
                platform.show_info(&message);
            }
            (Err(error), true) => {
                let failed = language.pick(
                    "Bracefly could not be registered:",
                    "Bracefly konnte nicht registriert werden:",
                );
                platform.show_error(&error.after(&failed, language));
            }
            (Err(error), false) => {
                let failed = language.pick(
                    "The registration could not be removed:",
                    "Die Registrierung konnte nicht aufgehoben werden:",
                );
                platform.show_error(&error.after(&failed, language));
            }
        }
        false
    }

    /// Quit (⌘ Q, on Windows the palette): every window closes, after its
    /// questions, and all of them stay in the session.
    fn quit(&self, platform: &mut dyn Platform) -> bool {
        self.begin_quitting(platform);
        platform.quit();
        false
    }

    /// Writes the settings and the session as they are now.
    fn keep_for_the_next_start(&self, platform: &dyn Platform) {
        self.remember_open_searches();
        self.update_record(platform);
        let mut editor = self.editor.borrow_mut();
        editor.write_settings_now(platform);
        editor.write_session_now(platform);
    }

    /// From now on a window that closes stays in the session.
    fn begin_quitting(&self, platform: &dyn Platform) {
        self.remember_open_searches();
        self.update_record(platform);
        let mut editor = self.editor.borrow_mut();
        editor.quitting = true;
        editor.write_session_now(platform);
    }

    /// What the session keeps of this window.
    fn record(&self, platform: &dyn Platform) -> WindowRecord {
        let mut tabs = Vec::new();
        // The tab that shows on a side was used last there. Where that one is
        // not kept, because it has no file, the one used before it shows next
        // time.
        let mut shown = [None::<(u64, usize)>; 2];
        for (index, tab) in self.tabs.iter().enumerate() {
            let Some(record) = tab.record() else {
                continue;
            };
            let side = self.tabs.side_of(index);
            let last = &mut shown[side as usize];
            *last = (*last).max(Some((tab.used, tabs.len())));
            tabs.push(TabRecord { side, ..record });
        }
        shown.sort_unstable();
        let [beside, active] = shown.map(|last| last.map(|(_, index)| index));
        WindowRecord {
            folder: self.tree.as_ref().map(|tree| tree.root.clone()),
            placement: platform.placement(),
            tabs,
            active: active.unwrap_or(0),
            beside,
            open_folders: self.tree.as_ref().map_or_default(Tree::open_folder_list),
            sizes: self.sizes,
            start: self.running.starts.choice.clone(),
            message: self.changes.draft(),
            unreached: self.unreached.clone(),
        }
    }

    /// Tells the editor what the session keeps of this window now.
    fn update_record(&self, platform: &dyn Platform) {
        let record = self.record(platform);
        self.editor.borrow_mut().update(self.id, record);
    }

    /// Next Tab and Previous Tab: the neighbour to the right or left, round the
    /// row of its side.
    fn step(&mut self, forward: bool) -> bool {
        let row = self.tabs.of(self.tabs.side());
        let count = row.len();
        if count < 2 {
            return false;
        }
        let place = self.tabs.active_index() - row.start;
        let by = if forward { 1 } else { count - 1 };
        self.choose_tab(row.start + (place + by) % count);
        true
    }

    /// Switch Tabs: the tab of its side used before the active one, or with
    /// `back` the one used longest ago.
    fn switch(&mut self, back: bool) -> bool {
        let row = self.tabs.of(self.tabs.side());
        let others = row.filter(|index| *index != self.tabs.active_index());
        let used = |index: &usize| self.tabs[*index].used;
        let chosen = if back {
            others.min_by_key(used)
        } else {
            others.max_by_key(used)
        };
        if let Some(index) = chosen {
            self.choose_tab(index);
        }
        chosen.is_some()
    }
}

impl Workspace {}

impl App for Workspace {
    fn frame(&mut self, window: &Viewport) -> Frame {
        // For the time of the frame what is composed stands in the field with the keys.
        if let Some(composed) = self.composition.clone()
            && let Some(field) = self.field_of_the_keys()
        {
            field.compose(Some(composed));
            let frame = self.frame_of(window);
            if let Some(field) = self.field_of_the_keys() {
                field.compose(None);
            }
            return frame;
        }
        self.frame_of(window)
    }

    fn reuse(&mut self, frame: Frame) {
        let lists = frame.layers.into_iter().map(|layer| layer.glyphs);
        self.spare.extend(lists);
        self.spare.sort_by_key(|list| Reverse(list.capacity()));
        self.spare.truncate(self.tabs.sides().len());
        self.spare.iter_mut().for_each(Vec::clear);
    }

    fn pointer_shape(&self, x: f32, y: f32, window: &Viewport) -> PointerShape {
        let (left, top) = origin(window);
        self.shape_at(x - left, y - top, &self.islands(window))
    }

    fn handle(&mut self, event: &Event, window: &Viewport, platform: &mut dyn Platform) -> bool {
        let (left, top) = origin(window);
        let moved = event.moved((-left, -top));
        let event = moved.as_ref().unwrap_or(event);
        if window.describes {
            self.learn_keys(platform);
        }
        let changed = self.handle_above(event, &self.islands(window), platform);
        changed | self.follow_tip(window, platform)
    }

    /// The window shows for the first time: what waited for the services of the
    /// system goes on, and a file that did not open is told.
    fn started(&mut self, platform: &mut dyn Platform) -> bool {
        self.take_settings(platform);
        self.follow_readings();
        if let Some(wait) = self.reading_wait() {
            platform.wake_after(wait);
        }
        self.update_watches(platform);
        self.update_record(platform);
        for (path, reason) in std::mem::take(&mut self.unopened) {
            platform.show_error(&self.unopened_text(&path, &reason));
        }
        true
    }

    /// Asks about every tab with unsaved changes and about programs in the
    /// terminals; a cancelled question keeps the window open, and stops a Quit.
    fn close_requested(&mut self, platform: &mut dyn Platform) -> bool {
        self.may_close_window(true, platform)
    }

    /// Asks as when the window closes, and all of them stay in the session, as
    /// at Quit.
    fn may_quit(&mut self, platform: &mut dyn Platform) -> bool {
        self.begin_quitting(platform);
        self.may_close_window(true, platform)
    }

    /// The files that are being written for a replacing are waited for to the
    /// end. The programs in the terminals end with the session like all others.
    fn may_session_end(&mut self, platform: &mut dyn Platform) -> bool {
        // While a question is open the system can end the program, and nobody hears of
        // that. So what brings everything back is written before.
        self.copy_at_once(platform);
        self.keep_for_the_next_start(platform);
        self.settle_own(None, platform);
        self.is_decided = self.may_close_window(false, platform);
        self.is_decided
    }

    /// The window closed: the session keeps it or lets it go.
    fn closed(&mut self, platform: &mut dyn Platform) {
        self.remember_open_searches();
        self.give_up_saves(platform);
        self.let_replacings_go(platform);
        let record = self.record(platform);
        let mut editor = self.editor.borrow_mut();
        // Its tabs go with it, also for a tool that waits for them. A window
        // that nobody asked can still write the texts of tabs that closed
        // before; they go, too. At the end of the editor nothing outlives
        // them.
        self.closing.clear();
        self.running.end();
        self.terminals.end();
        for tab in self.tabs.take_all() {
            if !editor.quitting {
                editor.keep(&tab.doc);
            }
        }
        editor.write_settings_now(platform);
        editor.closed(self.id, record, platform);
        drop(editor);
        self.release_waits(platform);
    }

    /// The window stays in the session, as at Quit. When the system ends it
    /// although a question was cancelled or is still open, the texts come back
    /// at the next start.
    fn session_ends(&mut self, platform: &mut dyn Platform) {
        if self.is_decided {
            self.drop_copies();
        }
        self.keep_for_the_next_start(platform);
        // A debugger can go on without the editor.
        self.running.end();
        let mut editor = self.editor.borrow_mut();
        // An installer closes the windows after it has said this.
        editor.quitting = true;
        editor.updates.system_ends = true;
    }

    fn window_id(&self) -> u64 {
        self.id
    }

    /// What stands on the active tab and the program's name, or that alone.
    fn title(&self) -> String {
        if self.tabs.is_empty() {
            return "Bracefly".to_owned();
        }
        format!("{} - Bracefly", self.label(self.tabs.active_index()))
    }

    fn style(&self) -> Style {
        self.settings().style()
    }

    fn language(&self) -> Language {
        self.language
    }

    fn has_selection(&self) -> bool {
        if self.is_in_terminal() {
            return self.has_terminal_selection();
        }
        if self.is_in_message() {
            return self.has_message_selection();
        }
        let Some(tab) = self.tabs.active() else {
            return false;
        };
        let look = self.look();
        let in_text = look.keys == Keys::Text
            && !look.boxes.contains(&true)
            && !tab.bar.as_ref().is_some_and(search::Bar::has_keys);
        in_text && tab.doc_mut().view_of(tab.id).selected().is_some()
    }

    fn can_do(&self, command: Command) -> bool {
        self.can_run(command)
    }

    fn is_on(&self, command: Command) -> bool {
        self.switched_on(command)
    }

    fn has_raw_keys(&self) -> bool {
        self.is_in_terminal()
    }

    fn waits_for_keys(&self) -> bool {
        self.waits_for_shortcut()
    }

    fn of_shortcut(&self, command: Command, is_known: bool) -> Option<Command> {
        if self.is_in_terminal() {
            return self.shortcut_in_terminal(command, is_known);
        }
        // F7 goes through the differences where they show. While the tree or the
        // debugger has the keys, it is that of the debugger.
        let is_there = self.keys == Keys::Text && self.has_differences();
        Some(match command {
            Command::StepInto if is_there => Command::NextDifference,
            _ => command,
        })
    }

    fn title_part(&self, x: f32, y: f32, window: &Viewport) -> Option<TitlePart> {
        let (left, top) = origin(window);
        self.title_part_at(x - left, y - top, &self.islands(window))
    }
}

impl Workspace {
    /// Where what lies right of the tree begins.
    pub(super) fn beside_tree(&self, viewport: &Viewport) -> f32 {
        let tree = self.tree_width(viewport);
        if tree > 0.0 {
            tree + viewport.chrome.gap
        } else {
            0.0
        }
    }

    /// Whether a box, a list or a field lies over the parts of the window and
    /// takes the keys.
    const fn is_covered(&self) -> bool {
        self.has_box() || self.recall.is_some()
    }

    /// Whether the text or the page that shows on `side` has the keys.
    fn has_keys_on(&self, side: Side) -> bool {
        self.keys == Keys::Text && side == self.tabs.side() && !self.has_box()
    }

    /// Whether the box at the top or the name field of the tree is open, which has the
    /// keys then: no other field shows a caret.
    const fn has_box(&self) -> bool {
        self.chooser.is_some() || self.dialog.is_some() || self.field.is_some()
    }
}
