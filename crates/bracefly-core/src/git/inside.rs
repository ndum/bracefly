//! What lies in the folders of a repository: files that `git` does not know yet, and what
//! leads it somewhere else, besides what the settings say.
//!
//! `git` could tell the new files itself. For that it looks into every folder, whether
//! something called `.git` lies there, and where that leads, and reads files that anybody can
//! have put there. A file `.git` can name any place, and so can the one in it that names a
//! common folder; any of the others can be a link. Windows signs in at every computer that it
//! is asked for a file. So the editor looks into the folders on its own, and `git` is only
//! asked about the files that its index lists. These are paths in a file of somebody else as
//! well, and what they lead to is looked at first.
//!
//! What changes a repository looks for others inside of it all the same. So none of all this
//! is followed to another computer before the user agrees.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, FileType};
use std::hash::{BuildHasher as _, RandomState};
use std::io::{BufRead, BufReader, Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::Repository;
use super::config::Own;
use super::reach::Reach;
use crate::ignore::Rules;
use crate::{near, panics};

/// The most folders that are looked into. Beyond that nobody can say what is there.
const FOLDERS: usize = if cfg!(test) { 2_000 } else { 200_000 };
/// How long somebody waits for the ignored folders, which can be very many, before files of
/// another commit come. Most drives need a second for 70,000 of them, and some a minute.
const LONG: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 3 });
/// How many of them wait before threads share the work, and how many threads. Most of the time
/// goes by with waiting for the disk and for whoever looks at each file.
const PARTS: usize = 64;
const THREADS: usize = 4;
/// The most new files that are listed.
const MOST: usize = 20_000;
/// The most bytes that a path in the index has, that all have that are kept of it, and that
/// are gone through while it is read.
const LONGEST: usize = 64 << 10;
const KEPT: usize = if cfg!(test) { 1 << 20 } else { 16 << 20 };
const READ: usize = if cfg!(test) { 16 << 20 } else { 512 << 20 };
/// The most parts that an index has behind its files. `git` knows eight kinds.
const BEHIND: usize = 100;
/// How the files are called that `git`, and Git LFS, read in the folders of the files: they
/// begin so, or have one of these names. Some versions follow one that is a link.
const OF_GIT: &str = ".git";
const OTHERS: [&str; 2] = [".mailmap", OF_LFS];
const OF_LFS: &str = ".lfsconfig";

/// What there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Inside {
    /// What leads to another computer, as the user is shown it.
    pub(super) far: Vec<String>,
    /// The files that neither the index has nor the ignore rules leave out, by their paths
    /// with slashes; one with a slash at its end is another repository.
    pub(super) new: Vec<String>,
    /// Whether there are more of them.
    pub(super) is_cut: bool,
    /// When the folders were looked into, and how long that took.
    looked: Option<(Instant, Duration)>,
}

impl Inside {
    /// What there is in the folders of `repository`, of which `git` has told the settings
    /// `own`. Nothing is asked for on another computer, and no program runs.
    pub(super) fn around(repository: &Repository, own: &Own) -> Self {
        Self::of(repository, own, None)
    }

    /// The same also in the folders that are ignored, and without the new files.
    pub(super) fn everywhere(repository: &Repository, own: &Own) -> Self {
        Self::of(repository, own, Some(Instant::now() + LONG))
    }

    /// The first of them, or the second one until `end`.
    fn of(repository: &Repository, own: &Own, end: Option<Instant>) -> Self {
        // No other system signs in by itself, and there `git` tells the new files.
        if !cfg!(windows) {
            return Self::default();
        }
        let begun = Instant::now();
        let whole = Whole {
            repository,
            index: Index::of(&repository.folder, own),
            own,
            root: fs::canonicalize(&repository.root).ok(),
            end,
            count: AtomicUsize::new(0),
        };
        let mut walk = Walk::new(&whole);
        let mut folders = vec![Waiting {
            folder: repository.root.clone(),
            place: String::new(),
            above: None,
            is_own: true,
        }];
        walk.go(&mut folders, PARTS);
        for part in in_parts(&whole, folders) {
            walk.take(part);
        }
        walk.follow_index();
        Self {
            far: walk.reach.far,
            new: walk.new,
            is_cut: walk.is_cut,
            looked: Some((begun, begun.elapsed())),
        }
    }

    /// The same without the new files, for whoever keeps it.
    pub(super) fn without_files(self) -> Self {
        Self {
            new: Vec::new(),
            ..self
        }
    }

    /// Whether the folders have to be looked into again before something is done: whoever can
    /// write there can have put another repository into them. Nobody spends more than a tenth
    /// of the time with that.
    pub(super) fn is_old(&self) -> bool {
        let looked = self.looked.as_ref();
        cfg!(windows) && looked.is_none_or(|(when, took)| when.elapsed() > *took * 10)
    }
}

/// A folder that is still to be looked into.
struct Waiting {
    folder: PathBuf,
    /// Its path in the repository, with a slash at its end where that is not empty.
    place: String,
    /// The rules of the folder above and its name; `None` for one that a link leads to.
    above: Option<(Arc<Rules>, String)>,
    /// Whether its files belong to the repository, and not to one inside of it or to a folder
    /// elsewhere that a link leads to.
    is_own: bool,
}

/// What all ways through the folders of a repository share.
struct Whole<'a> {
    repository: &'a Repository,
    index: Index,
    own: &'a Own,
    /// The folder with the files without the links on the way there.
    root: Option<PathBuf>,
    /// Until when the ignored folders are looked into as well, where nobody wants the new files.
    end: Option<Instant>,
    /// How many folders were looked into.
    count: AtomicUsize,
}

/// A way through folders of a repository.
struct Walk<'a> {
    whole: &'a Whole<'a>,
    reach: Reach,
    new: Vec<String>,
    is_cut: bool,
    /// The folders that were looked into, as [`Index::mark`] has them.
    seen: HashSet<u64>,
    /// Those that links led to.
    linked: HashSet<PathBuf>,
}

impl Whole<'_> {
    /// Whether one more folder can be looked into.
    fn goes_on(&self) -> bool {
        let count = self.count.fetch_add(1, Ordering::Relaxed);
        count < FOLDERS && self.end.is_none_or(|end| Instant::now() < end)
    }

    /// The rules at the top of the folders, by what `git` says of its settings.
    fn rules(&self) -> Rules {
        let Self {
            repository, own, ..
        } = self;
        let (excludes, is_exact) = (own.excludes.as_ref(), own.is_exact);
        Rules::for_repository(&repository.root, &repository.common, excludes, is_exact)
    }
}

/// Goes through each of `folders` on a few threads beside each other. What they find comes in
/// the order of the folders, so that the user is asked the same each time.
fn in_parts<'a>(whole: &'a Whole<'a>, folders: Vec<Waiting>) -> Vec<Walk<'a>> {
    if folders.is_empty() {
        return Vec::new();
    }
    let next = Mutex::new(folders.into_iter().enumerate());
    let go = || {
        let mut found = Vec::new();
        loop {
            let part = next.lock().unwrap_or_else(PoisonError::into_inner).next();
            let Some((number, folder)) = part else {
                return found;
            };
            let mut walk = Walk::new(whole);
            walk.go(&mut vec![folder], usize::MAX);
            found.push((number, walk));
        }
    };
    let mut parts = thread::scope(|scope| {
        let others = (1..THREADS).map(|_| thread::Builder::new().spawn_scoped(scope, go));
        // Without another thread this one does it all.
        let others: Vec<_> = others.filter_map(Result::ok).collect();
        let mut parts = go();
        for other in others {
            parts.extend(other.join().unwrap_or_else(|reason| panics::go_on(reason)));
        }
        parts
    });
    parts.sort_unstable_by_key(|(number, _)| *number);
    parts.into_iter().map(|(_, walk)| walk).collect()
}

impl<'a> Walk<'a> {
    fn new(whole: &'a Whole<'a>) -> Self {
        Self {
            whole,
            reach: Reach::default(),
            new: Vec::new(),
            is_cut: false,
            seen: HashSet::new(),
            linked: HashSet::new(),
        }
    }

    /// Takes over what `other` found.
    fn take(&mut self, other: Self) {
        self.reach.take(other.reach);
        self.is_cut |= other.is_cut;
        self.seen.extend(other.seen);
        for path in other.new {
            self.note(path);
        }
    }

    /// Looks into `folders` and all that lie in them, as long as fewer than `most` are left.
    fn go(&mut self, folders: &mut Vec<Waiting>, most: usize) {
        let repository = self.whole.repository;
        while folders.len() < most
            && let Some(next) = folders.pop()
        {
            if !self.whole.goes_on() {
                self.is_cut = true;
                self.reach.add(repository, &repository.root, "?");
                folders.clear();
                return;
            }
            self.look_into(next, folders);
        }
    }

    /// Looks into one folder, and adds those in it to `folders`. Those that the rules leave
    /// out and those behind links are only asked whether they are repositories themselves.
    /// But `git` goes through some links of Windows, which can lead to a folder that it
    /// leaves out by its own name.
    fn look_into(&mut self, next: Waiting, folders: &mut Vec<Waiting>) {
        let (repository, index) = (self.whole.repository, &self.whole.index);
        let Waiting {
            folder,
            place,
            above,
            mut is_own,
        } = next;
        let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
        let entries: Vec<(OsString, FileType)> = entries
            .filter_map(|entry| Some((entry.file_name(), entry.file_type().ok()?)))
            .collect();
        let has = |wanted: &str| {
            let mut names = entries.iter();
            names.any(|(name, _)| name.eq_ignore_ascii_case(wanted))
        };
        let bare = place.trim_end_matches('/');
        let is_top = is_own && bare.is_empty();
        if is_own {
            self.seen.insert(index.mark(bare));
        }
        let mut is_other = false;
        if !is_top {
            let is_known = index.modules.contains(bare);
            // One with files that `git` knows is a folder like any other for it.
            let has_files = is_own && index.folders.contains(bare);
            is_other = has(OF_GIT) && self.is_repository(&folder) && !has_files;
            if is_own && is_other && !is_known && !index.has(bare) {
                self.note(place.clone());
            }
            is_own &= !is_known && !is_other;
        }
        let rules = self.whole.end.is_none().then(|| {
            let rules = match above {
                None if is_top => self.whole.rules(),
                None => Rules::for_folder(&folder),
                Some((rules, name)) => {
                    rules.enter_listed(&name, &folder, is_other, has(".gitignore"))
                }
            };
            Arc::new(rules)
        });
        let is_ignored = |name: &str, is_folder: bool| {
            let rules = rules.as_ref();
            rules.is_some_and(|rules| rules.ignored(name, is_folder))
        };
        for (own_name, kind) in entries {
            let name = own_name.to_string_lossy();
            if name.eq_ignore_ascii_case(OF_GIT) {
                continue;
            }
            let (file, path) = (folder.join(&own_name), format!("{place}{name}"));
            let mut is_folder = kind.is_dir();
            if kind.is_symlink() {
                let (real, is_near) = self.follow(&file, &name);
                if let Some(real) = real.filter(|real| self.linked.insert(real.clone())) {
                    folders.push(Waiting {
                        folder: real,
                        place: String::new(),
                        above: None,
                        is_own: false,
                    });
                }
                // Some links of Windows are folders for `git`: at least those with files
                // that it knows, and nobody wants to see one that is ignored as a folder.
                is_folder = is_near && is_own && index.folders.contains(&path);
                if !is_folder && is_near && is_ignored(&name, true) {
                    continue;
                }
            }
            if is_folder && is_ignored(&name, true) {
                self.reach.follow_inner(repository, &file);
            } else if is_folder {
                let above = rules
                    .as_ref()
                    .map(|rules| (Arc::clone(rules), name.into_owned()));
                folders.push(Waiting {
                    folder: file,
                    place: path + "/",
                    above,
                    is_own,
                });
            } else if is_own && !index.has(&path) && !is_ignored(&name, false) {
                // Most files are known, and the rules take longer to ask than the index.
                self.note(path);
            }
            if is_top && own_name.eq_ignore_ascii_case(OF_LFS) {
                self.follow_lfs(&folder.join(&own_name));
            }
        }
    }

    /// Looks at the settings that Git LFS finds in `path`, a file in the folder of the
    /// repository. It can come with a commit, and `git` runs this program for whoever has it.
    fn follow_lfs(&mut self, path: &Path) {
        let is_near = near::read_text(path).is_some_and(|text| !near::names_another(&text));
        if !is_near && near::exists(path) {
            self.reach.add(self.whole.repository, path, "?");
        }
    }

    /// Notes `path`, a new file.
    fn note(&mut self, path: String) {
        if self.whole.end.is_some() {
            return;
        }
        if self.new.len() < MOST {
            self.new.push(path);
        } else {
            self.is_cut = true;
        }
    }

    /// Whether another repository lies in `folder`, which has something called `.git`. One
    /// that leads to another computer counts as one, and nobody looks there.
    fn is_repository(&mut self, folder: &Path) -> bool {
        let before = self.reach.far.len();
        self.reach.follow_inner(self.whole.repository, folder);
        self.reach.far.len() > before || super::holds_one(folder)
    }

    /// Looks where the link `path` leads. Returns the folder that `git` could reach by it and
    /// that is one of the repository, and whether it leads to a folder of this computer.
    fn follow(&mut self, path: &Path, name: &str) -> (Option<PathBuf>, bool) {
        let repository = self.whole.repository;
        if let Some(end) = near::far_end(path) {
            // Any other one is only a name for `git`.
            let front = name.get(..OF_GIT.len());
            let is_read = front.is_some_and(|front| front.eq_ignore_ascii_case(OF_GIT));
            if is_read || OTHERS.iter().any(|own| name.eq_ignore_ascii_case(own)) {
                self.reach.add(repository, path, &end);
            }
            return (None, false);
        }
        self.reach.follow_inner(repository, path);
        let real = fs::canonicalize(path).ok().filter(|real| real.is_dir());
        let is_folder = real.is_some();
        let root = self.whole.root.as_ref();
        let is_inside = |real: &PathBuf| root.is_some_and(|root| real.starts_with(root));
        (real.filter(is_inside), is_folder)
    }

    /// Looks where the index leads `git`: to every file that it lists by the path as it stands
    /// there, before it asks whether a link lies on the way, and to every repository that it
    /// names, also where these are ignored.
    fn follow_index(&mut self) {
        let (repository, index) = (self.whole.repository, &self.whole.index);
        let file = repository.folder.join("index");
        if !index.is_whole {
            // What else there is nobody has seen.
            return self.reach.add(repository, &file, "?");
        }
        for path in &index.odd {
            self.reach.add(repository, &file, path);
        }
        let mut away: Vec<PathBuf> = Vec::new();
        // Each comes after the one that it lies in.
        for path in &index.folders {
            if self.seen.contains(&index.mark(path)) {
                continue;
            }
            let folder = repository.file(path);
            if away.iter().any(|away| folder.starts_with(away)) {
                continue;
            }
            if let Some(end) = near::far_end(&folder) {
                self.reach.add(repository, &folder, &end);
                away.push(folder);
                continue;
            }
            // A folder that took the place of a file can be a repository for `git`.
            for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let kind = entry.file_type().ok();
                if kind.is_some_and(|kind| kind.is_symlink()) {
                    self.follow(&entry.path(), &name);
                } else if index.has(&format!("{path}/{name}")) {
                    self.reach.follow_inner(repository, &entry.path());
                }
            }
        }
        for path in &index.modules {
            self.reach.follow_inner(repository, &repository.file(path));
        }
        // Which files these have `git` reads in a commit, and it asks for each that a link
        // could lead to.
        for path in &index.whole {
            let folder = repository.file(path);
            if away.iter().any(|away| folder.starts_with(away)) {
                continue;
            }
            match near::far_end(&folder) {
                Some(end) => self.reach.add(repository, &folder, &end),
                None => self.reach.follow_links(repository, &folder, false),
            }
        }
    }
}

/// What an index lists.
#[derive(Debug, Default)]
struct Index {
    /// How a path becomes a number, and whether letters of both cases are told apart for it.
    hasher: RandomState,
    is_exact: bool,
    /// All its paths, each as a [`Self::mark`], which takes less room.
    files: HashSet<u64>,
    /// The folders with files, each with those above it, and what it calls repositories.
    folders: BTreeSet<String>,
    modules: BTreeSet<String>,
    /// Those that it lists as a whole, because nobody checked them out. They are among the
    /// repositories too: nobody knows here what belongs to them.
    whole: Vec<String>,
    /// Paths that lead out of the folder, or that Windows takes for others than they say.
    odd: Vec<String>,
    /// How many bytes these take, how many were read, and whether that is all of them.
    size: usize,
    read: usize,
    is_whole: bool,
}

impl Index {
    /// That of the repository folder `folder`, whose settings are `own`. It has to be read as
    /// `git` does it, to the last byte: whoever wrote it could otherwise have both read
    /// something else.
    fn of(folder: &Path, own: &Own) -> Self {
        let mut index = Self {
            is_exact: own.is_exact,
            is_whole: true,
            ..Self::default()
        };
        let path = folder.join("index");
        if !near::exists(&path) {
            return index;
        }
        let id = if own.has_long_numbers { 32 } else { 20 };
        let is_right = index.read(&path, id).is_some_and(|shared| {
            shared.is_none_or(|shared| {
                let name: String = shared.iter().map(|byte| format!("{byte:02x}")).collect();
                let shared = folder.join(format!("sharedindex.{name}"));
                index.read(&shared, id).is_some()
            })
        });
        index.is_whole &= is_right;
        index
    }

    /// A number that stands for `path`.
    fn mark(&self, path: &str) -> u64 {
        if !self.is_exact && path.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.hasher.hash_one(path.to_ascii_lowercase().as_str())
        } else {
            self.hasher.hash_one(path)
        }
    }

    fn has(&self, path: &str) -> bool {
        self.files.contains(&self.mark(path))
    }

    /// Notes the folders that `path` lies in, and itself where it `is_module`.
    fn note(&mut self, path: &str, is_module: bool) {
        let mut size = self.size;
        let mut keep = |place: &mut BTreeSet<String>, name: &str| {
            // Then those above it are there as well.
            if place.contains(name) {
                return false;
            }
            size += name.len() + 64;
            place.insert(name.to_owned());
            size <= KEPT
        };
        if is_module {
            keep(&mut self.modules, path);
        }
        for (at, _) in path.rmatch_indices('/') {
            if !keep(&mut self.folders, &path[..at]) {
                break;
            }
        }
        self.size = size;
        self.is_whole &= size <= KEPT;
    }

    /// Reads the index at `path`, whose files have numbers of `id` bytes. Returns the number
    /// of another index that has the rest of the files, if there is one; `None` when the file
    /// does not have this form to its end.
    fn read(&mut self, path: &Path, id: usize) -> Option<Option<Vec<u8>>> {
        /// The time of the file and the like, of which the mode is the 25th byte and the next.
        const STATE: usize = 40;
        /// The part of the marks of a file that says how long its path is.
        const LENGTH: u16 = 0x0FFF;
        /// How many odd paths are told.
        const TOLD: usize = 20;
        let file = near::is_file(path).then(|| File::open(path).ok())??;
        let length = file.metadata().ok()?.len();
        let mut from = BufReader::new(file);
        let number = |from: &mut BufReader<File>| {
            let mut bytes = [0; 4];
            from.read_exact(&mut bytes).ok()?;
            Some(u32::from_be_bytes(bytes))
        };
        let (signature, version) = (number(&mut from)?, number(&mut from)?);
        let count = number(&mut from)?;
        if signature != u32::from_be_bytes(*b"DIRC") || !(2..=4).contains(&version) {
            return None;
        }
        // The path, and the folder of the one before, which most of them share.
        let (mut name, mut last): (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
        let mut state = vec![0; STATE + id + 2];
        for _ in 0..count {
            from.read_exact(&mut state).ok()?;
            let mode = u32::from_be_bytes(state[24..28].try_into().ok()?);
            let flags = u16::from_be_bytes(state[STATE + id..].try_into().ok()?);
            let is_longer = flags & 0x4000 != 0;
            if is_longer {
                from.read_exact(&mut [0; 2]).ok()?;
            }
            if version >= 4 {
                // So many bytes at the end of the last path are others.
                let keeps = name.len().checked_sub(varying(&mut from)?)?;
                name.truncate(keeps);
            } else {
                name.clear();
            }
            let before = name.len();
            let left = (LONGEST - before) as u64;
            from.by_ref().take(left).read_until(0, &mut name).ok()?;
            let has_end = name.last() == Some(&0);
            if !has_end || name.len() == LONGEST {
                // Either the file ends, or no path is so long.
                self.is_whole &= name.len() < LONGEST;
                return None;
            }
            name.pop();
            // `git` goes by this length and not by the zero, as long as there is room for it.
            if usize::from(flags & LENGTH) != name.len().min(LENGTH.into()) {
                return None;
            }
            if version < 4 {
                // The entry fills eights, with one zero at least.
                let length = state.len() + if is_longer { 2 } else { 0 } + name.len() - before;
                let zeros = 7 - length % 8;
                from.read_exact(&mut [0; 7][..zeros]).ok()?;
            }
            // A few bytes can stand for a long path.
            self.read += name.len() + 1;
            if self.read > READ {
                self.is_whole = false;
                return None;
            }
            // One without a name takes the place of one in the other index. A whole folder
            // that nobody checked out can stand there with a slash, as a repository does.
            let kind = mode & 0o170_000;
            let is_module = matches!(kind, 0o160_000 | 0o040_000);
            let bare = name.strip_suffix(b"/").filter(|_| kind == 0o040_000);
            let bare = bare.unwrap_or(&name);
            if bare.is_empty() {
                continue;
            }
            // `git` makes a name of its own of what is no text.
            let whole = match str::from_utf8(bare) {
                Ok(whole) if !is_odd(bare) => whole,
                _ => {
                    if self.odd.len() < TOLD {
                        self.odd.push(String::from_utf8_lossy(bare).into_owned());
                    }
                    continue;
                }
            };
            self.files.insert(self.mark(whole));
            let end = bare.iter().rposition(|byte| *byte == b'/').unwrap_or(0);
            if is_module || bare[..end] != *last {
                last.clear();
                last.extend_from_slice(&bare[..end]);
                self.note(whole, is_module);
            }
            if kind == 0o040_000 {
                self.size += whole.len();
                self.whole.push(whole.to_owned());
            }
            if !self.is_whole {
                return None;
            }
        }
        // Behind the files come parts with a name and a length, and a number at the end.
        let end = length.checked_sub(id as u64)?;
        let (mut shared, mut parts) = (None, 0);
        while from.stream_position().ok()? < end {
            parts += 1;
            if parts > BEHIND {
                return None;
            }
            let (part, length) = (number(&mut from)?, u64::from(number(&mut from)?));
            let begun = from.stream_position().ok()?;
            if part == u32::from_be_bytes(*b"link") {
                let mut number = vec![0; id];
                from.read_exact(&mut number).ok()?;
                shared = Some(number);
            }
            let next = begun.checked_add(length).filter(|next| *next <= end)?;
            from.seek(std::io::SeekFrom::Start(next)).ok()?;
        }
        (from.stream_position().ok()? == end).then_some(shared)
    }
}

/// Whether `path`, one of an index, leads somewhere else than into the folder, or Windows
/// takes it for another one, or it lies in the folder of a repository. `git` writes no such
/// path, and takes each as it stands.
fn is_odd(path: &[u8]) -> bool {
    let is_part = |part: &[u8]| {
        let is_cut = part.last().is_none_or(|last| b". ".contains(last));
        let is_of_git = part.eq_ignore_ascii_case(OF_GIT.as_bytes());
        !is_cut && !is_of_git && !part.iter().any(|byte| b"\\:".contains(byte))
    };
    !path.split(|byte| *byte == b'/').all(is_part)
}

/// A number of any length, as the fourth version of the index has them.
fn varying(from: &mut impl BufRead) -> Option<usize> {
    let mut number = 0_usize;
    loop {
        let mut byte = [0];
        from.read_exact(&mut byte).ok()?;
        number = number.checked_mul(128)?;
        number += usize::from(byte[0] & 127);
        if byte[0] & 128 == 0 {
            return Some(number);
        }
        number = number.checked_add(1)?;
    }
}

#[cfg(test)]
mod tests;
