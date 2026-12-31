//! The text of a file and the state of its saving, shared by the tabs that show
//! the file in any window (a file open in two windows has one text). The view
//! holds the cursors, the selection and the first line of the tab that used it
//! last; those of the other tabs wait in the document and move along with the
//! changes made meanwhile when their tab is used again. With the file in one
//! tab only, nothing ever waits.

use std::borrow::Cow;
use std::cell::{Ref, RefCell, RefMut};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use super::about::Own;
use super::copies::Copied;
use super::earlier;
use super::formatting::Unformatted;
use super::notice::Notice;
use super::outside::{self, Outside, Renewal};
use super::page::Page;
use super::pause::Unsaved;
use super::preview::Preview;
use super::repository::Base;
use super::search::Bar;
use super::session::TabRecord;
use super::sides::Side;
use super::unread::{Missing, Unread, Wanted};
use crate::chronicle::{self, Former};
use crate::commands;
use crate::editorconfig::Properties;
use crate::encoding::{Encoding, Fallback, Lacking};
use crate::file::{self, Lock, TextFile, WriteError, file_key};
use crate::history::State;
use crate::icons::Icon;
use crate::near::Followed;
use crate::reading::{Compared, Reader, Unreadable};
use crate::rope::Rope;
use crate::save::{FileStamp, Known, Version};
use crate::ui::Language;
use crate::view::{Look, Scroll, TextView, ViewState};
use crate::work::Work;

/// A write of a text that runs in the background.
#[derive(Debug)]
pub(super) struct Saving {
    /// Its number.
    pub(super) number: u64,
    /// The window that began it, which is told of its end.
    pub(super) window: u64,
    /// What it writes of the text.
    pub(super) version: Version,
    /// The write itself, which gives the stamp of the file after it, none when
    /// a newer write had written the file already, or why it is not written.
    pub(super) work: Work<Result<Option<FileStamp>, WriteError>>,
}

/// How a document looks in every window that shows it, its cursors aside.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    /// The text.
    text: Look,
    /// What shows in its place.
    missing: Option<Missing>,
    /// Its tab: whether it has unsaved changes, what another program did to
    /// the file, and whether the changes cannot be saved.
    tab: (bool, Option<Outside>, bool),
    /// The bar above it.
    notice: Option<Notice>,
    /// How often it was held against another commit.
    versions: u64,
    /// Why it cannot be changed, which the status bar shows.
    lock: Option<Lock>,
}

/// The text of a file and how its saving stands.
#[derive(Debug, Default)]
pub(super) struct Document {
    /// The text, its history and its file, with the cursors of the tab
    /// `owner`; reading the text, the file or the history needs no tab,
    /// but the cursors are those of the owner.
    pub(super) view: TextView,
    /// Why the text is not there, as long as it is not. The view has an empty
    /// one then.
    pub(super) unread: Option<Unread>,
    /// How the file is read.
    pub(super) reader: Reader,
    /// The tab whose cursors are in the view; zero for none.
    owner: u64,
    /// The cursors of the other tabs that show the text.
    parked: Vec<(u64, ViewState)>,
    /// Since when changes of the text wait to be saved by themselves.
    pub(super) unsaved: Option<Unsaved>,
    /// How the copy of a text stands that is not saved.
    pub(super) copied: Copied,
    /// The write of the text that runs in the background.
    pub(super) saving: Option<Saving>,
    /// The number of the last write of the text in the background. When its
    /// window closed before it ended, nobody noted how it left the file.
    pub(super) last_write: Option<u64>,
    /// Whether to write again once the running write has ended.
    pub(super) again: bool,
    /// The text that the file had before the last write, when the user was back
    /// at it by the end of that: it is saved as it was, without tidying it.
    pub(super) undone: Option<Version>,
    /// Why the last save failed. After a failure of the system, automatic
    /// saving waits until a save of the file succeeds; a character that the
    /// encoding lacks stops it until the next change.
    pub(super) failure: Option<WriteError>,
    /// Why the text cannot be changed, as far as that is known; see
    /// [`Self::locked`].
    pub(super) lock: Option<Lock>,
    /// Which text of the editor itself it is, if it is one.
    pub(super) own: Option<Own>,
    /// Whether the bar tells of the lock, because it stood in the way.
    pub(super) refused: bool,
    /// The character that kept the text from taking another encoding, while the
    /// bar tells of it.
    pub(super) lacking: Option<Lacking>,
    /// What kept the text from being formatted, while the bar tells of it.
    pub(super) unformatted: Option<Rc<Unformatted>>,
    /// The file as the editor last read or wrote it, for telling its own saves
    /// apart.
    pub(super) stamp: Option<FileStamp>,
    /// The file behind the link that lies at the path of the document, if one
    /// does: another program can change it there, too.
    pub(super) behind: Option<PathBuf>,
    /// The same at the time when the text was read from there or written there.
    /// Somebody else can put another link in its place.
    pub(super) end: Option<PathBuf>,
    /// The final path of the folder of the document, which a link can lead
    /// to; `None` while it is not there.
    pub(super) folder: Option<PathBuf>,
    /// The final path of the file, as [`file_key`] gave it at the last look
    /// at where the path leads; see [`Self::key`].
    key: Option<String>,
    /// What another program did to the file, while the user has not decided.
    pub(super) outside: Option<Outside>,
    /// The links to other computers that the user has agreed to. By any other one on the way
    /// nobody looks at the file.
    pub(super) followed: Followed,
    /// The change of the file that is held against the text.
    pub(super) renewal: Option<Renewal>,
    /// Until when the file is left alone after that, because it took its
    /// time.
    pub(super) rests: Option<Instant>,
    /// Why Reload did not bring the text of the file, until a box says so.
    pub(super) unrenewed: Option<Unreadable>,
    /// Whether the file is checked again once the running write or read of it
    /// has ended, or once it was left alone long enough.
    pub(super) recheck: bool,
    /// The states of the text that replacings in the folder left, each with the
    /// number of its replacing.
    pub(super) replaced: Vec<(u64, State)>,
    /// The text that the file had when it was read, until a save has handed it to
    /// the local history.
    was: Option<Former>,
    /// Whether the write that runs hands it over.
    hands_over: bool,
    /// Texts that the file had and that are due there.
    due: Vec<Former>,
    /// Whether the next save writes over a text that the editor does not know:
    /// what another program wrote and the user decided against, or what the file
    /// has while the text comes from its copy.
    pub(super) writes_over: bool,
    /// What the last commit has of the file, for the bars beside the lines.
    pub(super) base: Base,
    /// How the document looked when the other windows were told of it; `None`
    /// when it has just opened or the file has a new name since.
    pub(super) told: Option<Shown>,
}

/// `text` for the local history, as the file had it with `stamp`, whichever
/// program wrote it; `None` for one that is not kept.
fn found(text: &Rope, stamp: FileStamp) -> Option<Former> {
    chronicle::has_room_for(text).then(|| Former {
        text: text.clone(),
        since: stamp.modified,
        is_own: false,
    })
}

/// A document as the tabs share it.
pub(super) type Shared = Rc<RefCell<Document>>;

impl Document {
    /// The document of `view`, whose file had `stamp` when it was read.
    pub(super) fn new(view: TextView, stamp: Option<FileStamp>) -> Self {
        Self {
            view,
            stamp,
            ..Self::default()
        }
    }

    /// The document of a tab that shows a page of its own: empty, and no
    /// text to anything that works on one.
    pub(super) fn of_page() -> Self {
        Self {
            lock: Some(Lock::NotText),
            ..Self::default()
        }
    }

    /// The document of the editor's `own` text, which belongs to no file and
    /// which nobody can change.
    pub(super) fn of_own(own: Own, language: Language, properties: Properties) -> Self {
        let mut document = Self::new(TextView::without_file(properties), None);
        document.own = Some(own);
        document.retell(&own.text(language));
        document.view.choose_language(own.language());
        document.view.begin_anew();
        document
    }

    /// Gives a text of the editor itself `text`, which says the same in another
    /// language.
    pub(super) fn retell(&mut self, text: &str) {
        self.view.reload(TextFile {
            text: Rope::from(text),
            ..TextFile::default()
        });
        self.lock = Some(Lock::Own);
    }

    /// The document of the file at `path`, of which `properties` is said and
    /// which `reader` begins to read, as [`Self::begin_reading`] does. Why the
    /// system does not let a file be read shows in its tab.
    ///
    /// # Errors
    ///
    /// If no file is there.
    pub(super) fn open(
        path: &Path,
        properties: Properties,
        reader: &Reader,
        with_digest: bool,
    ) -> io::Result<Self> {
        let view = TextView::new_file(path.to_path_buf(), properties);
        let mut document = Self {
            reader: reader.clone(),
            ..Self::new(view, None)
        };
        document.begin_reading(with_digest)?;
        document.note_end();
        Ok(document)
    }

    /// Begins to read the file of a document that has no text, or the copy that
    /// its text is to come back from; with `with_digest` the digest of the text
    /// is wanted, too.
    ///
    /// # Errors
    ///
    /// If no file is there; nothing has changed then.
    pub(super) fn begin_reading(&mut self, with_digest: bool) -> io::Result<()> {
        let (reading, stamp) = if let Some(copy) = self.copied.left_in() {
            (self.reader.read(copy, Encoding::Utf8, false)?.0, None)
        } else if let Some(path) = &self.view.path {
            self.reader.read(path, self.fallback(), with_digest)?
        } else {
            return Ok(());
        };
        self.unread = Some(Unread::Reading(reading, None));
        self.lock = None;
        self.stamp = stamp;
        self.outside = None;
        Ok(())
    }

    /// Gives the document the text of its file, which it did not have: that of
    /// `file`, with `lock`, why it cannot be changed.
    pub(super) fn begin(&mut self, file: TextFile, lock: Option<Lock>) {
        let path = self.view.path.take();
        let is_whole = !file.lossy && lock != Some(Lock::NotText);
        let stamp = self.stamp.filter(|_| is_whole);
        self.was = stamp.and_then(|stamp| found(&file.text, stamp));
        self.view = TextView::of_text(file, path, *self.view.properties());
        // The cursors were those of the empty text.
        self.owner = 0;
        self.parked.clear();
        self.unread = None;
        self.lock = lock;
        self.refused = false;
    }

    /// The file as the editor compares files. The document keeps it, because a
    /// file that opens is compared with all that are open, and the system takes
    /// its time to say where a path leads.
    pub(super) fn key(&self) -> Option<Cow<'_, str>> {
        let path = self.view.path.as_deref()?;
        match &self.key {
            Some(key) => Some(Cow::Borrowed(key)),
            // Its folder was not there at the last look.
            None => { self.followed.reaches(path) }.then(|| file_key(path).map(Cow::Owned))?,
        }
    }

    /// Looks again where the path leads, and whether a link lies there or
    /// leads to its folder. Nobody asks behind a link to another computer that the user has
    /// not agreed to.
    pub(super) fn look_behind(&mut self) {
        let path = self.view.path.as_deref();
        let path = path.filter(|path| self.followed.reaches(path));
        self.key = path.and_then(file_key);
        self.behind = path.and_then(file::behind_link);
        let folder = path.and_then(Path::parent);
        self.folder = folder.and_then(|folder| std::fs::canonicalize(folder).ok());
    }

    /// Looks there because the text is that of the file from now on.
    pub(super) fn note_end(&mut self) {
        self.look_behind();
        self.end.clone_from(&self.behind);
    }

    /// Takes the file as another program wrote it, which was `compared` with
    /// the text.
    pub(super) fn take(&mut self, compared: Compared) {
        let Compared {
            stamp,
            renewed,
            lock,
        } = compared;
        self.due.extend(self.was.take());
        if lock == Some(Lock::NotText) {
            // No step of undo leads from the text to a file that has none,
            // because it would put the text into the place of the file.
            let choices = self.view.choices();
            self.begin(TextFile::default(), lock);
            self.view.choose(choices);
            self.replaced.clear();
        } else {
            self.view.renew(renewed);
            let stamp = stamp.filter(|_| lock != Some(Lock::Lossy));
            let text = &self.view.text;
            self.due.extend(stamp.and_then(|stamp| found(text, stamp)));
        }
        self.note_end();
        self.lock = lock;
        self.refused &= lock.is_some();
        self.stamp = stamp;
        self.outside = None;
        self.failure = None;
        self.lacking = None;
        self.unformatted = None;
        self.unsaved = None;
    }

    /// The view for the file at `path`, of which `properties` is said, as Save
    /// As writes it there: one of its own, so that nothing has changed when the
    /// write fails.
    pub(super) fn view_for(&self, path: &Path, properties: Properties) -> TextView {
        let elsewhere = |view: &TextView| self.cursors_elsewhere(view);
        self.view.as_file(path.to_path_buf(), properties, elsewhere)
    }

    /// The file of `view`, which [`Self::view_for`] gave, has its text since
    /// a moment and `stamp`: it is the file of the document from now on. What
    /// a write of the file before tells at its end no longer counts.
    pub(super) fn saved_as(&mut self, view: TextView, stamp: Option<FileStamp>) {
        self.view = view;
        self.note_end();
        self.written(stamp);
        // What the file before had stays with that.
        self.was = None;
        self.due.clear();
        self.writes_over = false;
        self.lacking = None;
        self.unsaved = None;
        self.saving = None;
        self.again = false;
        self.recheck = false;
        self.rests = None;
        // The replacings in files are steps of the file before.
        self.replaced.clear();
        self.told = None;
    }

    /// Tidies a text with unsaved changes for its file before a save, where
    /// `.editorconfig` asks for it. It stays as a replacing in the folder left
    /// it, or as Redo brings one back, because undoing and redoing those go by
    /// the whole text; the next change of the user makes the next save tidy it.
    /// The same goes for the text that the file had before a write during which
    /// the user went back to it. Returns whether the text changed.
    pub(super) fn tidy(&mut self) -> bool {
        let states = [Some(self.view.history_state()), self.view.redo_state()];
        let is_replaced = |state: &State| states.contains(&Some(*state));
        if !self.view.modified
            || self.undone == Some(self.view.version())
            || self.replaced.iter().any(|(_, state)| is_replaced(state))
        {
            return false;
        }
        let elsewhere = self.cursors_elsewhere(&self.view);
        self.view.tidy(elsewhere)
    }

    /// Where the cursors of the tabs that do not have theirs in the view stand
    /// in the text of `view`, the document's own or a copy that went on.
    fn cursors_elsewhere(&self, view: &TextView) -> Vec<usize> {
        let states = self.parked.iter();
        states
            .flat_map(|(_, state)| view.cursors_of(state))
            .collect()
    }

    /// The file has the text and `stamp`: nothing is wrong with it.
    fn written(&mut self, stamp: Option<FileStamp>) {
        self.stamp = stamp.or(self.stamp);
        self.outside = None;
        self.renewal = None;
        self.failure = None;
        self.lock = None;
        self.refused = false;
    }

    /// What a save counts on of the file: a file that is gone is written again
    /// only while nobody else has put one there.
    pub(super) fn known(&self) -> Known {
        Known {
            stamp: self.stamp.filter(|_| self.outside != Some(Outside::Gone)),
            running: self.last_write,
        }
    }

    /// The texts that the file had, for the local history, as a write of another
    /// one begins.
    pub(super) fn take_former(&mut self) -> Vec<Former> {
        let mut texts = std::mem::take(&mut self.due);
        self.hands_over = self.was.is_some();
        texts.extend(self.was.clone());
        texts
    }

    /// Those that another program gave the file meanwhile.
    pub(super) fn take_found(&mut self) -> Vec<Former> {
        std::mem::take(&mut self.due)
    }

    /// Notes what came of writing `version` of the text.
    pub(super) fn note_write(
        &mut self,
        version: Version,
        outcome: Result<Option<FileStamp>, WriteError>,
    ) {
        let handed_over = std::mem::take(&mut self.hands_over);
        match outcome {
            Ok(stamp) => {
                self.was.take_if(|_| handed_over);
                self.undone = (!self.view.modified).then(|| self.view.version());
                self.view.mark_saved(version);
                self.written(stamp);
            }
            Err(WriteError::Locked(lock)) => {
                self.failure = None;
                self.lock = Some(lock);
                self.refused = true;
            }
            // Another program was at the file: looks what it did there. Where
            // the file is as before again, the text is saved after the next
            // pause.
            Err(WriteError::Overtaken) => {
                (self.again, self.recheck) = (false, false);
                outside::look(self);
                if self.outside.is_none() && self.view.modified {
                    self.wait_for_pause();
                }
            }
            Err(error) => {
                // What lies there now is what the editor left, and the next save is not to
                // take it for the work of another program.
                if let (WriteError::Torn(_), Some(path)) = (&error, &self.view.path) {
                    self.stamp = FileStamp::of(path).ok().or(self.stamp);
                }
                self.failure = Some(error);
            }
        }
    }

    /// What the text is called: the name of its file or, for one without,
    /// a name in `language`.
    pub(super) fn name(&self, language: Language) -> String {
        if let Some(name) = self.view.file_name() {
            return name;
        }
        let name = match self.own {
            Some(own) => commands::name(own.command(), language).unwrap_or_default(),
            None => language.pick("Untitled", "Unbenannt"),
        };
        name.into_owned()
    }

    /// Whether there is a text to work on: the file is text, and it is read.
    pub(super) fn is_text(&self) -> bool {
        self.unread.is_none() && self.lock != Some(Lock::NotText)
    }

    /// Whether that is the case only because the user wants to see the file as
    /// text: it has a character for each byte, and nobody can change it.
    pub(super) fn is_made_text(&self) -> bool {
        self.is_text() && self.lock == Some(Lock::Lossy) && self.view.encoding.is_single_byte()
    }

    /// Whether the file turned out to be no text, and the user wants to see it
    /// as one.
    pub(super) fn is_to_be_text(&self) -> bool {
        let is_file = self.view.path.is_some() && self.unread.is_none();
        is_file && self.lock == Some(Lock::NotText) && self.view.choices().as_text
    }

    /// How its file is taken when it is neither marked nor in UTF-8.
    pub(super) fn fallback(&self) -> Fallback {
        Fallback {
            encoding: self.view.properties().single_byte(),
            takes_all: self.view.choices().as_text,
        }
    }

    /// Why the text cannot be changed or written; while the file is gone,
    /// nothing protects it.
    pub(super) fn locked(&self) -> Option<Lock> {
        if self.unread.is_some() {
            return Some(Lock::Unread);
        }
        let is_gone = self.outside == Some(Outside::Gone);
        self.lock.filter(|_| !is_gone || !self.is_text())
    }

    /// Whether the text cannot be changed or written; the bar then tells why.
    pub(super) fn refuses(&mut self) -> bool {
        let is_locked = self.locked().is_some();
        self.refused |= is_locked;
        is_locked
    }

    /// The system lets the editor write the file from now on or, with
    /// `lock`, it does not. The bar tells of that when changes wait to be
    /// saved; without a lock they are saved after the pause.
    pub(super) fn relock(&mut self, lock: Option<Lock>) {
        self.lock = lock;
        self.refused = lock.is_some() && (self.refused || self.view.modified);
        if lock.is_none() && self.view.modified {
            self.wait_for_pause();
        }
    }

    /// The text changed, or how the file is to hold it: that is due to be saved
    /// after the pause, no other encoding is refused any more, and what kept
    /// the text from being formatted can be gone.
    pub(super) fn edited(&mut self) {
        self.wait_for_pause();
        self.lacking = None;
        self.unformatted = None;
    }

    /// The changes of the text are due to be saved after the pause, which
    /// begins now.
    pub(super) fn wait_for_pause(&mut self) {
        self.unsaved = Some(Unsaved::again(self.unsaved, Instant::now()));
    }

    /// Whether the changes of the text cannot be saved as it stands.
    pub(super) fn is_stuck(&self) -> bool {
        self.failure.is_some() || (self.view.modified && self.locked().is_some())
    }

    /// How the document looks now.
    pub(super) fn shown(&self) -> Shown {
        Shown {
            text: self.view.look(),
            missing: self.missing(),
            tab: (self.view.modified, self.outside, self.is_stuck()),
            notice: Notice::of(self),
            versions: self.base.revision(),
            lock: self.locked(),
        }
    }

    /// The view with the cursors of tab `tab` in it.
    pub(super) fn view_of(&mut self, tab: u64) -> &mut TextView {
        if self.owner != tab {
            let mut state = self
                .parked
                .iter()
                .position(|(id, _)| *id == tab)
                .map_or_default(|index| self.parked.swap_remove(index).1);
            self.view.swap_state(&mut state);
            if self.owner != 0 {
                self.parked.push((self.owner, state));
            }
            self.owner = tab;
        }
        &mut self.view
    }

    /// The primary cursor of tab `tab`, the other end of its selection and
    /// where its window stands, for the session.
    pub(super) fn place_of(&self, tab: u64) -> (usize, Option<usize>, Scroll) {
        if self.owner == tab {
            return (
                self.view.cursor,
                self.view.selection_anchor(),
                self.view.scrolled(),
            );
        }
        self.parked
            .iter()
            .find(|(id, _)| *id == tab)
            .map_or_default(|(_, state)| self.view.place_of(state))
    }

    /// Gives tab `tab` the cursors of `state`, as the session keeps them.
    pub(super) fn place(&mut self, tab: u64, state: ViewState) {
        self.forget(tab);
        self.parked.push((tab, state));
        // The next use installs them, moved onto places of the text.
        self.view_of(tab);
    }

    /// Moves the cursors of tab `tab` along with the changes of the text
    /// before its record of them no longer reaches back so far.
    pub(super) fn keep_up(&mut self, tab: u64) {
        if let Some((_, state)) = self.parked.iter_mut().find(|(id, _)| *id == tab) {
            self.view.keep_state(state);
        }
    }

    /// Forgets the cursors of tab `tab`, which closed.
    pub(super) fn forget(&mut self, tab: u64) {
        self.parked.retain(|(id, _)| *id != tab);
        if self.owner == tab {
            self.owner = 0;
        }
    }
}

/// An open file in a window, and when it was last active.
#[derive(Debug)]
pub(super) struct Tab {
    /// The number of the tab among all tabs of the editor, which names its
    /// cursors in the document.
    pub(super) id: u64,
    pub(super) doc: Shared,
    /// The activation count when the tab was last active.
    pub(super) used: u64,
    /// The search bar above the text while it is open.
    pub(super) bar: Option<Bar>,
    /// What Find Next goes on with while the bar is closed.
    pub(super) closed_bar: Option<Bar>,
    /// The page that this tab shows in the place of a text. Its document has none
    /// then.
    pub(super) page: Option<Page>,
    /// Where the tab is to stand in its text once that is there.
    pub(super) wanted: Option<Wanted>,
    /// The preview of a text in Markdown, and whether it shows.
    pub(super) preview: Preview,
}

impl Tab {
    /// What the tab is called in `language`: its page or its text.
    pub(super) fn name(&self, language: Language) -> String {
        match &self.page {
            Some(Page::Settings(_)) => language.pick("Settings", "Einstellungen").into_owned(),
            Some(Page::Earlier(page)) => page.name(language),
            Some(Page::Request(page)) => page.name(),
            Some(Page::News(text)) => text.borrow().name(language),
            None => self.doc().name(language),
        }
    }

    /// The icon beside `name`, which it is called.
    pub(super) fn icon(&self, name: &str) -> Icon {
        match &self.page {
            Some(Page::Settings(_)) => Icon::Settings,
            Some(Page::Earlier(page)) if page.kind() != earlier::Kind::Local => Icon::Branch,
            Some(Page::Earlier(_)) => Icon::History,
            Some(Page::Request(_)) => Icon::Request,
            Some(Page::News(_)) => Icon::About,
            None => Icon::of_file(name),
        }
    }

    /// The page with the earlier states of a file, when it shows one.
    pub(super) fn earlier(&self) -> Option<&earlier::Page> {
        match &self.page {
            Some(Page::Earlier(page)) => Some(page),
            _ => None,
        }
    }

    pub(super) fn earlier_mut(&mut self) -> Option<&mut earlier::Page> {
        match &mut self.page {
            Some(Page::Earlier(page)) => Some(page),
            _ => None,
        }
    }

    /// What the session keeps of the tab, when its text has a file; its side
    /// only the window knows.
    pub(super) fn record(&self) -> Option<TabRecord> {
        let place = self.place();
        (!place.path.as_os_str().is_empty()).then_some(place)
    }

    /// The same of any tab, with an empty path for a text without a file.
    pub(super) fn place(&self) -> TabRecord {
        let doc = self.doc();
        let view = &doc.view;
        let (path, choices) = (view.path.clone().unwrap_or_default(), view.choices());
        // The place that it had before is still to come.
        if let Some(Wanted::Tab(record)) = &self.wanted {
            return TabRecord {
                path,
                choices,
                preview: self.preview.mode,
                ..record.clone()
            };
        }
        let (cursor, anchor, scroll) = doc.place_of(self.id);
        let first_row = if view.wraps() { scroll.first_row() } else { 0 };
        // While the preview shows alone, only that one is scrolled.
        let (first_line, first_row) = match self.preview.first_line() {
            Some(line) => (line, 0),
            None => (scroll.first_line(), first_row),
        };
        TabRecord {
            path,
            cursor,
            anchor,
            first_line,
            first_row,
            choices,
            side: Side::Left,
            preview: self.preview.mode,
        }
    }

    /// The document, for reading.
    pub(super) fn doc(&self) -> Ref<'_, Document> {
        self.doc.borrow()
    }

    /// The document, for changing.
    pub(super) fn doc_mut(&self) -> RefMut<'_, Document> {
        self.doc.borrow_mut()
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        if let Ok(mut doc) = self.doc.try_borrow_mut() {
            doc.forget(self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Document, Rope};
    use crate::view::{Scroll, TextView, ViewState};

    #[test]
    fn each_tab_keeps_its_own_cursors_in_one_text() {
        let mut doc = Document::new(TextView::new(Rope::from("alpha\nbeta\n")), None);
        doc.view_of(1).cursor = 2;
        doc.place(2, ViewState::at(8, Some(6), Scroll::at(1, 0)));
        assert_eq!(doc.place_of(1), (2, None, Scroll::at(0, 0)));
        assert_eq!(doc.place_of(2), (8, Some(6), Scroll::at(1, 0)));
        assert_eq!(doc.view_of(1).cursor, 2);
        assert_eq!(doc.view_of(2).cursor, 8);
        doc.forget(1);
        assert_eq!(doc.place_of(1), (0, None, Scroll::at(0, 0)));
    }
}
