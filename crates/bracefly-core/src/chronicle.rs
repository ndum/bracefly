//! The local history: what the editor saved, and what it found when another
//! program had changed an open file. Git knows what was committed and Undo what
//! was typed since the start; this is for the day on which one needs a text
//! from in between.
//!
//! Every file has a folder of its own beside the session, whose name is made of
//! its path. A state of the file is a file in there: the name says since when the
//! file had the text and whether another program wrote it, and it holds nothing
//! but the text, in UTF-8. So each of them can be read and removed without the
//! editor.
//!
//! Which states stay goes by that alone ([`staying`]): the older they are, the
//! farther they stand apart. What the editor saved and what others wrote count
//! apart, so that neither takes the place of the other: whoever finds out in the
//! evening that a program wrote over their work finds both. The age of a state
//! counts from the one that came after it. A text that a file had for years is
//! there for 30 days after the first change of it.
//!
//! Keeping runs beside the window, with the write of the file. Where something
//! goes wrong with it there is one state less, and nobody is told: a save is
//! none the worse for it.

pub(crate) mod calendar;
mod secrets;

pub(crate) use secrets::holds_secrets;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::file::{Way, WriteOut, file_key, make_temporary, replace_through_temporary};
use crate::ignore;
use crate::rope::Rope;

/// The folder of the history, beside the session file.
const FOLDER: &str = "history";
/// The file in the folder of a file that says which one it is, by its key.
const NAME: &str = "file";
/// How the file of a state is called behind its time, when another program wrote
/// it and when the editor saved it.
const ENDINGS: [&str; 2] = [".other.txt", ".txt"];
/// The largest text that is kept, in bytes.
const LARGEST: usize = 1 << 20;
/// How many bytes all states together may take on the disk.
const MOST: u64 = if cfg!(test) { 640 << 10 } else { 200 << 20 };
/// What the disk gives out at once, so that a file takes a multiple of it.
const CLUSTER: u64 = 4 << 10;

/// In thousandths of a second, as all times here.
const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Up to which age how much time a state has for itself. Of an older one nothing
/// stays.
const TIERS: [(i64, i64); 3] = [(HOUR, MINUTE), (DAY, 10 * MINUTE), (30 * DAY, HOUR)];

/// A text that a file had.
#[derive(Clone, Debug)]
pub(crate) struct Former {
    pub(crate) text: Rope,
    /// Since when.
    pub(crate) since: SystemTime,
    /// Whether the editor saved it, and not another program.
    pub(crate) is_own: bool,
}

/// Whether `text` is one of those that are kept.
pub(crate) fn has_room_for(text: &Rope) -> bool {
    !text.is_empty() && fits(text.len_bytes())
}

/// Whether a text of `length` bytes is not too long for that.
pub(crate) const fn fits(length: usize) -> bool {
    length <= LARGEST
}

/// Why no history is kept of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Files of its name hold secrets.
    Secret,
    /// Git ignores it.
    Ignored,
}

/// A state of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
    /// Since when the file had the text, in thousandths of a second since 1970.
    pub(crate) at: i64,
    /// Whether the editor saved it, and no other program.
    pub(crate) is_own: bool,
    /// The file that holds it, and how many bytes that has.
    path: PathBuf,
    length: u64,
}

impl State {
    /// The one in `folder` since `at`, with a text of `length` bytes.
    fn new(folder: &Path, at: i64, is_own: bool, length: u64) -> Self {
        Self {
            at,
            is_own,
            path: folder.join(format!("{at}{}", ENDINGS[usize::from(is_own)])),
            length,
        }
    }

    /// The one that `entry` of a folder is, if it is one.
    fn of(entry: &fs::DirEntry) -> Option<Self> {
        let name = entry.file_name();
        let at = |ending: &str| name.to_str()?.strip_suffix(ending)?.parse().ok();
        let other = at(ENDINGS[0]).map(|at| (at, false));
        let (at, is_own) = other.or_else(|| at(ENDINGS[1]).map(|at| (at, true)))?;
        Some(Self {
            at,
            is_own,
            path: entry.path(),
            length: entry.metadata().ok()?.len(),
        })
    }

    /// Its text; `None` when it is gone meanwhile.
    pub(crate) fn text(&self) -> Option<Rope> {
        let bytes = fs::read(&self.path).ok()?;
        Some(Rope::from(&*String::from_utf8_lossy(&bytes)))
    }

    /// Whether it holds `text`.
    fn holds(&self, text: &Rope) -> bool {
        self.length == text.len_bytes() as u64 && self.text().is_some_and(|own| own == *text)
    }

    /// What it takes on the disk.
    const fn size(&self) -> u64 {
        self.length.next_multiple_of(CLUSTER)
    }
}

/// `time` in thousandths of a second since 1970.
pub(crate) fn millis(time: SystemTime) -> i64 {
    let whole = |span: Duration| i64::try_from(span.as_millis()).unwrap_or(i64::MAX);
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => whole(after),
        Err(before) => -whole(before.duration()),
    }
}

/// The present time in seconds since 1970.
pub(crate) fn seconds_now() -> i64 {
    millis(SystemTime::now()).div_euclid(1000)
}

/// Which of `states`, the oldest first, stay at `now`; each is given by when it
/// began and whether the editor saved it. Of those of one age the last one of each
/// stretch of time stays that the editor saved, and the last one that others wrote.
/// So for every full minute of the last hour, every ten minutes of the last day and
/// every hour of the 30 days before, the text is there that the file had at that
/// moment.
fn staying(states: &[(i64, bool)], now: i64) -> Vec<bool> {
    let mut stays = vec![false; states.len()];
    let mut kept = [None; 2];
    for (index, (at, is_own)) in states.iter().enumerate().rev() {
        let until = states.get(index + 1).map_or(at, |(next, _)| next);
        let age = now - until;
        let tier = TIERS.iter().find(|(oldest, _)| age <= *oldest);
        let Some((_, stretch)) = tier else {
            // The ones before it are older still.
            break;
        };
        let place = Some((stretch, at.div_euclid(*stretch)));
        let last = std::mem::replace(&mut kept[usize::from(*is_own)], place);
        stays[index] = last != place;
    }
    stays
}

/// The states in `folder`, the oldest first. Their lengths stand in the folder on
/// Windows, so that no file is opened for them.
fn states_in(folder: &Path) -> Vec<State> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let states = entries.flatten().filter_map(|entry| State::of(&entry));
    let mut states: Vec<State> = states.collect();
    states.sort_unstable_by_key(|state| state.at);
    states
}

/// A text as the file of a state holds it.
struct Contents<'a>(&'a Rope);

impl WriteOut for Contents<'_> {
    fn write_out(&self, to: &mut dyn io::Write) -> io::Result<()> {
        let mut pieces = self.0.chunks(0..self.0.len_bytes());
        pieces.try_for_each(|piece| to.write_all(piece.as_bytes()))
    }
}

/// Writes a file of the history. One that is there is there whole.
fn write(path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
    let way = Way {
        make: make_temporary,
        // It is a second copy, so nobody waits for the disk.
        flush: |_: &fs::File| Ok(()),
        ready: |_: &Path| (),
        put: |temporary: &Path, path: &Path| fs::rename(temporary, path),
    };
    replace_through_temporary(path, contents, &way)
}

/// Why the file at `path` has no history; `None` when it can have one. Where a
/// link leads to it, what is said of the file behind it counts as well.
pub(crate) fn refusal(path: &Path) -> Option<Refusal> {
    let real = fs::canonicalize(path).ok();
    let mut both = std::iter::once(path).chain(real.as_deref());
    if both.clone().any(secrets::holds_secrets) {
        Some(Refusal::Secret)
    } else {
        both.any(ignore::is_ignored).then_some(Refusal::Ignored)
    }
}

/// How many files can be worked on at once.
const LANES: usize = 16;

/// Where the history lies, and what is known of it.
#[derive(Debug)]
struct Store {
    folder: PathBuf,
    /// What works on a file holds the lock that its name leads to.
    lanes: [Mutex<()>; LANES],
    /// How many bytes all states take, once [`Chronicle::tidy`] has counted
    /// them.
    size: AtomicU64,
    /// How often states came or went.
    changes: AtomicU64,
    /// Why not all of it could be deleted, until somebody tells that.
    trouble: Mutex<Option<io::Error>>,
}

/// The number that stands for `size` as long as nobody has counted.
const UNKNOWN: u64 = u64::MAX;

/// A number made of `key`, the same in every version of the editor (FNV-1a).
fn number_of(key: &str) -> u64 {
    key.bytes().fold(0xCBF2_9CE4_8422_2325, |number, byte| {
        (number ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

impl Store {
    /// The folder of the file with `key`, and the lock for it.
    fn place(&self, key: &str) -> (PathBuf, MutexGuard<'_, ()>) {
        let number = number_of(key);
        let folder = self.folder.join(format!("{number:016x}"));
        (folder, self.lane(number))
    }

    fn lane(&self, number: u64) -> MutexGuard<'_, ()> {
        let lane = usize::try_from(number % LANES as u64).unwrap_or(0);
        let lock = self.lanes[lane].lock();
        lock.unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that a state of `size` bytes came or, with `is_gone`, went.
    fn count(&self, size: u64, is_gone: bool) {
        self.changes.fetch_add(1, Ordering::Relaxed);
        let _ = self
            .size
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |all| {
                (all != UNKNOWN).then(|| {
                    if is_gone {
                        all.saturating_sub(size)
                    } else {
                        (all + size).min(UNKNOWN - 1)
                    }
                })
            });
    }

    /// Removes those of the `states` of a file that do not stay at `now`.
    fn thin(&self, states: &mut Vec<State>, now: i64) {
        let all: Vec<_> = { states.iter() }
            .map(|state| (state.at, state.is_own))
            .collect();
        let mut stays = staying(&all, now).into_iter();
        states.retain(|state| {
            let stays = stays.next().unwrap_or(true);
            if !stays {
                self.remove(state);
            }
            stays
        });
    }

    /// Where the last of the `states` in `folder` begins more than a minute after
    /// `now`, because the clock was put back since, puts those after `now` so far
    /// back that it began in the minute before. So what comes now has a minute of
    /// its own, and they keep their distances. After a smaller step of the clock what
    /// comes follows on the last state until the clock is there.
    fn set_right(&self, folder: &Path, states: &mut Vec<State>, now: i64) {
        let last = states.last().map_or(now, |last| last.at);
        if last <= now + MINUTE {
            return;
        }
        let back = last + 1 - now.div_euclid(MINUTE) * MINUTE;
        for state in states.iter().filter(|state| state.at > now) {
            let new = State::new(folder, state.at - back, state.is_own, state.length);
            // One whose place is taken waits for the next time.
            if !new.path.exists() {
                let _ = fs::rename(&state.path, &new.path);
            }
        }
        *states = states_in(folder);
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    fn remove(&self, state: &State) {
        if fs::remove_file(&state.path).is_ok() {
            self.count(state.size(), true);
        }
    }
}

/// Whether `folder` is that of the file with `key`; `None` when it is not there
/// yet. Two paths can have the same number, and then the first one keeps it.
fn is_of(folder: &Path, key: &str) -> Option<bool> {
    let known = fs::read_to_string(folder.join(NAME)).ok()?;
    Some(known == key)
}

/// Makes `folder` that of the file with `key`.
fn begin(folder: &Path, key: &str) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    write(&folder.join(NAME), &key.as_bytes())
}

/// The history of all files, as whoever writes files has it. By default it keeps
/// nothing and has nothing.
#[derive(Clone, Debug, Default)]
pub(crate) struct Chronicle {
    store: Option<Arc<Store>>,
}

impl Chronicle {
    /// The one that belongs to the session file at `session`.
    pub(crate) fn beside(session: &Path) -> Self {
        let store = Store {
            folder: session.with_file_name(FOLDER),
            lanes: Default::default(),
            size: AtomicU64::new(UNKNOWN),
            changes: AtomicU64::new(0),
            trouble: Mutex::new(None),
        };
        Self {
            store: Some(Arc::new(store)),
        }
    }

    /// Whether it keeps anything.
    pub(crate) const fn keeps(&self) -> bool {
        self.store.is_some()
    }

    /// A number that is another one after every change of the history.
    pub(crate) fn number(&self) -> u64 {
        let store = self.store.as_ref();
        store.map_or(0, |store| store.changes.load(Ordering::Relaxed))
    }

    /// Keeps `texts`, which the file at `path` had one after the other. One that
    /// is the last state already is none, and neither is an empty one.
    pub(crate) fn keep(&self, path: &Path, texts: &[Former]) {
        self.keep_at(path, texts, millis(SystemTime::now()));
    }

    /// The same at the moment `now`.
    fn keep_at(&self, path: &Path, texts: &[Former], now: i64) {
        let Some(store) = &self.store else {
            return;
        };
        let Some(key) = file_key(path).filter(|_| refusal(path).is_none()) else {
            return;
        };
        let (folder, _lock) = store.place(&key);
        let mut is_there = match is_of(&folder, &key) {
            Some(false) => return,
            known => known.is_some(),
        };
        let mut states = states_in(&folder);
        store.set_right(&folder, &mut states, now);
        for Former {
            text,
            since,
            is_own,
        } in texts
        {
            if !has_room_for(text) || states.last().is_some_and(|last| last.holds(text)) {
                continue;
            }
            // A file can come with an older time than the one before it had, as
            // out of an archive. It counts from now on.
            let after = states.last().map_or(i64::MIN, |last| last.at + 1);
            let since = Some(millis(*since)).filter(|since| (after..=now).contains(since));
            let at = since.unwrap_or(now).max(after);
            let state = State::new(&folder, at, *is_own, text.len_bytes() as u64);
            is_there = is_there || begin(&folder, &key).is_ok();
            if !is_there || write(&state.path, &Contents(text)).is_err() {
                return;
            }
            store.count(state.size(), false);
            states.push(state);
        }
        store.thin(&mut states, now);
    }

    /// The states of the file at `path`, the latest first.
    pub(crate) fn states(&self, path: &Path) -> Vec<State> {
        let place = self.store.as_ref().zip(file_key(path));
        let Some((store, key)) = place else {
            return Vec::new();
        };
        let (folder, _lock) = store.place(&key);
        let mut states = if is_of(&folder, &key) == Some(true) {
            states_in(&folder)
        } else {
            Vec::new()
        };
        states.reverse();
        states
    }

    /// The entry with the key `from`, a file or a folder, lies at `to` from now
    /// on: the history goes along. That of a file goes away when its name is one
    /// of those that hold secrets from now on.
    pub(crate) fn moved(&self, from: &str, to: &Path) {
        let is_file = to.is_file();
        let place = self.store.as_ref().zip(file_key(to));
        let Some((store, to)) = place.filter(|(_, to)| to != from) else {
            return;
        };
        if is_file {
            store.rename(from, &to);
            return;
        }
        for folder in store.folders() {
            let Ok(key) = fs::read_to_string(folder.join(NAME)) else {
                continue;
            };
            let below = key.strip_prefix(from);
            let below = below.filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
            if let Some(below) = below {
                store.rename(&key, &format!("{to}{below}"));
            }
        }
    }

    /// Whether [`Self::tidy`] has something to do: once in each run of the
    /// editor, and when there is more than there may be. Whoever is told so does
    /// it.
    pub(crate) fn wants_tidying(&self) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let (relaxed, size) = (Ordering::Relaxed, &store.size);
        // From now on others count what they do.
        size.try_update(relaxed, relaxed, |size| (size > MOST).then_some(0))
            .is_ok()
    }

    /// Removes the states of all files that are too old by now, and the oldest
    /// ones of all until the others have room. The age counts from the state that
    /// came after, here as well.
    pub(crate) fn tidy(&self) {
        let Some(store) = &self.store else {
            return;
        };
        let now = millis(SystemTime::now());
        let mut all: Vec<(i64, State)> = Vec::new();
        for folder in store.folders() {
            let _lock = store.lane(number_in(&folder));
            remove_left_over(&folder);
            let mut states = states_in(&folder);
            for state in &states {
                store.count(state.size(), false);
            }
            store.thin(&mut states, now);
            if states.is_empty() {
                forget_empty(&folder);
            }
            let mut until = None;
            for state in states.into_iter().rev() {
                all.push((until.replace(state.at).unwrap_or(state.at), state));
            }
        }
        let mut size: u64 = all.iter().map(|(_, state)| state.size()).sum();
        if size <= MOST {
            return;
        }
        all.sort_unstable_by_key(|(age, _)| *age);
        // With some room, so that this does not happen again with every save.
        for (_, state) in all {
            if size <= MOST - MOST / 10 {
                break;
            }
            size = size.saturating_sub(state.size());
            let folder = state.path.parent().unwrap_or(&state.path);
            let _lock = store.lane(number_in(folder));
            store.remove(&state);
            forget_empty(folder);
        }
    }

    /// How many bytes all of it takes, by looking at every state, which is for a
    /// thread.
    pub(crate) fn counted(&self) -> u64 {
        let folders = self.store.iter().flat_map(|store| store.folders());
        let sizes = folders.map(|folder| states_in(&folder).iter().map(State::size).sum::<u64>());
        sizes.sum()
    }

    /// The folder that it lies in.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.store.as_ref().map(|store| store.folder.as_path())
    }

    /// Removes all of it. What the system says about a file that stays is told by
    /// [`Self::take_trouble`].
    pub(crate) fn delete(&self) {
        let Some(store) = &self.store else {
            return;
        };
        let _locks: Vec<_> = (0..LANES as u64).map(|lane| store.lane(lane)).collect();
        match fs::remove_dir_all(&store.folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                let mut trouble = store.trouble.lock().unwrap_or_else(PoisonError::into_inner);
                *trouble = Some(error);
            }
            _ => store.size.store(0, Ordering::Relaxed),
        }
        store.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// Why not all of it could be deleted, once.
    pub(crate) fn take_trouble(&self) -> Option<io::Error> {
        let trouble = &self.store.as_ref()?.trouble;
        trouble
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// The number in the name of `folder`, that of a file.
fn number_in(folder: &Path) -> u64 {
    let name = folder.file_name().and_then(|name| name.to_str());
    name.and_then(|name| u64::from_str_radix(name, 16).ok())
        .unwrap_or(0)
}

/// Removes what a write that was cut off left in `folder`.
fn remove_left_over(folder: &Path) {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        if Path::new(&entry.file_name())
            .extension()
            .is_some_and(|ending| ending == "tmp")
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Removes `folder`, that of a file, when it has no state any more.
fn forget_empty(folder: &Path) {
    if states_in(folder).is_empty() {
        let _ = fs::remove_file(folder.join(NAME));
        // One with something else in it stays.
        let _ = fs::remove_dir(folder);
    }
}

impl Store {
    /// The folders of all files.
    fn folders(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        folders.map(|entry| entry.path()).collect()
    }

    /// Gives the states of the file with the key `from` to that with the key
    /// `to`. Those that a file there had before stay among them.
    fn rename(&self, from: &str, to: &str) {
        self.rename_states(from, to);
        // Whoever looks once this is another number finds them there.
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    fn rename_states(&self, from: &str, to: &str) {
        let holds_secrets = secrets::holds_secrets(Path::new(to));
        let states = {
            let (folder, _lock) = self.place(from);
            if !folder.exists() {
                return;
            }
            let new = self.folder.join(format!("{:016x}", number_of(to)));
            if !holds_secrets && !new.exists() && fs::rename(&folder, &new).is_ok() {
                let _ = write(&new.join(NAME), &to.as_bytes());
                return;
            }
            states_in(&folder)
        };
        {
            let (folder, _lock) = self.place(to);
            let is_its =
                !holds_secrets && is_of(&folder, to).unwrap_or_else(|| begin(&folder, to).is_ok());
            for state in states {
                let new = folder.join(state.path.file_name().unwrap_or_default());
                if is_its && !new.exists() {
                    let _ = fs::rename(&state.path, new);
                } else {
                    self.remove(&state);
                }
            }
        }
        let (folder, _lock) = self.place(from);
        forget_empty(&folder);
    }
}

#[cfg(test)]
mod tests;
