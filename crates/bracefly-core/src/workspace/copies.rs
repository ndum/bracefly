//! Copies of texts that are not saved. A text that automatic saving does not
//! write, such as one without a file, one whose file another program changed,
//! or any one while automatic saving is off, would be lost when the editor ends
//! without a goodbye: at an error of its own, when the power fails, or when its
//! process is stopped. So a copy of it goes into a folder beside the session
//! file, a pause after its last change, and the next start brings it back as an
//! unsaved tab.
//!
//! A copy is there for as long as its text needs it. The document owns its file
//! ([`CopyFile`]), which goes when the text is saved or its last tab closes. An
//! orderly end closes every tab, after its question, so what lies in the folder
//! at a start was left by an end without a goodbye.
//!
//! Each copy is one file that says everything about itself: what the editor
//! knew of the text ([`Head`]) as TOML, a line with `---`, and the text in
//! UTF-8. It is read beside the windows, like every file.
//!
//! Two editors can run with one session, as when one user is logged in twice.
//! The folder belongs to the one that holds its lock; the other one neither
//! takes copies nor makes any.

use std::convert::Infallible;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::Workspace;
use super::document::Document;
use super::editor::Editor;
use super::outside;
use super::pause::Unsaved;
use super::saving::waits_since;
use super::session::{TabRecord, count_of, path_of, path_value, tab_of, tab_table};
use super::sides::Side;
use super::unread::Wanted;
use crate::comparing::BLOCK;
use crate::editorconfig::{Conventions, Properties};
use crate::encoding::Encoding;
use crate::file::{LineEnding, TextFile, WriteOut, file_key};
use crate::near::Followed;
use crate::reading::Reader;
use crate::save::{FileStamp, Version, Writer};
use crate::toml::{self, Table, Value};
use crate::ui::{Language, Platform};
use crate::view::TextView;

/// The folder of the copies, beside the session file.
const FOLDER: &str = "unsaved";
/// The file in it whose lock tells whose the folder is.
const LOCK: &str = "lock";
/// How the file of a copy ends, after its number.
const ENDING: &str = ".txt";
/// The line between what a copy says of its text and the text.
const LINE: &str = "---\n";
/// Within how many bytes that line stands.
const LONGEST: u64 = 256 << 10;

/// What a copy says of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Head {
    /// The file of the text, an empty path for one without, and the place of
    /// its tab.
    tab: TabRecord,
    /// The folder of the window with the tab.
    folder: Option<PathBuf>,
    /// Where the tab stood in the row, and whether it was the active one.
    index: usize,
    is_active: bool,
    /// How the file is to hold the text.
    encoding: Encoding,
    line_ending: LineEnding,
    /// How the file was when the editor read or wrote it last, by which it
    /// tells whether another program changed it since.
    stamp: Option<FileStamp>,
}

/// `time` in nanoseconds since 1970, less than zero for one before.
fn nanoseconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos())
            .ok()
            .map(|before| -before),
    }
}

/// The time that [`nanoseconds`] gave as `number`.
fn time_of(number: i64) -> Option<SystemTime> {
    let distance = Duration::from_nanos(number.unsigned_abs());
    if number < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}

impl Head {
    /// It as TOML.
    fn text(&self) -> String {
        let mut table: Table = vec![("version".to_owned(), Value::Integer(1))];
        let mut add = |name: &str, value: Value| table.push((name.to_owned(), value));
        if let Some(folder) = &self.folder {
            add("folder", path_value(folder));
        }
        add(
            "index",
            Value::Integer(i64::try_from(self.index).unwrap_or(0)),
        );
        add("active", Value::Boolean(self.is_active));
        let encoding = self.encoding.name(Language::English).into_owned();
        add("encoding", Value::String(encoding));
        let line_ending = self.line_ending.name().to_owned();
        add("line_ending", Value::String(line_ending));
        let stamp = self.stamp.and_then(|stamp| {
            let (modified, length) = (nanoseconds(stamp.modified)?, i64::try_from(stamp.len).ok()?);
            Some((modified, length, stamp.protected))
        });
        if let Some((modified, length, protected)) = stamp {
            add("modified", Value::Integer(modified));
            add("length", Value::Integer(length));
            add("protected", Value::Boolean(protected));
        }
        add("tab", Value::Table(tab_table(&self.tab)));
        toml::write(
            &table,
            "A text of Bracefly that is not saved. The text begins after the line with\nthree hyphens. The editor removes this file when the text is saved or closed.",
        )
    }

    /// What `text` says, if it is one of these.
    fn read(text: &str) -> Option<Self> {
        let table = toml::parse(text).ok()?;
        let get = |name| toml::get(&table, name);
        if count_of(get("version")) != Some(1) {
            return None;
        }
        let encoding = get("encoding").and_then(Value::as_str)?;
        let line_ending = get("line_ending").and_then(Value::as_str)?;
        let whole = |name| get(name).and_then(Value::as_integer);
        let stamp = || {
            Some(FileStamp {
                modified: time_of(whole("modified")?)?,
                len: u64::try_from(whole("length")?).ok()?,
                protected: get("protected").and_then(Value::as_bool)?,
            })
        };
        let is = |known: &Encoding| known.name(Language::English) == encoding;
        Some(Self {
            tab: tab_of(get("tab").and_then(Value::as_table)?),
            folder: path_of(get("folder")),
            index: count_of(get("index")).unwrap_or(0),
            is_active: get("active").and_then(Value::as_bool).unwrap_or(false),
            encoding: Encoding::ALL.into_iter().find(is)?,
            line_ending: LineEnding::ALL
                .into_iter()
                .find(|known| known.name() == line_ending)?,
            stamp: stamp(),
        })
    }

    /// The file of the text, if it has one.
    fn path(&self) -> Option<&Path> {
        let path = self.tab.path.as_path();
        (!path.as_os_str().is_empty()).then_some(path)
    }
}

/// A copy that an end without a goodbye left.
#[derive(Debug)]
pub(super) struct Left {
    file: PathBuf,
    head: Head,
    /// How many bytes of the file come before the text.
    before: usize,
}

impl Left {
    /// The copy in `file`, if it is one.
    fn of(file: PathBuf) -> Option<Self> {
        let mut start = Vec::new();
        let opened = File::open(&file).ok()?;
        opened.take(LONGEST).read_to_end(&mut start).ok()?;
        let line = format!("\n{LINE}");
        let is_line = |bytes: &[u8]| bytes == line.as_bytes();
        let head = start.windows(line.len()).position(is_line)? + 1;
        Some(Self {
            head: Head::read(std::str::from_utf8(&start[..head]).ok()?)?,
            before: head + LINE.len(),
            file,
        })
    }

    /// The folder of the window that had the text.
    pub(super) fn folder(&self) -> Option<&Path> {
        self.head.folder.as_deref()
    }

    /// Whether a link, but none of those `followed`, puts its file on another computer.
    pub(super) fn leads_away(&self, followed: &Followed) -> bool {
        { self.head.path() }.is_some_and(|path| !followed.reaches(path))
    }

    /// Its tab, with the place that it had in the row.
    pub(super) fn tab(&self) -> (usize, TabRecord) {
        (self.head.index, self.head.tab.clone())
    }
}

/// The copies of an editor.
#[derive(Debug, Default)]
pub(super) struct Copies {
    /// Where they lie; `None` for an editor without a session, and for one
    /// whose folder belongs to another editor.
    folder: Option<PathBuf>,
    /// The file whose lock the editor holds for as long as it runs.
    lock: Option<File>,
    /// What the last end left and no tab has yet.
    left: Vec<Left>,
    /// The number of the last copy.
    last: u64,
}

/// The number of the copy with the name `name`.
fn number_of(name: &OsStr) -> Option<u64> {
    name.to_str()?.strip_suffix(ENDING)?.parse().ok()
}

impl Copies {
    /// Lets go of the lock, as the system does for a process that ends.
    #[cfg(test)]
    pub(super) fn end(&mut self) {
        self.lock = None;
    }

    /// The copies beside the session file `session`, with those that the last
    /// end left there.
    pub(super) fn beside(session: Option<&Path>) -> Self {
        let folder = session.and_then(Path::parent);
        let mut copies = Self {
            folder: folder.map(|folder| folder.join(FOLDER)),
            ..Self::default()
        };
        if copies.folder.as_deref().is_some_and(Path::is_dir) && copies.claim() {
            copies.gather();
        }
        copies
    }

    /// Makes the folder and takes its lock; returns whether the editor has it.
    fn claim(&mut self) -> bool {
        if self.lock.is_some() {
            return true;
        }
        let Some(folder) = &self.folder else {
            return false;
        };
        let lock = fs::create_dir_all(folder).and_then(|()| File::create(folder.join(LOCK)));
        self.lock = lock.ok().filter(|lock| lock.try_lock().is_ok());
        if self.lock.is_none() {
            // Another editor has it, or the system does not let it be made.
            self.folder = None;
        }
        self.lock.is_some()
    }

    /// Finds what the last end left, and removes the half-written files.
    fn gather(&mut self) {
        let entries = self.folder.as_deref().map(fs::read_dir);
        for entry in entries.into_iter().flatten().flatten().flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                let _ = fs::remove_file(entry.path());
                continue;
            }
            let Some(number) = number_of(&name) else {
                continue;
            };
            self.last = self.last.max(number);
            // Each takes its place in a row that has those before it.
            if let Some(left) = Left::of(entry.path()) {
                let is_before = |other: &Left| other.head.index <= left.head.index;
                let place = self.left.partition_point(is_before);
                self.left.insert(place, left);
            }
        }
    }

    /// Whether a copy of the text of the file at `path` is left. No other copy is asked for
    /// that lies behind a link to another computer which is not among `followed`.
    pub(super) fn has(&self, path: &Path, followed: &Followed) -> bool {
        self.place_of(path, followed).is_some()
    }

    fn place_of(&self, path: &Path, followed: &Followed) -> Option<usize> {
        if self.left.is_empty() {
            return None;
        }
        let key = file_key(path)?;
        let is_it = |left: &Left| {
            let own = left.head.path().filter(|_| !left.leads_away(followed));
            own.and_then(file_key).as_ref() == Some(&key)
        };
        self.left.iter().position(is_it)
    }

    /// Takes the copy that is left of the text of the file at `path`.
    pub(super) fn take(&mut self, path: &Path, followed: &Followed) -> Option<Left> {
        self.place_of(path, followed)
            .map(|index| self.left.remove(index))
    }

    /// Leaves `left` for the next start.
    pub(super) fn leave(&mut self, left: Left) {
        self.left.push(left);
    }

    /// Takes all that are left, those further to the left in their rows first.
    pub(super) fn take_all(&mut self) -> Vec<Left> {
        std::mem::take(&mut self.left)
    }

    /// The file of another copy, if the editor has the folder.
    fn next(&mut self) -> Option<PathBuf> {
        let had_it = self.lock.is_some();
        if !self.claim() {
            return None;
        }
        if !had_it {
            // There was no folder at the start. Another editor can have made it since and
            // ended without a goodbye: its copies wait there for the next start.
            let entries = self.folder.as_deref().map(fs::read_dir);
            let entries = entries.into_iter().flatten().flatten().flatten();
            let numbers = entries.filter_map(|entry| number_of(&entry.file_name()));
            self.last = numbers.fold(self.last, u64::max);
        }
        self.last += 1;
        let name = format!("{}{ENDING}", self.last);
        self.folder.as_deref().map(|folder| folder.join(name))
    }
}

/// What a copy holds of a document, by which it tells whether there is
/// something newer.
#[derive(Debug)]
struct Holds {
    side: Option<Side>,
    version: Version,
    line_ending: LineEnding,
    path: Option<PathBuf>,
    stamp: Option<FileStamp>,
}

impl Holds {
    fn of(document: &Document) -> Self {
        Self {
            side: document.copied.side,
            version: document.view.version(),
            line_ending: document.view.line_ending,
            path: document.view.path.clone(),
            stamp: document.stamp,
        }
    }

    /// Whether `document` is still as the copy has it.
    fn is_all_of(&self, document: &Document) -> bool {
        self.side == document.copied.side
            && self.version == document.view.version()
            && self.line_ending == document.view.line_ending
            && self.path == document.view.path
            && self.stamp == document.stamp
    }
}

/// The file of a copy, which goes with this value.
#[derive(Debug)]
struct CopyFile {
    path: PathBuf,
    holds: Holds,
    /// What writes it; `None` for one that no write of this run has touched.
    writer: Option<Writer>,
    /// Ends a write that still runs when nobody wants the copy any more.
    is_unwanted: Arc<AtomicBool>,
}

impl CopyFile {
    /// The file at `path`, which holds `document` as it is.
    fn at(path: PathBuf, document: &Document) -> Self {
        Self {
            path,
            holds: Holds::of(document),
            writer: None,
            is_unwanted: Arc::default(),
        }
    }
}

impl Drop for CopyFile {
    fn drop(&mut self) {
        self.is_unwanted.store(true, Ordering::Relaxed);
        // A file that is not there, or that somebody keeps from being
        // removed, is no reason to stop.
        let remove = || drop(fs::remove_file(&self.path));
        let Some(writer) = &self.writer else {
            return remove();
        };
        // No write that waits still comes after this one.
        let Ok(_) = writer.alone(&self.path, u64::MAX, |_| {
            remove();
            Ok::<(), Infallible>(())
        });
    }
}

/// What goes into the file of a copy.
struct Contents {
    head: String,
    text: TextFile,
    is_unwanted: Arc<AtomicBool>,
}

impl WriteOut for Contents {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        to.write_all(self.head.as_bytes())?;
        to.write_all(LINE.as_bytes())?;
        let text = &self.text.text;
        let pieces = text.chunks(0..text.len_bytes());
        Encoding::Utf8.in_blocks(pieces, BLOCK, |block| {
            if self.is_unwanted.load(Ordering::Relaxed) {
                return Err(io::Error::other("nobody wants the copy any more"));
            }
            to.write_all(block)
        })
    }
}

/// How the copy of a document stands.
#[derive(Debug, Default)]
pub(super) struct Copied {
    /// The side on which its tab stands; `None` for a text on both.
    side: Option<Side>,
    /// The version of the text that has no copy yet, and since when.
    waits: Option<(Version, Unsaved)>,
    file: Option<CopyFile>,
    /// The copy that the text is being read from.
    left: Option<Left>,
}

impl Copied {
    /// The file of the copy that the text is to come back from and is not
    /// there yet.
    pub(super) fn left_in(&self) -> Option<&Path> {
        self.left.as_ref().map(|left| left.file.as_path())
    }

    /// The pause after the last change is over.
    #[cfg(test)]
    pub(super) fn pause_passes(&mut self) {
        let over = |since| Unsaved::at_once(Some(since), Instant::now());
        self.waits = self.waits.map(|(version, since)| (version, over(since)));
    }
}

impl Document {
    /// The document of the text of which `left` is the copy, as it was before
    /// the end without a goodbye; `reader` begins to read it. `properties` is
    /// what is said of its file.
    ///
    /// # Errors
    ///
    /// If the copy is gone.
    pub(super) fn of_copy(left: Left, properties: Properties, reader: &Reader) -> io::Result<Self> {
        let mut view = match left.head.path() {
            Some(path) => TextView::new_file(path.to_path_buf(), properties),
            None => TextView::without_file(properties),
        };
        view.choose(left.head.tab.choices);
        let mut document = Self::new(view, None);
        document.reader = reader.clone();
        document.copied.left = Some(left);
        document.begin_reading(false)?;
        document.note_end();
        Ok(document)
    }

    /// Takes the text of its copy, which is there now as `read`. What has
    /// become of its file since shows as every change from outside does, and
    /// when nothing is in the way the text is saved after the pause.
    pub(super) fn begin_from_copy(&mut self, read: &TextFile) {
        let Some(Left { file, head, before }) = self.copied.left.take() else {
            return;
        };
        let mut text = read.text.clone();
        // Another program can have been at the copy since its head was read.
        text.remove(0..text.floor_char_boundary(before.min(text.len_bytes())));
        self.begin(TextFile { text, ..*read }, None);
        self.view.begin_unsaved(head.encoding, head.line_ending);
        self.stamp = head.stamp;
        self.writes_over = true;
        self.copied.side = Some(head.tab.side);
        self.copied.file = Some(CopyFile::at(file, self));
        self.edited();
        outside::look(self);
    }

    /// When the text is to be copied: `pause` after its last change, and later
    /// for a very large one, as for a save. `None` when it needs no copy,
    /// because it has one already or, with `is_automatic`, is about to be saved
    /// by itself. The copy of a text without changes goes.
    fn copy_due(&mut self, is_automatic: bool, pause: Duration, now: Instant) -> Option<Instant> {
        if self.unread.is_some() {
            return None;
        }
        if !self.view.modified {
            self.copied = Copied::default();
            return None;
        }
        let file = self.copied.file.as_ref();
        if file.is_some_and(|file| file.holds.is_all_of(self)) {
            return None;
        }
        let version = self.view.version();
        let before = self.copied.waits;
        let since = match before {
            Some((known, since)) if known == version => since,
            _ => Unsaved::again(before.map(|(_, since)| since), now),
        };
        self.copied.waits = Some((version, since));
        if self.saving.is_some() || (is_automatic && waits_since(self).is_some()) {
            return None;
        }
        Some(since.due(self.view.text.len_bytes(), pause))
    }
}

impl Editor {
    /// Copies the text of `document`, whose tab has the place that `tab` and
    /// the others say, in the background.
    fn copy(
        &mut self,
        document: &mut Document,
        (tab, folder): (TabRecord, Option<PathBuf>),
        (index, is_active): (usize, bool),
        platform: &mut dyn Platform,
    ) {
        document.copied.waits = None;
        let known = document.copied.file.take();
        let file = known.or_else(|| self.copies.next().map(|path| CopyFile::at(path, document)));
        let Some(mut file) = file else {
            return;
        };
        let (writer, number) = (self.writer(platform), self.next_write());
        let view = &document.view;
        let head = Head {
            tab,
            folder,
            index,
            is_active,
            encoding: view.encoding,
            line_ending: view.line_ending,
            stamp: document.stamp,
        };
        let contents = Contents {
            head: head.text(),
            text: view.text_file(),
            is_unwanted: Arc::clone(&file.is_unwanted),
        };
        let path = file.path.clone();
        file.holds = Holds::of(document);
        file.writer = Some(writer.clone());
        document.copied.file = Some(file);
        platform.run_in_background(Box::new(move || {
            // A copy that cannot be written is tried again with the next
            // change.
            let _ = writer.alone(&path, number, |replace| {
                replace.write_file(&path, &contents)
            });
            None
        }));
    }
}

impl Workspace {
    /// Copies the texts of the window that need it by now, and returns how
    /// long until the next one does.
    pub(super) fn schedule_copies(&self, platform: &mut dyn Platform) -> Option<Duration> {
        let (is_automatic, pause) = {
            let settings = self.settings();
            (settings.save_pause().is_some(), settings.typing_pause())
        };
        self.copy_texts(is_automatic, pause, platform)
    }

    /// Copies all of them now, also those that are about to be saved by themselves.
    pub(super) fn copy_at_once(&self, platform: &mut dyn Platform) {
        self.copy_texts(false, Duration::ZERO, platform);
    }

    fn copy_texts(
        &self,
        is_automatic: bool,
        pause: Duration,
        platform: &mut dyn Platform,
    ) -> Option<Duration> {
        self.editor.borrow().copies.folder.as_ref()?;
        let now = Instant::now();
        let mut next = None::<Duration>;
        let active = self.tabs.active_index();
        for (index, tab) in self.tabs.iter().enumerate() {
            // Of a text on both sides the tab with the keys comes back.
            if !self.stands_for_text(index) {
                continue;
            }
            let side = self.tabs.side_of(index);
            let is_alone = self.twin(index).is_none();
            let mut document = tab.doc_mut();
            document.copied.side = is_alone.then_some(side);
            let due = document.copy_due(is_automatic, pause, now);
            drop(document);
            let Some(due) = due else {
                continue;
            };
            if due > now {
                let wait = due - now;
                next = Some(next.map_or(wait, |next| next.min(wait)));
                continue;
            }
            let folder = self.tree.as_ref().map(|tree| tree.root.clone());
            let place = (index, index == active);
            let record = (
                TabRecord {
                    side,
                    ..tab.place()
                },
                folder,
            );
            let mut editor = self.editor.borrow_mut();
            editor.copy(&mut tab.doc_mut(), record, place, platform);
        }
        next
    }

    /// Nothing is left to bring back: the user has decided about every text of
    /// the window.
    pub(super) fn drop_copies(&self) {
        for tab in self.tabs.iter() {
            tab.doc_mut().copied = Copied::default();
        }
    }

    /// Brings the text of which `left` is the copy back as an unsaved tab, at
    /// its place in the row.
    pub(super) fn bring_back_copy(&mut self, left: Left, conventions: &mut Conventions) {
        let (index, is_active) = (left.head.index, left.head.is_active);
        let side = left.head.tab.side;
        let place = Wanted::Tab(left.head.tab.clone());
        let properties = match left.head.path() {
            Some(path) => conventions.of(path),
            None => conventions.without_file(),
        };
        let reader = self.editor.borrow().reader.clone();
        let Ok(document) = Document::of_copy(left, properties, &reader) else {
            return;
        };
        self.add_new(document);
        let mut tab = self.tabs.remove(self.tabs.active_index());
        tab.wanted = Some(place);
        let index = match self.lone_right {
            Some(_) if side == Side::Left => {
                self.lone_right = None;
                let index = self.tabs.insert(side, 0, tab);
                self.tabs.part(index + 1);
                index
            }
            Some(before) => {
                let place = index.saturating_sub(before);
                self.tabs.insert(Side::Left, place, tab)
            }
            None => {
                let start = self.tabs.of(side).start;
                self.tabs.insert(side, index.saturating_sub(start), tab)
            }
        };
        let is_active = is_active || self.tabs.len() == 1;
        self.activate(if is_active {
            index
        } else {
            self.tabs.active_index()
        });
    }
}

#[cfg(test)]
mod tests;
