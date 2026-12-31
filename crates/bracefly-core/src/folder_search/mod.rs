//! The search in the files of a folder, without the panel that shows it: which
//! files are read, in which order, and how the matches come back while the
//! search still runs.
//!
//! A [`Run`] is one search. Several threads work on it through
//! [`Run::work`], and one more waits in [`Run::next`] for the matches, which
//! come in portions. The files are taken in the order of the file tree,
//! folders first, and the matches come back in that order whichever thread
//! finds its own first; so the list only grows at its end, and the search
//! that stops at 10,000 matches stops at the same ones every time.
//!
//! The walk through the folders goes on while the files are searched. It
//! reads a folder when it reaches it; the threads that find nothing to do
//! meanwhile read the folders that come next, so that a tree of many small
//! folders is read by all of them too.
//!
//! The search reads the text that an open tab holds unsaved, otherwise the file
//! on disk as the editor would open it, in any of its encodings. It leaves out
//! what every folder feature skips, symbolic links, files that are not text and
//! files above 20 MB; the last ones and those it cannot read come back by name.

pub(crate) mod job;
mod matches;
mod patterns;
pub(crate) mod replace;

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub use matches::{Line, locate};
pub use patterns::Patterns;

use crate::Rope;
use crate::editorconfig::Conventions;
use crate::encoding;
use crate::file::{START, is_online_only, name_key};
use crate::ignore::Rules;
use crate::near::Followed;
use crate::regex::{Cache, Regex};
use crate::walk::{self, Ignoring, rank};
use patterns::Scope;

/// The most matches a search lists before it stops.
pub const LIMIT: usize = 10_000;
/// The largest file that is searched, in bytes.
pub const LARGEST: u64 = 20_000_000;
/// The most threads that work on one search.
const WORKERS: usize = 12;
/// The most memory that a worker keeps from one file to the next.
const KEPT: usize = 4 * 1024 * 1024;
/// The least time between two portions, so that the window draws the new
/// matches together.
const PAUSE: Duration = Duration::from_millis(50);
/// How long the first portion waits for a match; after it the results of
/// the search before are out of date.
const FIRST: Duration = Duration::from_millis(100);

/// What to search, and where.
#[derive(Debug)]
pub struct Query {
    /// The window's folder.
    pub root: PathBuf,
    /// The links to other computers there that the user has agreed to.
    pub(crate) followed: Followed,
    /// What to find.
    pub regex: Regex,
    /// Which files to search.
    pub patterns: Patterns,
    /// Whether ignored files are searched too.
    pub include_ignored: bool,
    /// The unsaved texts of open tabs by their files' paths, relative to
    /// the folder, with `/` between the folders, as `file::name_key` spells
    /// them.
    pub unsaved: HashMap<String, Rope>,
}

impl Query {
    /// The one for `regex` in all files of the folder at `root` that are not ignored.
    #[must_use]
    pub fn new(root: PathBuf, regex: Regex) -> Self {
        Self {
            root,
            followed: Followed::default(),
            regex,
            patterns: Patterns::default(),
            include_ignored: false,
            unsaved: HashMap::new(),
        }
    }
}

/// The matches in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatches {
    /// The file's path relative to the folder, with `/` between the folders.
    pub path: String,
    /// The lines with matches.
    pub lines: Vec<Line>,
}

impl FileMatches {
    /// The number of matches.
    #[must_use]
    pub fn count(&self) -> usize {
        self.lines.iter().map(|line| line.matches.len()).sum()
    }

    /// Drops the matches after the first `most`.
    fn truncate(&mut self, most: usize) {
        let mut left = most;
        self.lines.retain_mut(|line| {
            line.matches.truncate(left);
            left -= line.matches.len();
            !line.matches.is_empty()
        });
    }
}

/// Why a file was not searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It is larger than [`LARGEST`].
    TooLarge,
    /// The system did not let it be read.
    Unreadable,
    /// It lies only on a server, and reading it would load it.
    Online,
}

/// A file that was not searched and that a note names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The file's path relative to the folder, with `/` between the folders.
    pub path: String,
    /// Why it was not searched.
    pub reason: Reason,
}

/// Results that arrived since the last portion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Portion {
    /// The files with matches, in the order of the file tree, shared so that
    /// handing them on copies no text.
    pub files: Vec<Arc<FileMatches>>,
    /// The files that were not searched, in the same order.
    pub skipped: Vec<Skipped>,
    /// Whether the search has ended; no portion comes after this one.
    pub ended: bool,
    /// Whether it ended because it reached [`LIMIT`].
    pub more: bool,
}

/// A folder on the way of the walk.
#[derive(Debug)]
struct Folder {
    path: PathBuf,
    /// Its path from the window's folder with a slash at its end; empty for
    /// that folder itself.
    relative: String,
    ignoring: Ignoring,
    scope: Scope,
    /// Whether a worker reads it or has read it.
    taken: AtomicBool,
    /// What is in it to search, once it is read.
    items: OnceLock<Vec<Item>>,
}

/// An entry of a folder.
#[derive(Debug)]
enum Item {
    Folder(Arc<Folder>),
    /// A file and its name.
    File(String),
    /// One that lies only on a server.
    Online(String),
    /// What the system did not let be read of the folder.
    Unreadable,
}

/// Work for a thread.
enum Job {
    /// Read a folder.
    Read(Arc<Folder>),
    /// Search the file `item` of a folder, the file `number` of the search,
    /// for at most `most` matches.
    Search {
        number: usize,
        folder: Arc<Folder>,
        item: usize,
        most: usize,
    },
}

/// What a worker does next.
enum Next {
    Job(Job),
    /// Wait until a folder is read.
    Wait,
    /// Nothing is left.
    End,
}

/// What came of a file.
#[derive(Debug)]
enum Outcome {
    /// No match, or no text.
    Nothing,
    Matches(FileMatches),
    Skipped(Skipped),
}

/// The state of a search that its threads share.
#[derive(Debug)]
struct State {
    /// The folders from the start down to where the walk stands, each with
    /// the number of its next entry.
    walk: Vec<(Arc<Folder>, usize)>,
    /// The folders found that nobody reads yet, the next one last.
    unread: Vec<Arc<Folder>>,
    /// The files taken whose turn has not come, the first one first; `None`
    /// while a worker searches the file.
    pending: VecDeque<Option<Outcome>>,
    /// The number of the first file of `pending`.
    passed: usize,
    /// The matches found so far, also those whose turn has not come.
    found: usize,
    /// The matches whose turn has come.
    listed: usize,
    /// What the next portion holds so far.
    ready: Portion,
    /// When the last portion went, or the search began.
    last: Instant,
    /// Whether the first portion went.
    begun: bool,
}

/// A search that runs.
#[derive(Debug)]
pub struct Run {
    query: Query,
    state: Mutex<State>,
    /// Wakes workers that wait for a folder.
    read: Condvar,
    /// Wakes the thread that waits for results.
    arrived: Condvar,
    stopped: AtomicBool,
}

/// What a worker keeps from one file to the next.
struct Worker {
    cache: Cache,
    buffer: Vec<u8>,
    /// Asked only for files that are not UTF-8.
    conventions: Conventions,
}

impl Worker {
    fn new(query: &Query) -> Self {
        Self {
            cache: query.regex.cache(),
            buffer: vec![0; START],
            conventions: Conventions::default(),
        }
    }
}

/// Stops the search when its worker panics, so that nobody waits for the
/// file that it was in.
struct Guard<'a>(&'a Run);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.stop();
        }
    }
}

/// How the files at the paths `left` and `right` from the window's folder
/// stand in the list of a search.
pub(crate) fn order(left: &str, right: &str) -> std::cmp::Ordering {
    let (mut left, mut right) = (left.split('/').peekable(), right.split('/').peekable());
    while let (Some(one), Some(other)) = (left.next(), right.next()) {
        let order = rank(left.peek().is_some(), &one.to_lowercase(), one).cmp(&rank(
            right.peek().is_some(),
            &other.to_lowercase(),
            other,
        ));
        if order.is_ne() {
            return order;
        }
    }
    std::cmp::Ordering::Equal
}

/// How many threads are to call [`Run::work`]: one less than the processor
/// runs at once, so that one is left for the window, and at most 12.
#[must_use]
pub fn workers() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |threads| threads.get().saturating_sub(1))
        .clamp(1, WORKERS)
}

impl State {
    /// The next file or folder for a worker.
    fn next(&mut self) -> Next {
        // The files are taken in order, so what is found so far lies before
        // the next one, and past the limit the rest is of no use.
        if self.ready.more || self.found > LIMIT {
            return Next::End;
        }
        while let Some((folder, next)) = self.walk.last_mut() {
            let Some(items) = folder.items.get() else {
                // The walk waits for this folder; who has nothing else to do
                // reads one that comes later.
                let folder = Arc::clone(folder);
                let unread = std::iter::once(folder)
                    .chain(std::iter::from_fn(|| self.unread.pop()))
                    .find(|folder| !folder.taken.swap(true, Ordering::Relaxed));
                return unread.map_or(Next::Wait, |folder| Next::Job(Job::Read(folder)));
            };
            let item = *next;
            *next += 1;
            match items.get(item) {
                None => {
                    self.walk.pop();
                }
                Some(Item::Folder(folder)) => {
                    let folder = Arc::clone(folder);
                    self.walk.push((folder, 0));
                }
                Some(Item::File(_)) => {
                    let folder = Arc::clone(folder);
                    return Next::Job(Job::Search {
                        number: self.take_number(),
                        folder,
                        item,
                        most: LIMIT + 1 - self.found,
                    });
                }
                Some(Item::Online(name)) => {
                    let path = format!("{}{name}", folder.relative);
                    self.skip(path, Reason::Online);
                }
                Some(Item::Unreadable) => {
                    let path = match folder.relative.as_str() {
                        "" => "./".to_owned(),
                        path => path.to_owned(),
                    };
                    self.skip(path, Reason::Unreadable);
                }
            }
        }
        Next::End
    }

    /// Notes that the next file, or folder, at `path` is not searched.
    fn skip(&mut self, path: String, reason: Reason) {
        let number = self.take_number();
        self.finish(number, Outcome::Skipped(Skipped { path, reason }));
    }

    /// The number of the next file, whose outcome is waited for from now on.
    fn take_number(&mut self) -> usize {
        self.pending.push_back(None);
        self.passed + self.pending.len() - 1
    }

    /// Notes what came of file `number`, and moves what is next in the order
    /// into the next portion.
    fn finish(&mut self, number: usize, outcome: Outcome) {
        if self.ready.more {
            // The list is complete; the files behind its end say nothing.
            return;
        }
        if let Outcome::Matches(file) = &outcome {
            self.found += file.count();
        }
        let index = number - self.passed;
        self.pending[index] = Some(outcome);
        while let Some(outcome) = self.pending.front_mut().and_then(Option::take) {
            self.pending.pop_front();
            self.passed += 1;
            match outcome {
                Outcome::Nothing => {}
                Outcome::Skipped(skipped) => self.ready.skipped.push(skipped),
                Outcome::Matches(mut file) => {
                    let count = file.count();
                    let room = LIMIT - self.listed;
                    if count > room {
                        file.truncate(room);
                        self.ready.more = true;
                    }
                    self.listed += count.min(room);
                    if !file.lines.is_empty() {
                        self.ready.files.push(Arc::new(file));
                    }
                    if self.ready.more {
                        return;
                    }
                }
            }
        }
    }

    /// Whether every result is in `ready`.
    const fn ended(&self) -> bool {
        self.ready.more || (self.walk.is_empty() && self.pending.is_empty())
    }

    /// Whether `ready` holds something to show.
    const fn arrived(&self) -> bool {
        !self.ready.files.is_empty() || !self.ready.skipped.is_empty()
    }
}

impl Run {
    /// The search for `query`, on which no thread works yet.
    #[must_use]
    pub fn new(query: Query) -> Arc<Self> {
        let mut walk: Vec<(Arc<Folder>, usize)> = start_folders(&query)
            .into_iter()
            .map(|folder| (Arc::new(folder), 0))
            .collect();
        walk.reverse();
        Arc::new(Self {
            query,
            state: Mutex::new(State {
                walk,
                unread: Vec::new(),
                pending: VecDeque::new(),
                passed: 0,
                found: 0,
                listed: 0,
                ready: Portion::default(),
                last: Instant::now(),
                begun: false,
            }),
            read: Condvar::new(),
            arrived: Condvar::new(),
            stopped: AtomicBool::new(false),
        })
    }

    /// What is searched for.
    #[must_use]
    pub const fn query(&self) -> &Query {
        &self.query
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the search: its workers return after the file they are in.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        // Whoever is about to wait holds the lock until then.
        drop(self.lock());
        self.read.notify_all();
        self.arrived.notify_all();
    }

    /// What a worker does next. A file that is skipped arrives with that and
    /// without a job, so whoever waits for results is told here as well.
    fn next_step(&self, state: &mut State) -> Next {
        let had_arrived = state.arrived();
        let next = state.next();
        if state.arrived() && !had_arrived {
            self.arrived.notify_all();
        }
        next
    }

    /// Works on the search until nothing is left or it is stopped; for each
    /// of the [`workers`] threads.
    pub fn work(&self) {
        let _guard = Guard(self);
        let mut worker = Worker::new(&self.query);
        let mut state = self.lock();
        while !self.stopped.load(Ordering::Relaxed) {
            match self.next_step(&mut state) {
                Next::Job(Job::Read(folder)) => {
                    drop(state);
                    let items = self.read_folder(&folder);
                    state = self.lock();
                    let folders = items.iter().rev().filter_map(|item| match item {
                        Item::Folder(folder) => Some(Arc::clone(folder)),
                        _ => None,
                    });
                    state.unread.extend(folders);
                    let _ = folder.items.set(items);
                    self.read.notify_all();
                }
                Next::Job(Job::Search {
                    number,
                    folder,
                    item,
                    most,
                }) => {
                    drop(state);
                    let outcome = self.search_file(&folder, item, most, &mut worker);
                    state = self.lock();
                    let before = state.arrived();
                    state.finish(number, outcome);
                    if state.ended() || (state.arrived() && !before) {
                        self.arrived.notify_all();
                    }
                }
                Next::Wait => {
                    state = self
                        .read
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Next::End => break,
            }
        }
        drop(state);
        self.read.notify_all();
        self.arrived.notify_all();
    }

    /// Waits for results and returns them, the first ones as soon as there
    /// are any. The first portion is empty when the search takes a while to
    /// find something; the last one says that the search ended.
    #[must_use]
    pub fn next(&self) -> Portion {
        let mut state = self.lock();
        while !state.ended() && !self.stopped.load(Ordering::Relaxed) {
            let after = match (state.arrived(), state.begun) {
                (true, false) => Some(Duration::ZERO),
                (true, true) => Some(PAUSE),
                (false, false) => Some(FIRST),
                (false, true) => None,
            };
            let Some(after) = after else {
                state = self
                    .arrived
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let left = after.saturating_sub(state.last.elapsed());
            if left.is_zero() {
                break;
            }
            (state, _) = self
                .arrived
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let ended = state.ended() || self.stopped.load(Ordering::Relaxed);
        state.begun = true;
        state.last = Instant::now();
        let more = state.ready.more;
        let mut portion = std::mem::take(&mut state.ready);
        // The limit stays reached for the workers.
        state.ready.more = more;
        portion.ended = ended;
        if ended {
            // The window keeps the search with its results; the folders and
            // the names in them are of no more use.
            state.walk = Vec::new();
            state.unread = Vec::new();
        }
        portion
    }

    /// The entries of `folder` to search, in the order of the file tree.
    fn read_folder(&self, folder: &Folder) -> Vec<Item> {
        let listing = walk::list(&folder.path, &folder.ignoring);
        let mut entries: Vec<(String, walk::Entry)> = listing
            .entries
            .into_iter()
            .filter(|entry| !entry.link)
            .map(|entry| (entry.name.to_lowercase(), entry))
            .collect();
        entries.sort_unstable_by(|(left_name, left), (right_name, right)| {
            rank(left.folder, left_name, &left.name).cmp(&rank(
                right.folder,
                right_name,
                &right.name,
            ))
        });
        let patterns = &self.query.patterns;
        let above = folder.relative.to_lowercase();
        entries
            .into_iter()
            .filter_map(|(lower, entry)| {
                let path = format!("{above}{lower}");
                if !entry.folder {
                    let item = if entry.online {
                        Item::Online
                    } else {
                        Item::File
                    };
                    let is_taken = patterns.takes(folder.scope, &path, &lower);
                    return is_taken.then(|| item(entry.name));
                }
                let scope = patterns.enter(folder.scope, &path, &lower)?;
                Some(Item::Folder(Arc::new(Folder {
                    path: folder.path.join(&entry.name),
                    relative: format!("{}{}/", folder.relative, entry.name),
                    ignoring: match &listing.rules {
                        Some(rules) => Ignoring::Below(Arc::clone(rules), entry.name),
                        None => Ignoring::Nothing,
                    },
                    scope,
                    taken: AtomicBool::new(false),
                    items: OnceLock::new(),
                })))
            })
            .chain((!listing.complete).then_some(Item::Unreadable))
            .collect()
    }

    /// Searches the file `item` of `folder` for at most `most` matches.
    fn search_file(
        &self,
        folder: &Folder,
        item: usize,
        most: usize,
        worker: &mut Worker,
    ) -> Outcome {
        let Some(Item::File(name)) = folder.items.get().and_then(|items| items.get(item)) else {
            return Outcome::Nothing;
        };
        let path = format!("{}{name}", folder.relative);
        let unsaved = (!self.query.unsaved.is_empty())
            .then(|| self.query.unsaved.get(&name_key(&path)))
            .flatten();
        let lines = match unsaved {
            Some(text) => self.search_text(text, most, worker, &self.stopped),
            None => self.search_disk(&folder.path.join(name), most, worker, &self.stopped),
        };
        match lines {
            Ok(lines) if lines.is_empty() => Outcome::Nothing,
            Ok(lines) => Outcome::Matches(FileMatches { path, lines }),
            Err(reason) => Outcome::Skipped(Skipped { path, reason }),
        }
    }

    /// The lines with matches, at most `most` matches, in the file at `path`
    /// below the folder as it is now, also after the search ended: in the
    /// text `open` of its tab, or else in the file on disk. There are none
    /// when it cannot be searched. The second value tells whether it has
    /// more matches.
    #[must_use]
    pub fn search_again(&self, path: &str, open: Option<&Rope>, most: usize) -> (Vec<Line>, bool) {
        let mut worker = Worker::new(&self.query);
        let stop = AtomicBool::new(false);
        let lines = match open {
            Some(text) => self.search_text(text, most + 1, &mut worker, &stop),
            None => self.search_disk(&self.query.root.join(path), most + 1, &mut worker, &stop),
        };
        let mut file = FileMatches {
            path: String::new(),
            lines: lines.unwrap_or_default(),
        };
        let more = file.count() > most;
        if more {
            file.truncate(most);
        }
        (file.lines, more)
    }

    /// The lines of `text` with matches, as many as a list holds.
    pub(crate) fn lines_of(&self, text: &str) -> Vec<Line> {
        let regex = &self.query.regex;
        let stop = AtomicBool::new(false);
        matches::lines(text, regex, &mut regex.cache(), LIMIT, &stop)
    }

    /// The lines with matches in the text of a tab, or why it is not
    /// searched.
    fn search_text(
        &self,
        text: &Rope,
        most: usize,
        worker: &mut Worker,
        stop: &AtomicBool,
    ) -> Result<Vec<Line>, Reason> {
        if text.len_bytes() as u64 > LARGEST {
            return Err(Reason::TooLarge);
        }
        let regex = &self.query.regex;
        Ok(matches::lines(
            &text.to_string(),
            regex,
            &mut worker.cache,
            most,
            stop,
        ))
    }

    /// The lines with matches in the file at `path` on disk, none for one
    /// that is not text, or why the file cannot be searched.
    fn search_disk(
        &self,
        path: &Path,
        most: usize,
        worker: &mut Worker,
        stop: &AtomicBool,
    ) -> Result<Vec<Line>, Reason> {
        // On Windows the folder has said so.
        let is_marked = || fs::symlink_metadata(path).is_ok_and(|file| is_online_only(&file));
        if cfg!(target_os = "macos") && is_marked() {
            return Err(Reason::Online);
        }
        let lines = match read_file(path, &mut worker.buffer) {
            Ok(Some(length)) if length as u64 > LARGEST => Err(Reason::TooLarge),
            Ok(Some(length)) => {
                let single_byte = || worker.conventions.of(path).single_byte();
                Ok(
                    encoding::decode(&worker.buffer[..length], single_byte).map_or_default(
                        |file| {
                            let regex = &self.query.regex;
                            matches::lines(&file.text, regex, &mut worker.cache, most, stop)
                        },
                    ),
                )
            }
            Ok(None) => Ok(Vec::new()),
            Err(error) if walk::went(&error, path) => Ok(Vec::new()),
            Err(_) => Err(Reason::Unreadable),
        };
        if worker.buffer.len() > KEPT {
            worker.buffer.truncate(START);
            worker.buffer.shrink_to_fit();
        }
        lines
    }
}

/// The folders where the walk for `query` starts: the window's folder, or
/// the folders that its patterns name, but one that lies in another only
/// when the walk through that one skips it.
fn start_folders(query: &Query) -> Vec<Folder> {
    let patterns = &query.patterns;
    let own = (!query.include_ignored).then(|| Rules::for_folder(&query.root));
    let folder = |path: PathBuf, relative: String, scope: Scope, rules: Option<Rules>| Folder {
        ignoring: rules.map_or(Ignoring::Nothing, Ignoring::Own),
        path,
        relative,
        scope,
        taken: AtomicBool::new(false),
        items: OnceLock::new(),
    };
    let Some(starts) = patterns.starts() else {
        let root = query.root.clone();
        return vec![folder(root, String::new(), patterns.whole(), own)];
    };
    starts
        .iter()
        .filter_map(|start| {
            // What the patterns and the ignore rules say of the folders on
            // the way, and whether the walk from another start comes along.
            let mut scope = patterns.whole();
            let mut rules = own.clone();
            let mut covered = false;
            let mut path = query.root.clone();
            let mut relative = String::new();
            for name in start.split('/') {
                // Neither `..` nor a drive leads out of the window's folder.
                let mut parts = Path::new(name).components();
                let (Some(Component::Normal(_)), None) = (parts.next(), parts.next()) else {
                    return None;
                };
                let above = relative.trim_end_matches('/').to_lowercase();
                covered |= starts.iter().any(|other| other.to_lowercase() == above);
                path.push(name);
                // A folder can be a link that somebody else made, whoever names it here.
                if !query.followed.reaches(&path) {
                    return None;
                }
                covered &= !walk::skips(rules.as_ref(), name, true) && !path.is_symlink();
                relative.push_str(name);
                scope = patterns.enter(scope, &relative.to_lowercase(), &name.to_lowercase())?;
                relative.push('/');
                // An ignored folder that is named starts rules of its own.
                rules = rules.map(|rules| {
                    if rules.ignored(name, true) {
                        Rules::for_folder(&path)
                    } else {
                        rules.enter(name, &path)
                    }
                });
            }
            (!covered && path.is_dir()).then(|| folder(path, relative, scope, rules))
        })
        .collect()
}

/// Reads the file at `path` into the start of `buffer`, which grows as
/// needed, and returns its length: `None` when its start shows that it is
/// not text, and one byte more than [`LARGEST`] for a larger one, which is
/// not read to its end.
fn read_file(path: &Path, buffer: &mut Vec<u8>) -> io::Result<Option<usize>> {
    let mut file = File::open(path)?;
    let most = usize::try_from(LARGEST).unwrap_or(usize::MAX - 1) + 1;
    let mut length = 0;
    let mut end = START.min(buffer.len());
    loop {
        if length == end {
            if end == START {
                if encoding::is_not_text(&buffer[..START]) {
                    return Ok(None);
                }
                // Most files end before this and are not asked for their
                // size.
                if file.metadata()?.len() > LARGEST {
                    return Ok(Some(most));
                }
            }
            if length >= most {
                return Ok(Some(length));
            }
            if buffer.len() == length {
                buffer.resize((4 * length).clamp(START, most), 0);
            }
            end = buffer.len().min(most);
        }
        match file.read(&mut buffer[length..end]) {
            Ok(0) => return Ok(Some(length)),
            Ok(read) => length += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
