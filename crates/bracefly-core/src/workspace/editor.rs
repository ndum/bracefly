//! What the windows of the editor share: one document per file, one writer for
//! every save, the windows in the order of their use, the folders and files
//! opened last, and the session that reopens the windows at the next start.
//!
//! The session is one TOML file in the system's folder for local application
//! data, apart from the settings. Per window it keeps the folder, the place and
//! size, the tabs with the primary cursor, the selection and the row at the top
//! of each, and with its language, its wrapping and its indentation where the
//! user chose them, the active tab and the open folders of the tree; besides,
//! the folders and files opened last, the commands run last from the palette
//! and the searches of each folder. It is written a second after a change and
//! at the end, through a temporary file and a replace. When the last window
//! closes, or the editor is quit without a window, the window closed last stays
//! in the session; Quit keeps every window.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf, Prefix};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Workspace;
use super::breakpoints::Breakpoints;
use super::copies::Copies;
use super::document::{Document, Shared};
use super::edges::Sizes;
use super::kept::Kept;
use super::reach::Reach;
use super::replacings::Replacings;
use super::repository::Server;
use super::searches::{self, Searches};
use super::session::{WindowRecord, read_session};
use super::settings_file::SettingsFile;
use super::updating::Updates;
use crate::Rope;
use crate::chronicle::Chronicle;
use crate::facts::Build;
use crate::file::file_key;
use crate::git::sites::Site;
use crate::near::{Followed, word_for};
use crate::needs::Answers;
use crate::reading::{Memory, PATIENCE, Reader};
use crate::save::Writer;
use crate::spelling::composed;
use crate::ui::{Command, Language, Placement, Platform};
use crate::updates::Update;
use crate::view::SharedClip;

/// The pause between a change and the writing of the session. No test takes as
/// long as its own, so that it stands before no other wait there.
const SESSION_PAUSE: Duration = if cfg!(test) {
    Duration::from_secs(1000)
} else {
    Duration::from_secs(1)
};
/// The most folders and files that the page of an empty window lists, and the
/// most commands that the palette puts first.
pub(super) const RECENT: usize = 10;

/// What the windows of the editor share.
#[derive(Debug, Default)]
pub struct Editor {
    /// The documents, one per file, as long as a tab shows them.
    documents: Vec<Weak<RefCell<Document>>>,
    /// How the files are read.
    pub(super) reader: Reader,
    /// What programs said of themselves.
    pub(super) answers: Arc<Answers>,
    /// How the program was built.
    pub(super) build: Build,
    /// How long tabs that close wait for the saves of their texts; `None` for
    /// their ends, as in tests.
    pub(super) patience: Option<Duration>,
    /// What is kept of the files that no tab shows any more, by their keys
    /// ([`file_key`]).
    pub(super) kept: HashMap<String, Kept>,
    /// The writer of every save, made on the first one.
    writer: Option<Writer>,
    /// The number of the last write.
    writes: u64,
    /// The last number given to a window or a tab.
    next_id: u64,
    /// The open windows with what the session keeps of each, the one used
    /// last first.
    pub(super) windows: Vec<(u64, WindowRecord)>,
    /// The window closed last, while no window is open.
    last_closed: Option<WindowRecord>,
    /// The folders and files opened last, the latest first.
    pub(super) recent_paths: Vec<PathBuf>,
    /// The commands run last from the palette, the latest first.
    pub(super) recent_commands: Vec<Command>,
    /// The entries renamed in the trees of the windows, each from where to
    /// where, in their order; every window follows them in its own lists.
    pub(super) moves: Vec<(PathBuf, PathBuf)>,
    /// The searches of each folder, that of the last search first.
    pub(super) searches: Vec<Searches>,
    /// What a tab of any window last put on the clipboard.
    pub(super) clip: SharedClip,
    /// The copies of texts that are not saved.
    pub(super) copies: Copies,
    /// What the files had before.
    pub(super) chronicle: Chronicle,
    /// The session file; none in tests.
    session: Option<PathBuf>,
    /// When the session is due to be written.
    pub(super) session_due: Option<Instant>,
    /// Whether Quit is closing every window, which then all stay in the
    /// session.
    pub(super) quitting: bool,
    /// Whether it does so once a window has written the files of its
    /// replacings.
    pub(super) quits_later: bool,
    /// The command line tools that wait (`--wait`).
    waits: Vec<Wait>,
    /// The replacings in folders that can be taken back.
    pub(super) replacings: Replacings,
    /// The breakpoints of all files.
    pub(super) breakpoints: Breakpoints,
    /// The starts of folders' own files and the folders whose tools may format
    /// that the user has agreed to, the last one first.
    pub(super) approved: Vec<String>,
    /// The links to other computers among them.
    pub(super) followed: Followed,
    /// The servers at which the user has signed in.
    pub(super) servers: Vec<Server>,
    /// The folder in which the last clone lies.
    pub(super) clones: Option<PathBuf>,
    /// The settings and their file.
    pub(super) settings: SettingsFile,
    /// The language that the windows show, for those that open next.
    pub(super) language: Language,
    /// What is known of a newer version.
    pub(super) updates: Updates,
}

/// A command line tool that waits until the tabs of its files close (`--wait`).
#[derive(Debug)]
struct Wait {
    /// The tool's number, which the platform knows it by.
    number: u64,
    /// The texts whose tabs it waits for, whatever name their files get.
    texts: Vec<Weak<RefCell<Document>>>,
    /// How many windows have still to open the files sent on to them.
    pending: usize,
}

/// An editor as the windows share it.
pub(super) type SharedEditor = Rc<RefCell<Editor>>;

/// `path` made absolute and as the disk spells it, so that one file has one
/// path however it was typed; one that leads nowhere keeps its spelling.
pub(super) fn spelled(path: &Path) -> PathBuf {
    // On Windows this takes `..` out, as the system does before it looks.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    std::fs::canonicalize(&path).map_or_else(|_| path.clone(), |real| spelled_as(&path, &real))
}

/// `path` in the spelling of `real`, its final path: from the end, each name
/// takes the letters that it has there, up to one that leads elsewhere, as a
/// link does. A path that goes up with `..` is the final one.
fn spelled_as(path: &Path, real: &Path) -> PathBuf {
    let lower = |name: &Component| composed(&name.as_os_str().to_string_lossy()).to_lowercase();
    let names: Vec<Component> = path.components().collect();
    if names.contains(&Component::ParentDir) {
        return real.to_path_buf();
    }
    let real: Vec<Component> = real.components().collect();
    let ends = names.iter().rev().zip(real.iter().rev());
    let alike = ends
        .take_while(|(name, real)| lower(name) == lower(real))
        .count();
    let (kept, _) = names.split_at(names.len() - alike);
    let mut spelled = PathBuf::new();
    for name in kept.iter().chain(&real[real.len() - alike..]) {
        match name {
            // The letter of a drive; the name of a server stays as typed.
            Component::Prefix(prefix) if matches!(prefix.kind(), Prefix::Disk(_)) => {
                spelled.push(prefix.as_os_str().to_ascii_uppercase());
            }
            name => spelled.push(name),
        }
    }
    spelled
}

/// The path of the file `file` from the folder `root`, both as [`file_key`]
/// gives them, with `/` between the folders; `None` when it lies elsewhere.
pub(super) fn place_below(root: &str, file: &str) -> Option<String> {
    let separators = ['/', std::path::MAIN_SEPARATOR];
    let rest = file.strip_prefix(root)?;
    let inside = root.ends_with(separators) || rest.starts_with(separators);
    let rest = rest.trim_start_matches(separators);
    inside.then(|| rest.replace(std::path::MAIN_SEPARATOR, "/"))
}

impl Editor {
    /// An editor whose session lives in `session`.
    #[must_use]
    pub fn new(session: Option<PathBuf>) -> Self {
        Self {
            copies: Copies::beside(session.as_deref()),
            session,
            patience: (!cfg!(test)).then_some(PATIENCE),
            ..Self::default()
        }
    }

    /// The session file, if there is one.
    pub(super) fn session(&self) -> Option<&Path> {
        self.session.as_deref()
    }

    /// A new number for a window or a tab.
    pub(super) const fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The writer of every save.
    pub(super) fn writer(&mut self, platform: &dyn Platform) -> Writer {
        self.writer
            .get_or_insert_with(|| Writer::new(platform.file_writer()))
            .clone()
    }

    /// The local history for whoever writes a file; one that keeps nothing where
    /// the settings say so.
    pub(super) fn keeper(&self) -> Chronicle {
        if self.settings.in_force().keeps_history() {
            self.chronicle.clone()
        } else {
            Chronicle::default()
        }
    }

    /// The number of the next write.
    pub(super) const fn next_write(&mut self) -> u64 {
        self.writes += 1;
        self.writes
    }

    /// The documents that a tab of any window shows.
    pub(super) fn documents(&self) -> impl Iterator<Item = Shared> {
        self.documents.iter().filter_map(Weak::upgrade)
    }

    /// The document of the file at `path`, if a tab of any window shows it.
    pub(super) fn find_document(&mut self, path: &Path) -> Option<Shared> {
        self.documents
            .retain(|document| document.strong_count() > 0);
        self.document_at(path, |_| true)
    }

    /// The entry at `path` as [`file_key`] has it, and `None` as well where the way there leads
    /// by a link to another computer.
    fn key_of(&self, path: &Path) -> Option<String> {
        self.followed.reaches(path).then(|| file_key(path))?
    }

    /// The same among the documents that `counts` lets through. Without one
    /// the system is not asked where the paths lead.
    pub(super) fn document_at(
        &self,
        path: &Path,
        counts: impl Fn(&Document) -> bool,
    ) -> Option<Shared> {
        let documents = self.documents();
        let mut documents = documents.filter(|one| counts(&one.borrow())).peekable();
        documents.peek()?;
        let wanted = file_key(path)?;
        documents.find(|document| document.borrow().key().is_some_and(|key| key == wanted))
    }

    /// What `read` gives for the documents of the files in `folder` that it
    /// gives anything for, by their paths from the folder in lower case and
    /// with `/`, as the searches of the folder compare them.
    fn below<T>(&self, folder: &Path, read: impl Fn(&Shared) -> Option<T>) -> HashMap<String, T> {
        let Some(root) = self.key_of(folder) else {
            return HashMap::new();
        };
        self.documents()
            .filter_map(|document| {
                let value = read(&document)?;
                let place = place_below(&root, &document.borrow().key()?)?;
                Some((place, value))
            })
            .collect()
    }

    /// The texts with unsaved changes of the files in `folder`, by their paths
    /// as [`Self::below`] gives them.
    pub(super) fn unsaved_below(&self, folder: &Path) -> HashMap<String, Rope> {
        self.below(folder, |document| {
            let view = &document.borrow().view;
            view.modified.then(|| view.text.clone())
        })
    }

    /// The documents of the files in `folder`, by their paths as
    /// [`Self::below`] gives them.
    pub(super) fn documents_below(&self, folder: &Path) -> HashMap<String, Shared> {
        self.below(folder, |document| Some(Rc::clone(document)))
    }

    /// Whether the text or the name of a file, how it shows or what the windows
    /// tell of it changed since this was asked last, and the windows but `id`
    /// when they may show it; `shows` tells how many tabs of window `id` show a
    /// document.
    pub(super) fn texts_changed(
        &self,
        id: u64,
        shows: impl Fn(&Shared) -> usize,
    ) -> (bool, Vec<u64>) {
        let (mut changed, mut elsewhere) = (false, false);
        for document in self.documents() {
            let shown = Some(document.borrow().shown());
            if document.borrow().told != shown {
                document.borrow_mut().told = shown;
                changed = true;
                // One count is that of this loop.
                let tabs = Rc::strong_count(&document) - 1;
                elsewhere |= tabs > shows(&document);
            }
        }
        let others = if elsewhere {
            self.other_windows(id)
        } else {
            Vec::new()
        };
        (changed, others)
    }

    /// Whether the window `id` is open.
    pub(super) fn has_window(&self, id: u64) -> bool {
        self.windows.iter().any(|(window, _)| *window == id)
    }

    /// The windows but `id`.
    pub(super) fn other_windows(&self, id: u64) -> Vec<u64> {
        let windows = self.windows.iter().map(|(window, _)| *window);
        windows.filter(|window| *window != id).collect()
    }

    /// Notes `document`, so that another window finds it.
    pub(super) fn add_document(&mut self, document: &Shared) {
        self.documents.push(Rc::downgrade(document));
    }

    /// The document whose write number `number` runs.
    pub(super) fn document_saving(&self, number: u64) -> Option<Shared> {
        self.documents().find(|document| {
            let document = document.borrow();
            let saving = document.saving.as_ref();
            saving.is_some_and(|saving| saving.number == number)
        })
    }

    /// The documents whose write in the background window `id` began.
    pub(super) fn documents_saved_by(&self, id: u64) -> Vec<Shared> {
        self.documents()
            .filter(|document| {
                let document = document.borrow();
                let saving = document.saving.as_ref();
                saving.is_some_and(|saving| saving.window == id)
            })
            .collect()
    }

    /// Notes `path` among the folders and files opened last.
    pub(super) fn remember(&mut self, path: &Path) {
        self.recent_paths.retain(|recent| recent != path);
        self.recent_paths.insert(0, path.to_path_buf());
        self.recent_paths.truncate(RECENT);
        self.session_changed();
    }

    /// Notes a search in `folder` with `change`.
    pub(super) fn note_search(
        &mut self,
        folder: Option<&Path>,
        change: impl FnOnce(&mut Searches),
    ) {
        if searches::note(&mut self.searches, folder, change) {
            self.session_changed();
        }
    }

    /// The sizes that a new window begins with: those of the window used
    /// last or, while none is open, closed last.
    pub(super) fn sizes(&self) -> Sizes {
        let last = self.windows.first().map(|(_, record)| record);
        last.or(self.last_closed.as_ref())
            .map_or_default(|record| record.sizes)
    }

    /// A window opened; it counts as the one used last.
    pub(super) fn opened(&mut self, id: u64) {
        self.windows.retain(|(known, _)| *known != id);
        self.windows.insert(0, (id, WindowRecord::default()));
        self.last_closed = None;
    }

    /// Window `id` was used; it moves to the front.
    pub(super) fn used(&mut self, id: u64) {
        if let Some(index) = self.windows.iter().position(|(known, _)| *known == id) {
            let window = self.windows.remove(index);
            self.windows.insert(0, window);
        }
    }

    /// The window for a file from outside: the window whose folder holds it,
    /// else the window used last, else `fallback`.
    pub(super) fn window_for_file(&self, path: &Path, fallback: u64) -> u64 {
        let file = self.key_of(path);
        let home = self.windows.iter().find_map(|(id, record)| {
            let root = self.key_of(record.folder.as_deref()?)?;
            place_below(&root, file.as_ref()?).map(|_| *id)
        });
        home.or_else(|| self.windows.first().map(|(id, _)| *id))
            .unwrap_or(fallback)
    }

    /// Notes for the command line tool `wait` the texts `opened` that a window
    /// opened for it: the window that took its request, which sent files on to
    /// `sent` other windows, or with `routed` one of those.
    pub(super) fn note_wait(&mut self, wait: u64, opened: &[Shared], sent: usize, routed: bool) {
        let index = match self.waits.iter().position(|known| known.number == wait) {
            Some(index) => index,
            None => {
                self.waits.push(Wait {
                    number: wait,
                    texts: Vec::new(),
                    pending: 0,
                });
                self.waits.len() - 1
            }
        };
        let entry = &mut self.waits[index];
        entry.texts.extend(opened.iter().map(Rc::downgrade));
        if routed {
            entry.pending = entry.pending.saturating_sub(1);
        } else {
            entry.pending += sent;
        }
    }

    /// The waiting command line tools whose files no tab shows any more,
    /// which are forgotten.
    pub(super) fn released_waits(&mut self) -> Vec<u64> {
        let mut released = Vec::new();
        self.waits.retain(|wait| {
            let is_open = |text: &Weak<_>| text.strong_count() > 0;
            let done = wait.pending == 0 && !wait.texts.iter().any(is_open);
            if done {
                released.push(wait.number);
            }
            !done
        });
        released
    }

    /// Puts the windows in the order of `ids`, the one used last first.
    fn reorder(&mut self, ids: &[u64]) {
        for id in ids.iter().rev() {
            if let Some(index) = self.windows.iter().position(|(known, _)| known == id) {
                self.windows[..=index].rotate_right(1);
            }
        }
    }

    /// The window that shows the folder at `folder`, if any.
    pub(super) fn window_with_folder(&self, folder: &Path) -> Option<u64> {
        let wanted = self.key_of(folder)?;
        self.windows.iter().find_map(|(id, record)| {
            let key = self.key_of(record.folder.as_deref()?)?;
            (key == wanted).then_some(*id)
        })
    }

    /// Stores what the session keeps of window `id`; a change makes the
    /// session due a second later.
    pub(super) fn update(&mut self, id: u64, record: WindowRecord) {
        if let Some((_, known)) = self.windows.iter_mut().find(|(known, _)| *known == id)
            && *known != record
        {
            *known = record;
            self.session_changed();
        }
    }

    /// Notes that the user has agreed to `what`, which the session keeps, but
    /// not without end.
    pub(super) fn approve(&mut self, what: String) {
        const KEPT: usize = 200;
        self.approved.insert(0, what);
        self.approved.truncate(KEPT);
        self.followed.learn(&self.approved);
        self.session_changed();
    }

    /// The user has named `path` themself, on the command line, in a dialog of the system or
    /// by dropping it on a window, and agrees by that to every link on the way there.
    pub(super) fn follow(&mut self, path: &Path) {
        // Somebody can turn a link while this looks, but not without end.
        const LINKS: usize = 40;
        let mut seen = HashSet::new();
        for _ in 0..LINKS {
            let Some((link, end)) = self.followed.far_link(path, &mut seen) else {
                break;
            };
            self.approve(word_for(&link, &end));
        }
    }

    /// Notes that the user has signed in at `server`, in the place of what is known of it.
    pub(super) fn signed_in(&mut self, server: Server) {
        let mut own = self.servers.iter_mut();
        match own.find(|known| known.site == server.site) {
            Some(known) if *known == server => return,
            Some(known) => *known = server,
            None => self.servers.push(server),
        }
        self.session_changed();
    }

    /// Notes that a clone goes into the folder `parent`, where the next one begins.
    pub(super) fn cloned_into(&mut self, parent: &Path) {
        if self.clones.as_deref() != Some(parent) {
            self.clones = Some(parent.to_path_buf());
            self.session_changed();
        }
    }

    /// Notes that the user has signed out at the server at `site`.
    pub(super) fn signed_out(&mut self, site: &Site) {
        self.servers.retain(|known| known.site != *site);
        self.session_changed();
    }

    /// Notes a change of the session.
    pub(super) fn session_changed(&mut self) {
        if self.session_due.is_none() {
            self.session_due = Some(Instant::now() + SESSION_PAUSE);
        }
    }

    /// Window `id` closed with `record`: Quit keeps it, the last window is kept
    /// as the one closed last, and any other leaves the session. At the end the
    /// session is written at once.
    pub(super) fn closed(&mut self, id: u64, record: WindowRecord, platform: &dyn Platform) {
        if self.quitting {
            if let Some((_, known)) = self.windows.iter_mut().find(|(known, _)| *known == id) {
                *known = record;
            }
            // Quit has written the session; what changed since, such as the
            // search in the window that closed, goes in too.
            if self.session_due.is_some() {
                self.write_session_now(platform);
            }
            return;
        }
        self.windows.retain(|(known, _)| *known != id);
        if self.windows.is_empty() {
            self.last_closed = Some(record);
            self.write_session_now(platform);
        } else {
            self.session_changed();
        }
    }

    /// The windows that the session keeps.
    pub(super) fn kept_windows(&self) -> Vec<&WindowRecord> {
        if self.windows.is_empty() {
            self.last_closed.iter().collect()
        } else {
            self.windows.iter().map(|(_, record)| record).collect()
        }
    }

    /// Notes that `command` was run from the palette.
    pub(super) fn note_command(&mut self, command: Command) {
        self.recent_commands.retain(|recent| *recent != command);
        self.recent_commands.insert(0, command);
        self.recent_commands.truncate(RECENT);
        self.session_changed();
    }

    /// Writes the session in the background when it is due, and returns how
    /// long until it is due otherwise.
    pub(super) fn write_session_when_due(
        &mut self,
        platform: &mut dyn Platform,
    ) -> Option<Duration> {
        let due = self.session_due?;
        let now = Instant::now();
        if due > now {
            return Some(due - now);
        }
        self.session_due = None;
        let write = self.session_write(platform)?;
        platform.run_in_background(Box::new(move || {
            write();
            None
        }));
        None
    }

    /// Writes the session at once, at the end or for Quit.
    pub(super) fn write_session_now(&mut self, platform: &dyn Platform) {
        self.session_due = None;
        if let Some(write) = self.session_write(platform) {
            write();
        }
    }

    /// What writes the session as it is now to its file, on whatever thread, unless
    /// a later one is there by then. One that cannot be written is tried again with
    /// the next change.
    fn session_write(&mut self, platform: &dyn Platform) -> Option<impl FnOnce() + Send + 'static> {
        let path = self.session.clone()?;
        let text = self.session_text();
        let (writer, number) = (self.writer(platform), self.next_write());
        Some(move || {
            let _ = writer.alone(&path, number, |replace| {
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                replace.write_file(&path, &text)
            });
        })
    }
}

/// What the start opens: the windows, each with its place, the one to show in
/// front last, and what makes a window without a folder later, as macOS asks
/// for one when none is open.
pub struct Started {
    /// The windows to open.
    pub windows: Vec<(Workspace, Option<Placement>)>,
    /// Makes the app of a new window without a folder.
    pub new_window: Box<dyn Fn() -> Box<dyn crate::ui::App>>,
    /// What all of them share.
    editor: SharedEditor,
}

impl Started {
    /// Tells the windows how the program was built, which the section About of the
    /// settings shows.
    pub fn built(&self, build: Build) {
        self.editor.borrow_mut().build = build;
    }

    /// What says once the editor has ended what takes the place of the program, if
    /// anything does.
    pub fn update(&self) -> Box<dyn Fn() -> Option<Update>> {
        let editor = Rc::clone(&self.editor);
        Box::new(move || editor.borrow().newer_version())
    }
}

/// The tag of the language that the settings file at `path` chooses, for what
/// the program says without a window; `None` for the system's.
#[must_use]
pub fn chosen_language(path: &Path) -> Option<&'static str> {
    SettingsFile::new(Some(path.to_path_buf()))
        .in_force()
        .language()
}

/// The windows to open at the start: those of the session in `session`, unless the
/// settings leave them out, then the folders and files of `paths`, a folder in the window
/// that shows it or in a new one, a file in the window of its folder or else in the
/// window used last. Each comes with its place; the window to show in front comes last.
/// Without any, one empty window. The settings are in the file `settings`. `free_memory`
/// asks the system how many bytes it can still give, told how many are wanted, and gives
/// `None` when the system does not say.
#[must_use]
pub fn start(
    session: Option<PathBuf>,
    settings: Option<PathBuf>,
    paths: &[PathBuf],
    free_memory: fn(u64) -> Option<u64>,
) -> Started {
    let editor: SharedEditor = Rc::new(RefCell::new(Editor {
        settings: SettingsFile::new(settings),
        reader: Reader::new(Memory::new(free_memory)),
        chronicle: session.as_deref().map_or_default(Chronicle::beside),
        ..Editor::new(session.clone())
    }));
    let kept = session
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| read_session(&text))
        .unwrap_or_default();
    editor.borrow_mut().recent_paths = kept.recent;
    editor.borrow_mut().recent_commands = kept.commands;
    editor.borrow_mut().searches = kept.searches;
    editor.borrow_mut().breakpoints = kept.breakpoints;
    editor.borrow().followed.learn(&kept.approved);
    editor.borrow_mut().approved = kept.approved;
    editor.borrow_mut().servers = kept.servers;
    editor.borrow_mut().clones = kept.clones;
    // The windows of the session, the one used last first.
    let needed = kept.windows.iter().flat_map(WindowRecord::paths);
    let reach = session.map(|session| Reach::of(&session, needed));
    let reach = reach.unwrap_or_default();
    let restored = |record: &WindowRecord| {
        let workspace = Workspace::restore(&editor, record, &reach);
        (workspace, record.placement)
    };
    // What was not saved comes back in any case.
    let restores = editor.borrow().settings.in_force().restores_windows();
    let mut windows: Vec<(Workspace, Option<Placement>)> = { kept.windows.iter() }
        .filter(|_| restores)
        .map(restored)
        .collect();
    bring_back_copies(&editor, &mut windows);
    let mut front = 0;
    for path in paths {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        editor.borrow_mut().follow(&path);
        if path.is_dir() {
            let key = file_key(&path);
            let shown = windows.iter().position(|(workspace, _)| {
                workspace
                    .tree
                    .as_ref()
                    .and_then(|tree| file_key(&tree.root))
                    == key
            });
            front = match shown {
                Some(index) => index,
                None => {
                    let mut workspace = Workspace::with_editor(Rc::clone(&editor));
                    workspace.open_folder(&path);
                    windows.push((workspace, None));
                    windows.len() - 1
                }
            };
            continue;
        }
        let home = windows
            .iter()
            .position(|(workspace, _)| {
                workspace.tree.as_ref().is_some_and(|tree| {
                    file_key(&tree.root)
                        .zip(file_key(&path))
                        .is_some_and(|(root, file)| place_below(&root, &file).is_some())
                })
            })
            .unwrap_or(front);
        if windows.is_empty() {
            windows.push((Workspace::with_editor(Rc::clone(&editor)), None));
        }
        let index = home.min(windows.len() - 1);
        windows[index].0.open_at_start(&path);
        front = index;
    }
    if windows.is_empty() {
        windows.push((Workspace::with_editor(Rc::clone(&editor)), None));
    }
    // The window in front is the one used last; the others keep the order
    // of the session. It opens last, so that it shows in front.
    let chosen = windows.remove(front.min(windows.len() - 1));
    let mut order = vec![chosen.0.id];
    order.extend(windows.iter().map(|(workspace, _)| workspace.id));
    editor.borrow_mut().reorder(&order);
    windows.reverse();
    windows.push(chosen);
    Started {
        windows,
        editor: Rc::clone(&editor),
        new_window: Box::new(move || {
            // Without a window nobody was told of a change of the settings.
            editor.borrow_mut().settings.follow();
            Box::new(Workspace::with_editor(Rc::clone(&editor)))
        }),
    }
}

/// Brings back the texts that an end without a goodbye left and that no tab of
/// the session has, each in the window with the folder that it had, or else in
/// the one used last.
fn bring_back_copies(editor: &SharedEditor, windows: &mut Vec<(Workspace, Option<Placement>)>) {
    let left = editor.borrow_mut().copies.take_all();
    if left.is_empty() {
        return;
    }
    if windows.is_empty() {
        windows.push((Workspace::with_editor(Rc::clone(editor)), None));
    }
    let folder_of = |workspace: &Workspace| {
        let tree = workspace.tree.as_ref();
        tree.and_then(|tree| file_key(&tree.root))
    };
    let followed = editor.borrow().followed.clone();
    for left in left {
        let folder = { left.folder() }.filter(|folder| followed.reaches(folder));
        let folder = folder.and_then(file_key);
        let mut places = windows.iter();
        let place = places.position(|(workspace, _)| folder_of(workspace) == folder);
        let (workspace, _) = &mut windows[place.unwrap_or(0)];
        // One whose file lies on another computer by now waits, as its tab would.
        if left.leads_away(&followed) {
            let (index, tab) = left.tab();
            let waiting = &mut workspace.unreached.tabs;
            if !waiting.iter().any(|(_, known)| known.path == tab.path) {
                waiting.push((index, tab));
            }
            editor.borrow_mut().copies.leave(left);
            continue;
        }
        let mut conventions = workspace.conventions();
        workspace.bring_back_copy(left, &mut conventions);
    }
}

#[cfg(test)]
mod tests {
    use super::{Editor, WindowRecord, place_below, spelled, spelled_as};
    use crate::testing::Place;
    use std::path::Path;

    #[test]
    fn the_window_used_last_comes_first_and_the_others_keep_their_order() {
        let mut editor = Editor::new(None);
        editor.windows = (1..=4).map(|id| (id, WindowRecord::default())).collect();
        // One that is gone meanwhile changes nothing.
        editor.reorder(&[3, 9, 1]);
        let ids: Vec<u64> = editor.windows.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [3, 1, 2, 4]);
    }

    #[test]
    fn a_path_takes_the_spelling_of_the_disk() {
        let of = |path: &str, real: &str| {
            let path = spelled_as(Path::new(path), Path::new(real));
            path.to_str().expect("a path").replace('\\', "/")
        };
        assert_eq!(
            of("/work/SRC/Main.RS", "/Work/src/main.rs"),
            "/Work/src/main.rs"
        );
        // Up to a name that leads elsewhere, which stays as typed.
        assert_eq!(
            of("/work/Link/SRC/a.RS", "/else/src/a.rs"),
            "/work/Link/src/a.rs"
        );
        assert_eq!(of("/work/link", "/else/file"), "/work/link");
        assert_eq!(of("/work/../else/A.txt", "/else/a.txt"), "/else/a.txt");
        assert_eq!(of("/", "/"), "/");
        // On Windows the final path has a prefix that nobody types, and the
        // letter of a drive is an upper one.
        if cfg!(windows) {
            assert_eq!(of(r"c:\WORK\a.TXT", r"\\?\C:\work\a.txt"), "C:/work/a.txt");
            assert_eq!(of(r"c:\", r"\\?\C:\"), "C:/");
            let shared = r"\\?\UNC\Server\Share\work\a.txt";
            assert_eq!(
                of(r"\\Server\Share\WORK\a.TXT", shared),
                "//Server/Share/work/a.txt"
            );
        }
    }

    #[test]
    fn a_link_in_a_path_stays() {
        let place = Place::new("spelled-link");
        place.write("Target/File.txt", "");
        place.link("Link", &place.join("Target"));
        for name in ["Link/File.txt", "Target/File.txt", "Link"] {
            assert_eq!(spelled(&place.join(name)), place.join(name), "{name}");
        }
        // What does not exist has no spelling yet.
        assert_eq!(spelled(&place.join("NEW.txt")), place.join("NEW.txt"));
        // Windows takes a folder and `..` behind it for nothing, whether the
        // folder is there or not.
        if cfg!(windows) {
            for name in [r"Target\..\Target\File.txt", r"None\..\Target\File.txt"] {
                let spelled = spelled(&place.join(name));
                assert_eq!(spelled, place.join("Target/File.txt"), "{name}");
            }
        }
        if place.join("TARGET").is_dir() {
            for (typed, name) in [
                ("LINK/FILE.TXT", "LINK/File.txt"),
                ("target/file.txt", "Target/File.txt"),
            ] {
                let spelled = spelled(&place.join(typed));
                let spelled = spelled.strip_prefix(&place.0).expect("in the folder");
                assert_eq!(spelled, Path::new(name));
            }
        }
    }

    #[test]
    fn a_place_below_a_folder_starts_behind_a_separator() {
        assert_eq!(
            place_below("/a/b", "/a/b/c/d.txt"),
            Some("c/d.txt".to_owned())
        );
        assert_eq!(place_below("/", "/c.txt"), Some("c.txt".to_owned()));
        for elsewhere in ["/a/bc/d.txt", "/a/b", "/x"] {
            assert_eq!(place_below("/a/b", elsewhere), None, "{elsewhere}");
        }
    }
}
