//! What a page shows of the repository: the commits that changed a file, all files that
//! differ from the last commit, or those of one commit. The texts are read on a thread,
//! one pair at a time; what was there before shows until the new pair is.
//!
//! On the page of one file the first row is the commit that is checked out. Its text is
//! there at once, while the commits of a file are looked for in all of the history,
//! which can take seconds in a large repository.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::{Entry, Kind, LONGEST, Obstacle, Page, Version, What, lines_of};
use crate::chronicle::{self, calendar::Moment};
use crate::editorconfig::Properties;
use crate::encoding::Encoding;
use crate::file::{Lock, TextFile};
use crate::frame::Viewport;
use crate::git::fetched::Fetched;
use crate::git::log::{self, Changed, Commit, OfFile};
use crate::git::look::{self, Held, Known, Origin};
use crate::git::status;
use crate::git::{Failure, Task};
use crate::near::{self, Content, Followed};
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::ui::{Event, Language, Platform};
use crate::view::TextView;
use crate::workspace::document::{Document, Shared};
use crate::workspace::sides::Side;
use crate::workspace::slot::Slot;
use crate::workspace::{Keys, Workspace, page, repository};

/// The most commits that are listed.
const MOST: usize = 500;

/// What a commit or the disk has of a file, or why it has nothing to show.
type Read = Result<Rope, Obstacle>;

/// Both texts of a file: the one before, and the present one where no tab has it.
#[derive(Clone, Debug)]
struct Both {
    old: Read,
    new: Option<Read>,
}

/// The commits of a file while a thread looks for them, which ends with this.
#[derive(Debug)]
struct Listing {
    found: Slot<Result<Vec<OfFile>, Failure>>,
    task: Arc<Task>,
}

impl Drop for Listing {
    fn drop(&mut self) {
        self.task.stop();
    }
}

/// What the page knows of the repository.
#[derive(Debug, Default)]
pub(super) struct Commits {
    /// Where the last commit has the file; nothing for a new file.
    origin: Option<Origin>,
    /// Whether it was asked.
    is_known: bool,
    /// The commit that the page is about, or the last one of a request behind the one where
    /// that began, and what the two sides are called then.
    pub(super) about: Option<Commit>,
    pub(super) names: Option<[String; 2]>,
    /// Why nothing is known of the repository, and why the list could not be read.
    unknown: Option<Failure>,
    failure: Option<Failure>,
    listing: Option<Listing>,
    /// The files of the commit that it is about.
    files: Option<Slot<Result<Vec<Changed>, Failure>>>,
    reading: Option<(Version, Slot<Both>)>,
    /// The text that was read last.
    read: Option<(Version, Read)>,
    /// The one that is asked for next.
    wanted: Option<Version>,
}

impl Commits {
    /// The text of `version` when it is there. Otherwise it is read next.
    pub(super) fn text(&mut self, version: &Version) -> Option<Read> {
        let read = self.read.as_ref().filter(|(own, _)| own == version);
        if let Some((_, read)) = read {
            return Some(read.clone());
        }
        self.wanted = Some(version.clone());
        None
    }
}

/// The text of `bytes`.
fn text_of(bytes: &[u8], single_byte: Encoding) -> Read {
    if bytes.len() > LONGEST {
        return Err(Obstacle::TooLongBefore);
    }
    let file = TextFile::decode_as(bytes, single_byte);
    file.map(|file| file.text).map_err(|_| Obstacle::NoOldText)
}

/// What the commit of `origin` has of its file; nothing where it has none.
fn read(known: &Known, origin: &Origin, single_byte: Encoding) -> Read {
    match look::held_at(known, origin) {
        Ok(Held::Bytes(bytes)) => text_of(&bytes, single_byte),
        Ok(Held::Nothing) => Ok(Rope::new()),
        Ok(Held::Pointer) => Err(Obstacle::Elsewhere),
        Err(_) => Err(Obstacle::Unreadable),
    }
}

impl Page {
    /// Holds the commits of a request against where it began. The branches are called
    /// `names`. What shows stays until the files are known.
    pub(in crate::workspace) fn compare_commits(&mut self, fetched: &Fetched, names: [String; 2]) {
        let about = Commit {
            id: fetched.head.clone(),
            parents: vec![fetched.base.clone()],
            author: String::new(),
            mail: String::new(),
            at: 0,
            names: Vec::new(),
            subject: String::new(),
            body: String::new(),
        };
        self.commits = Some(Box::new(Commits {
            about: Some(about),
            names: Some(names),
            ..Commits::default()
        }));
        self.is_new = true;
    }

    /// Which text the entry at `index` stands for now.
    pub(super) fn version_of(&self, index: usize) -> Version {
        let version = self.entries[index].version();
        let Version::File(path, ..) = version else {
            return version;
        };
        let commits = self.commits.as_ref();
        let commit = match commits.and_then(|own| own.about.as_ref()) {
            Some(about) => return Version::File(path, about.id.clone(), None),
            None => commits.and_then(|own| own.origin.as_ref()),
        };
        let commit = commit.map_or_default(|own| own.commit.clone());
        let stamp = self.stamps.iter().find(|(own, _)| *own == path);
        Version::File(path, commit, stamp.and_then(|(_, stamp)| *stamp))
    }

    /// Puts the commits `found` behind the one that is checked out. The chosen one stays
    /// chosen.
    fn list(&mut self, found: Vec<OfFile>, moment_of: impl Fn(i64) -> Moment, listed: usize) {
        let before = self
            .chosen_entry()
            .map(|index| self.entries[index].version());
        let origin = self.commits.as_ref().and_then(|own| own.origin.as_ref());
        let head = Entry {
            what: What::Head(origin.map_or_default(|own| own.commit.clone())),
            moment: moment_of(found.first().map_or(0, |own| own.commit.at)),
            sizes: None,
        };
        let commits = found.into_iter().map(|own| Entry {
            moment: moment_of(own.commit.at),
            what: What::Commit(Box::new(own)),
            sizes: None,
        });
        self.entries = std::iter::once(head).chain(commits).collect();
        self.lines = lines_of(&self.entries);
        let mut entries = self.entries.iter();
        let index = entries.position(|entry| Some(entry.version()) == before);
        self.choose(index.unwrap_or(0), listed);
    }

    /// Lists `files`. The chosen one stays chosen.
    fn list_files(&mut self, files: Vec<Changed>, now: Moment, listed: usize) {
        let path_of = |entry: &Entry| match &entry.what {
            What::File(file) => Some(file.path.clone()),
            _ => None,
        };
        let before = self
            .chosen_entry()
            .and_then(|index| path_of(&self.entries[index]));
        let before = self.chooses.take().or(before);
        let entry = |file: Changed| Entry {
            what: What::File(Box::new(file)),
            moment: now,
            sizes: None,
        };
        let had = self.chosen_entry().unwrap_or(0);
        self.entries = files.into_iter().map(entry).collect();
        self.lines = lines_of(&self.entries);
        let mut entries = self.entries.iter();
        let index = entries.position(|entry| before.is_some() && path_of(entry) == before);
        let last = self.entries.len().saturating_sub(1);
        self.choose(index.unwrap_or(had.min(last)), listed);
        if self.entries.is_empty() {
            self.chosen = None;
        }
    }

    /// Takes both texts that a thread read; returns whether there were any.
    fn take_read(&mut self) -> bool {
        let Some(commits) = &mut self.commits else {
            return false;
        };
        let Some((version, slot)) = commits.reading.take() else {
            return false;
        };
        let Some(Both { old, new }) = slot.take() else {
            commits.reading = Some((version, slot));
            return false;
        };
        // Both texts change at once, so that none is held against the other one's rows.
        self.chosen = None;
        let mut old = old;
        match (new, self.present.take()) {
            (Some(Ok(text)), _) => {
                let path = match &version {
                    Version::File(path, ..) => path.clone(),
                    _ => String::new(),
                };
                let document = of_text(text, &path);
                self.file = Rc::downgrade(&document);
                self.own = Some(document);
            }
            (Some(Err(obstacle)), _) => old = Err(obstacle),
            (None, Some(document)) => {
                self.file = document;
                self.own = None;
            }
            (None, None) => {}
        }
        commits.read = Some((version, old));
        true
    }
}

/// A document with `text`, which nobody can change and no tab shows; `path` says its
/// language.
fn of_text(text: Rope, path: &str) -> Shared {
    let file = TextFile {
        text,
        ..TextFile::default()
    };
    let view = TextView::of_text(file, Some(path.into()), Properties::default());
    let mut document = Document::new(view, None);
    document.lock = Some(Lock::Own);
    Rc::new(RefCell::new(document))
}

impl Workspace {
    /// Whether Compare with Last Commit has something to compare: the chosen file of the
    /// tree or of the changes, while these have the keys, or that of the active tab,
    /// lies in the repository.
    pub(in crate::workspace) fn can_compare_with_commit(&self) -> bool {
        if self.chosen_change().is_some() {
            return true;
        }
        let file = if self.keys == Keys::Tree {
            self.chosen_file()
        } else {
            let file = self.file_with_history();
            file.and_then(|file| file.borrow().view.path.clone())
        };
        let file = file.zip(self.versions.look());
        file.is_some_and(|(file, look)| look.known.repository.inside(&file).is_some())
    }

    /// Compare with Last Commit; returns whether the window changed.
    pub(in crate::workspace) fn compare_with_commit(
        &mut self,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.chosen_change().is_some() {
            return self.open_chosen_change(platform);
        }
        self.can_compare_with_commit() && self.show_history(Kind::Commits, platform)
    }

    /// Has the active page with the commits begin at place `place` once it has its texts.
    pub(in crate::workspace) fn go_to_place_of_commit(&mut self, place: usize) {
        let page = self.earlier_mut_on(self.tabs.side());
        if let Some(page) = page.filter(|page| page.kind() == Kind::Commits) {
            page.choose(0, 1);
            page.chosen = None;
            page.begins_at = Some(place);
        }
    }

    /// Goes to the page of `kind`, about several files, or opens it. It is one for all
    /// commits, so that whoever looks through them has not a tab for each.
    fn show_files(&mut self, kind: Kind, about: Option<Commit>, chooses: Option<String>) -> bool {
        let is_it = |tab: &crate::workspace::document::Tab| {
            tab.earlier().is_some_and(|page| page.kind() == kind)
        };
        let index = self.tab_where(is_it);
        if let Some(index) = index {
            self.choose_tab(index);
        } else {
            self.add(Rc::new(RefCell::new(Document::of_page())));
        }
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        let known = tab
            .earlier()
            .and_then(|page| page.commits.as_ref()?.about.clone());
        if index.is_none() || known.map(|own| own.id) != about.as_ref().map(|own| own.id.clone()) {
            let mut own = Page::new(&Rc::new(RefCell::new(Document::of_page())), kind);
            own.commits = Some(Box::new(Commits {
                about,
                ..Commits::default()
            }));
            tab.page = Some(page::Page::Earlier(Box::new(own)));
        }
        if let Some(page) = tab.earlier_mut() {
            page.chooses = chooses;
            page.is_new = true;
        }
        self.keys = Keys::Text;
        true
    }

    /// Shows the change at `index`: beside the last commit, or a new file by itself.
    /// Returns whether the window changed.
    pub(in crate::workspace) fn open_change(
        &mut self,
        index: usize,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some((path, change)) = self.file_of_change(index) else {
            return false;
        };
        if change.is_module {
            return false;
        }
        if change.kind == status::Kind::New {
            return self.open_path(&path, platform);
        }
        self.show_files(Kind::Changes, None, Some(change.path))
    }

    /// Shows the commit at `index` of the list with its files.
    pub(in crate::workspace) fn open_commit(&mut self, commit: Commit) -> bool {
        self.show_files(Kind::Commit, Some(commit), None)
    }

    /// The file that the active page shows, which no tab has, opens as one, so that it
    /// can get something back. The page stays the active tab.
    pub(super) fn open_file_of_page(&mut self, platform: &mut dyn Platform) {
        let Some(page) = self.earlier_on(self.tabs.side()) else {
            return;
        };
        if page.kind() != Kind::Changes || page.own.is_none() {
            return;
        }
        let index = page.chosen_entry();
        let version = index.map(|index| page.version_of(index));
        let shown = page
            .chosen
            .as_ref()
            .map(|chosen| chosen.version_before.clone());
        let Some(Version::File(path, commit, _)) =
            version.filter(|own| shown.as_ref() == Some(own))
        else {
            return;
        };
        let Some(known) = self.known_repository() else {
            return;
        };
        let file = known.repository.file(&path);
        // One that is gone has nothing to open.
        let Some(id) = self
            .tabs
            .active()
            .map(|tab| tab.id)
            .filter(|_| Content::is_at(&file))
        else {
            return;
        };
        if !self.open_path(&file, platform) {
            return;
        }
        let document = self.tabs.active().map(|tab| Rc::clone(&tab.doc));
        if let Some(index) = self.place_of_tab(id) {
            self.choose_tab(index);
        }
        let page = self.earlier_mut_on(self.tabs.side());
        if let Some((page, document)) = page.zip(document) {
            page.file = Rc::downgrade(&document);
            page.own = None;
            page.stamps.retain(|(own, _)| *own != path);
            let version = Version::File(path, commit, None);
            if let Some(chosen) = &mut page.chosen {
                chosen.version_before = version.clone();
            }
            if let Some((own, _)) = page.commits.as_mut().and_then(|own| own.read.as_mut()) {
                *own = version;
            }
            // It is the same text, whose places are those of before.
            page.compare();
        }
    }

    /// After an event: brings the page with the commits on `side`, which lies in
    /// `view`, up to what the repository and the text are now. Returns whether anything
    /// changed.
    pub(super) fn follow_commits(
        &mut self,
        side: Side,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let (language, followed) = (self.language, self.followed.clone());
        let known = self.known_repository();
        let Some(file) = self.earlier_on(side).and_then(Page::file) else {
            return false;
        };
        let (origin, single_byte) = {
            let document = file.borrow();
            if document.is_being_read() {
                return false;
            }
            let single_byte = document.view.properties().single_byte();
            (self.origin_of(&document), single_byte)
        };
        let failure = self.versions.failure().cloned();
        let now = now(platform);
        let Some(page) = self.earlier_mut_on(side) else {
            return false;
        };
        let mut changed = page.begins(now, failure);
        let listed = page.layout(view, language).listed();
        let Some(commits) = &mut page.commits else {
            return false;
        };
        let mut found = None;
        if let Ok(origin) = origin
            && let Some(known) = &known
            && (!commits.is_known || commits.origin != origin)
        {
            // Another commit is checked out, or the page is new.
            commits.is_known = true;
            commits.read = None;
            commits.reading = None;
            commits.origin.clone_from(&origin);
            found = Some(Vec::new());
            commits.listing = origin.map(|origin| {
                let (known, task) = (known.clone(), Arc::new(Task::default()));
                let own = Arc::clone(&task);
                let found = Slot::of(Event::Repository, platform, move || {
                    let place = (&*origin.commit, &*origin.path);
                    log::of_file(&known.git, &known.repository, place, MOST, &own)
                });
                Listing { found, task }
            });
        }
        let listing = commits.listing.as_ref();
        if let Some(listing) = listing.and_then(|listing| listing.found.take()) {
            commits.listing = None;
            match listing {
                Ok(listing) => found = Some(listing),
                Err(failure) => commits.failure = Some(failure),
            }
            changed = true;
        }
        let has_file = commits.origin.is_some();
        changed |= page.take_read();
        if let Some(found) = found {
            if has_file {
                let moment_of = |at: i64| Moment::of(at, platform.ahead_of_greenwich(at));
                page.list(found, moment_of, listed);
            } else {
                page.entries.clear();
                page.lines.clear();
            }
            page.chosen = page.chosen.take().filter(|_| has_file);
            changed = true;
        }
        changed |= page.refresh(view, language);
        page.read_wanted(known.as_ref(), &followed, single_byte, None, platform);
        changed
    }

    /// The same for a page about several files.
    pub(super) fn follow_files(
        &mut self,
        side: Side,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let (language, followed) = (self.language, self.followed.clone());
        let look = self.versions.look().cloned();
        let failure = self.versions.failure().cloned();
        let now = now(platform);
        let single_byte = self.conventions().without_file().single_byte();
        let is_open = self.changes.is_open;
        let Some(page) = self.earlier_mut_on(side) else {
            return false;
        };
        let mut changed = page.begins(now, failure);
        // The view of the changes has the same list right beside it.
        let is_listed = page.kind == Kind::Request || (is_open && page.kind == Kind::Changes);
        changed |= std::mem::replace(&mut page.is_listed, is_listed) != is_listed;
        let listed = page.layout(view, language).listed();
        let is_new = std::mem::take(&mut page.is_new);
        let kind = page.kind;
        let Some(commits) = &mut page.commits else {
            return false;
        };
        let at = commits.about.as_ref().map(|about| about.at);
        page.about_at = at.map(|at| Moment::of(at, platform.ahead_of_greenwich(at)));
        let known = look.as_ref().map(|look| look.known.clone());
        let mut found = None;
        if kind == Kind::Changes {
            let origin = look.as_ref().map(|look| Origin {
                root: look.known.repository.root.clone(),
                commit: look.status.commit.clone().unwrap_or_default(),
                path: String::new(),
            });
            commits.is_known = look.is_some();
            let files = look.as_ref().map(|look| files_of(&look.status));
            let files = files.unwrap_or_default();
            let is_other = commits.origin != origin || page.entries_differ(&files);
            if let Some(commits) = &mut page.commits
                && (is_new || is_other)
            {
                commits.origin = origin;
                found = Some(files);
            }
        } else if let Some((known, about)) = known.as_ref().zip(commits.about.clone())
            && !commits.is_known
        {
            commits.is_known = true;
            let known = known.clone();
            commits.files = Some(Slot::of(Event::Repository, platform, move || {
                log::changed(&known.git, &known.repository, &about)
            }));
        }
        if let Some(commits) = &mut page.commits
            && let Some(files) = commits.files.as_ref().and_then(Slot::take)
        {
            commits.files = None;
            match files {
                Ok(files) => found = Some(files),
                Err(failure) => commits.failure = Some(failure),
            }
            changed = true;
        }
        changed |= page.take_read();
        if let Some(found) = found {
            page.list_files(found, now, listed);
            changed = true;
        }
        // Where the chosen file is open in a tab, that has its present text.
        let path = page
            .chosen_entry()
            .and_then(|index| match &page.entries[index].what {
                What::File(file) => Some(file.path.clone()),
                _ => None,
            });
        let file = path.as_ref().zip(known.as_ref());
        let file = file.map(|(path, known)| known.repository.file(path));
        let is_of_disk = kind == Kind::Changes;
        let open = file.as_ref().filter(|_| is_of_disk).and_then(|file| {
            let mut tabs = self.tabs.iter().filter(|tab| tab.page.is_none());
            let tab = tabs.find(|tab| tab.doc().view.path.as_ref() == Some(file))?;
            (!tab.doc().is_being_read()).then(|| Rc::clone(&tab.doc))
        });
        let stamp = file.as_ref().filter(|_| is_of_disk && open.is_none());
        let stamp = stamp.filter(|file| !self.leads_away(file));
        let stamp = stamp.and_then(|file| FileStamp::of(file).ok());
        let Some(page) = self.earlier_mut_on(side) else {
            return changed;
        };
        if let Some(path) = path.filter(|_| is_of_disk) {
            page.stamps = vec![(path, stamp)];
        }
        changed |= page.refresh(view, language);
        let open = open.as_ref();
        page.read_wanted(known.as_ref(), &followed, single_byte, open, platform);
        changed
    }

    /// The file that the page with the changes shows, where that shows.
    pub(in crate::workspace) fn change_on_page(&self) -> Option<String> {
        let sides = self.tabs.sides().iter();
        let mut pages = sides.filter_map(|side| self.earlier_on(*side));
        let page = pages.find(|page| page.kind == Kind::Changes)?;
        match page.version_of(page.chosen_entry()?) {
            Version::File(path, ..) => Some(path),
            _ => None,
        }
    }

    /// Has the page with the changes, where that shows, show the file `path`.
    pub(in crate::workspace) fn choose_on_page(&mut self, path: &str) {
        for side in self.tabs.sides() {
            let page = self.earlier_mut_on(*side);
            let Some(page) = page.filter(|page| page.kind == Kind::Changes) else {
                continue;
            };
            let is_it = |entry: &Entry| matches!(&entry.what, What::File(own) if own.path == path);
            if let Some(index) = page.entries.iter().position(is_it) {
                page.choose(index, usize::MAX);
            }
        }
    }
}

/// The files of `status` as a page lists them.
fn files_of(status: &status::Status) -> Vec<Changed> {
    let changes = status.changes.iter().filter(|change| !change.is_module);
    let files = changes.map(|change| Changed {
        path: change.path.clone(),
        from: change.from.clone(),
        kind: change.kind,
    });
    files.collect()
}

fn now(platform: &dyn Platform) -> Moment {
    let now = chronicle::seconds_now();
    Moment::of(now, platform.ahead_of_greenwich(now))
}

impl Page {
    /// Notes the day and why there is nothing to know, before anything else follows;
    /// returns whether one of them changed.
    fn begins(&mut self, now: Moment, failure: Option<Failure>) -> bool {
        // The days count from today.
        let is_another_day = self.now.is_some_and(|(before, _)| before.days != now.days);
        self.now = Some((now, 0));
        let Some(commits) = &mut self.commits else {
            return is_another_day;
        };
        let has_changed = commits.unknown != failure;
        commits.unknown = failure;
        is_another_day || has_changed
    }

    /// Whether `files` are others than those that it lists.
    fn entries_differ(&self, files: &[Changed]) -> bool {
        let own = self.entries.iter().map(|entry| match &entry.what {
            What::File(file) => Some(&**file),
            _ => None,
        });
        !own.eq(files.iter().map(Some))
    }

    /// Has a thread read the texts that are asked for, one pair at a time. `open` is the
    /// document of the tab that has the present one.
    fn read_wanted(
        &mut self,
        known: Option<&Known>,
        followed: &Followed,
        single_byte: Encoding,
        open: Option<&Shared>,
        platform: &mut dyn Platform,
    ) {
        let kind = self.kind;
        let Some(commits) = &mut self.commits else {
            return;
        };
        if commits.reading.is_some() {
            return;
        }
        let Some((version, known)) = commits.wanted.take().zip(known) else {
            return;
        };
        let mut entries = self.entries.iter();
        let mut origin = commits.origin.clone().unwrap_or_else(|| Origin {
            root: known.repository.root.clone(),
            commit: String::new(),
            path: String::new(),
        });
        // Where the present text comes from, unless it stays or a tab has it.
        let mut new = None;
        match &version {
            Version::Commit(id) => {
                let own = entries.find_map(|entry| match &entry.what {
                    What::Commit(own) if own.commit.id == *id => Some(own),
                    _ => None,
                });
                let Some(own) = own else {
                    return;
                };
                origin.commit.clone_from(&own.commit.id);
                origin.path.clone_from(&own.path);
            }
            Version::File(path, ..) => {
                let own = entries.find_map(|entry| match &entry.what {
                    What::File(own) if own.path == *path => Some(own),
                    _ => None,
                });
                let Some(own) = own else {
                    return;
                };
                if let Some(about) = &commits.about {
                    new = Some((about.id.clone(), path.clone()));
                    origin.commit = about.parents.first().cloned().unwrap_or_default();
                }
                origin.path = own.from.clone().unwrap_or_else(|| path.clone());
                if own.kind == status::Kind::New {
                    // Nothing was there before.
                    origin.commit.clear();
                }
            }
            _ => {}
        }
        let file = match (&version, open) {
            (Version::File(path, ..), None) if kind == Kind::Changes => {
                Some(known.repository.file(path))
            }
            _ => None,
        };
        self.present = open.map(Rc::downgrade);
        let (known, followed) = (known.clone(), followed.clone());
        let slot = Slot::of(Event::Repository, platform, move || {
            let old = if origin.commit.is_empty() {
                Ok(Rope::new())
            } else {
                read(&known, &origin, single_byte)
            };
            let new = new.map(|(commit, path)| {
                let origin = Origin {
                    commit,
                    path,
                    ..origin
                };
                read(&known, &origin, single_byte)
            });
            // A file that is gone has no text now.
            let of_disk = file.map(|file| {
                // What lies behind a link to another computer counts as gone.
                if { file.parent() }.is_some_and(|folder| !followed.reaches(folder)) {
                    return Ok(Rope::new());
                }
                match Content::up_to(&file, LONGEST as u64) {
                    Content::Bytes(bytes) => text_of(&bytes, single_byte),
                    Content::Nothing => Ok(Rope::new()),
                    Content::Unread if near::leads_far(&file) => Err(Obstacle::NoText),
                    Content::Unread => Err(Obstacle::TooLong),
                }
            });
            Both {
                old,
                new: new.or(of_disk),
            }
        });
        commits.reading = Some((version, slot));
    }

    /// Why the page has nothing to show.
    pub(super) fn nothing_from_git(&self, language: Language) -> Option<String> {
        let commits = self.commits.as_ref()?;
        if let Some(failure) = commits.unknown.as_ref().or(commits.failure.as_ref()) {
            return Some(repository::told(failure, language));
        }
        let is_reading = commits.listing.is_some() || commits.files.is_some();
        if !commits.is_known || is_reading {
            return Some(String::new());
        }
        let (english, german) = match self.kind {
            Kind::Changes => (
                "No changes since the last commit.",
                "Keine Änderungen seit dem letzten Commit.",
            ),
            Kind::Request => (
                "This request contains no changed files.",
                "Dieser Request enthält keine geänderten Dateien.",
            ),
            Kind::Commit => (
                "This commit contains no changed files.",
                "Dieser Commit enthält keine geänderten Dateien.",
            ),
            _ => (
                "This file has not been committed yet.",
                "Diese Datei ist noch in keinem Commit enthalten.",
            ),
        };
        Some(language.pick(english, german).into_owned())
    }
}
