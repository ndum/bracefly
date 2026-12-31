//! Reading files beside the windows. A thread opens a file and reads it, block
//! by block, right into the text, so that the window stays usable and a file
//! never stands in memory twice. Opening it is part of that, because it can
//! take the longest: Windows lets nobody read a file that was just written
//! before its virus scanner has looked through it, and that took two thirds of
//! a second with 20 MB.
//!
//! A file that another program changed is held against the text that it had,
//! and only the lines that differ are read into memory. The window shows the
//! old text until then.
//!
//! Before a file is read, and again as it goes on, what its text needs is held
//! against the memory that the system can still give. A file that needs more
//! is not read: a program that asks for more than there is ends at once, and
//! with it every other window.

use std::convert::Infallible;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::comparing::{BLOCK, Content, Difference, difference};
use crate::encoding::{Encoding, Fallback};
use crate::file::{InFile, Lock, Opened, ReadError, START, TextFile};
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::system_error::SystemError;
use crate::view::Renewed;
use crate::work::{Progress, Work};

/// How long a window waits for a text before it shows that it is being read:
/// what is there sooner shows without a flicker.
pub(crate) const PATIENCE: Duration = Duration::from_millis(100);
/// After how many bytes of a file the memory is asked for again.
const STRETCH: u64 = 64 << 20;
/// Up to how many bytes a changed file is held against its old text at once,
/// without a question for the memory, as a file that short is read. In the
/// tests that are a few bytes, so that nearly every file goes the way of the
/// large ones.
const UNASKED: u64 = if cfg!(test) { 8 } else { START as u64 };

/// How much of the memory no text gets: it is for everything else that the
/// editor does, above all for drawing and in its other windows.
const RESERVE: u64 = 256 << 20;

/// How many of `free` bytes the texts get. Of little memory half of it is
/// kept, so that small files still open.
const fn for_texts(free: u64) -> u64 {
    let half = free / 2;
    free - if half < RESERVE { half } else { RESERVE }
}

/// How much memory the text of a file with `bytes` bytes needs. The editor
/// held 1.37 to 1.41 times as much as three large files had.
const fn needed(bytes: u64) -> u64 {
    bytes.saturating_add(bytes / 2)
}

/// How much memory it takes to give the lines of `difference` the place of the
/// old ones: the step of undo keeps both, and the text has the new ones once
/// more.
const fn needed_for(difference: &Difference) -> u64 {
    let Difference { gone, came } = difference;
    let (gone, came) = (gone.end - gone.start, came.end - came.start);
    needed(came as u64)
        .saturating_add(came as u64)
        .saturating_add(gone as u64)
}

/// A file needs more memory than the system can give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shortage {
    /// How many bytes it needs.
    pub(crate) needed: u64,
    /// How many there are for it: what the system can still give, less what is
    /// kept for the rest of the editor and what other reads will take.
    pub(crate) free: u64,
}

/// Asks the system how many bytes it can still give, of which so many are
/// wanted; `None` where it does not say.
type AskSystem = dyn Fn(u64) -> Option<u64> + Send + Sync;

/// The memory that the system can still give the editor.
#[derive(Clone)]
pub(crate) struct Memory {
    free: Arc<AskSystem>,
    /// What the reads that run will still take of it.
    promised: Arc<Mutex<u64>>,
}

impl Memory {
    /// The memory of which `free` tells how much is left, when so much of it
    /// is wanted.
    pub(crate) fn new(free: impl Fn(u64) -> Option<u64> + Send + Sync + 'static) -> Self {
        Self {
            free: Arc::new(free),
            promised: Arc::default(),
        }
    }

    /// Promises `needed` bytes to a read, unless there are fewer.
    fn promise(&self, needed: u64) -> Result<Promise, Shortage> {
        let mut promise = Promise {
            memory: self.clone(),
            bytes: 0,
        };
        promise.renew(needed, 0)?;
        Ok(promise)
    }
}

impl fmt::Debug for Memory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Memory({:?})", self.promised)
    }
}

/// What a read that runs will still take of the memory, which the others leave
/// to it.
#[derive(Debug)]
pub(crate) struct Promise {
    memory: Memory,
    bytes: u64,
}

impl Promise {
    fn promised(&self) -> MutexGuard<'_, u64> {
        let promised = self.memory.promised.lock();
        promised.unwrap_or_else(PoisonError::into_inner)
    }

    /// The read has taken `taken` bytes and needs `needed` more, which it is
    /// promised unless there are fewer.
    pub(crate) fn renew(&mut self, needed: u64, taken: u64) -> Result<(), Shortage> {
        let mut promised = self.promised();
        let others = promised.saturating_sub(self.bytes);
        let wanted = needed.saturating_add(others).saturating_add(RESERVE);
        if let Some(free) = (self.memory.free)(wanted) {
            let free = for_texts(free).saturating_sub(others);
            if needed > free {
                return Err(Shortage {
                    needed: needed.saturating_add(taken),
                    free: free.saturating_add(taken),
                });
            }
        }
        *promised = others.saturating_add(needed);
        drop(promised);
        self.bytes = needed;
        Ok(())
    }
}

impl Drop for Promise {
    fn drop(&mut self) {
        let mut promised = self.promised();
        *promised = promised.saturating_sub(self.bytes);
    }
}

/// What a file holds.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// How the file was before any of its bytes were read.
    pub(crate) stamp: Option<FileStamp>,
    /// The text file; an empty one for a file that is not text.
    pub(crate) file: TextFile,
    /// Why the text cannot be changed, if there is a reason.
    pub(crate) lock: Option<Lock>,
    /// The digest of the text, where it was asked for.
    pub(crate) digest: Option<u64>,
}

/// Why a file was not read to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unreadable {
    /// It needs too much memory.
    TooLarge(Shortage),
    /// The system stopped it.
    Failed(SystemError),
}

impl From<io::Error> for Unreadable {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.into())
    }
}

/// A read that has begun.
pub(crate) type Reading = Work<Result<Found, Unreadable>>;

/// What came of holding a file that another program changed against the text
/// that it had.
#[derive(Debug, Default)]
pub(crate) struct Compared {
    /// How the file was before any of its bytes were read.
    pub(crate) stamp: Option<FileStamp>,
    /// What gives way in the text.
    pub(crate) renewed: Renewed,
    /// Why the text cannot be changed, if there is a reason; a file that is
    /// not text any more says so here.
    pub(crate) lock: Option<Lock>,
}

/// A file that another program changed, while it is held against the text that
/// it had.
pub(crate) type Comparison = Work<Result<Compared, Unreadable>>;

/// What ends a read before the end of the file.
enum End {
    NotText,
    TooLarge(Shortage),
    Failed(io::Error),
    /// Nobody wants the text any more.
    Stopped,
}

impl From<ReadError> for End {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::NotText => Self::NotText,
            ReadError::Io(error) => Self::Failed(error),
        }
    }
}

impl From<io::Error> for End {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<Shortage> for End {
    fn from(shortage: Shortage) -> Self {
        Self::TooLarge(shortage)
    }
}

/// A text in memory is always there.
impl From<Infallible> for End {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl End {
    /// Why the file was not read, or `Ok` for one that is not text.
    fn reason(self) -> Result<(), Unreadable> {
        match self {
            Self::NotText => Ok(()),
            Self::TooLarge(shortage) => Err(Unreadable::TooLarge(shortage)),
            Self::Failed(error) => Err(error.into()),
            Self::Stopped => Err(Unreadable::Failed(SystemError::Cancelled)),
        }
    }
}

/// How the files of the editor are read.
#[derive(Clone)]
pub(crate) struct Reader {
    memory: Memory,
    /// How long a window waits for a text; `None` for up to its end, as the
    /// tests do that are not about the waiting.
    patience: Option<Duration>,
    /// Where a test holds the reads.
    #[cfg(test)]
    gate: Option<crate::testing::Gate>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new(Memory::new(|_| None))
    }
}

impl fmt::Debug for Reader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Reader({:?}, {:?})", self.memory, self.patience)
    }
}

impl Reader {
    /// A reader of files whose texts get their memory from `memory`.
    pub(crate) fn new(memory: Memory) -> Self {
        Self {
            memory,
            patience: (!cfg!(test)).then_some(PATIENCE),
            #[cfg(test)]
            gate: None,
        }
    }

    /// One whose reads stop at the gate of `held` before each block, and for
    /// which no window waits.
    #[cfg(test)]
    pub(crate) fn held(memory: Memory, held: &crate::testing::Held) -> Self {
        Self {
            memory,
            patience: Some(Duration::ZERO),
            gate: Some(held.gate()),
        }
    }

    /// Until when a window waits for a read that began at `since`: for one that
    /// it `shows` a moment, and for the others not at all; `None` without an
    /// end.
    pub(crate) fn deadline(&self, since: Instant, shows: bool) -> Option<Instant> {
        let patience = self.patience?;
        Some(if shows { since + patience } else { since })
    }

    /// Until when a file is left alone whose comparison began at `since` and
    /// ended at `now`: as long as that took, so that a large file that goes on
    /// changing does not keep the machine busy. `None` for at once.
    pub(crate) fn rest(&self, since: Instant, now: Instant) -> Option<Instant> {
        self.patience?;
        Some(now + now.saturating_duration_since(since))
    }

    /// Begins to read the file at `path`, as `fallback` says when its bytes are
    /// neither marked nor UTF-8, and returns how the file is now. With `digest`
    /// the read makes the digest of the text, too.
    ///
    /// # Errors
    ///
    /// If no file is there.
    pub(crate) fn read(
        &self,
        path: &Path,
        fallback: impl Into<Fallback>,
        digest: bool,
    ) -> io::Result<(Reading, Option<FileStamp>)> {
        let fallback = fallback.into();
        let metadata = fs::metadata(path)?;
        // A pipe is none either, and reading one could wait for good.
        if !metadata.is_file() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        let length = metadata.len();
        let path = path.to_path_buf();
        let memory = self.memory.clone();
        #[cfg(test)]
        let pass = self.gate.as_ref().map(crate::testing::Gate::enter);
        let reading = Work::begin(length, move |progress| {
            #[cfg(test)]
            if let Some(pass) = &pass {
                pass.open()?;
            }
            let opened = Opened::of(&path)?;
            let stamp = opened.stamp;
            // A short file gets its memory without a question: all files of a
            // session are read at once, and each that asks has the whole
            // reserve held ready for it for a moment.
            if opened.is_whole() {
                let file = opened.read(fallback, |_, _| Ok(()));
                return found(file, stamp, &path, digest);
            }
            // A system that has to find the memory first takes its time.
            let mut watch = match memory.promise(needed(opened.length)) {
                Ok(promise) => Watched::new(opened.length, promise, progress),
                Err(shortage) => return Err(Unreadable::TooLarge(shortage)),
            };
            let file = opened.read(fallback, |read, text| {
                #[cfg(test)]
                if let Some(pass) = &pass {
                    pass.wait(read).map_err(End::Failed)?;
                }
                watch.reached(read, text)
            });
            found(file, stamp, &path, digest)
        });
        Ok((reading, FileStamp::from_metadata(&metadata).ok()))
    }

    /// Begins to hold the file at `path`, which another program changed,
    /// against `text`, which it had in `encoding`; `fallback` is as for
    /// [`Self::read`].
    pub(crate) fn compare(
        &self,
        path: &Path,
        text: &Rope,
        encoding: Encoding,
        fallback: impl Into<Fallback>,
    ) -> Comparison {
        let known = Known {
            text: text.clone(),
            encoding,
            fallback: fallback.into(),
        };
        let path = path.to_path_buf();
        let memory = self.memory.clone();
        #[cfg(test)]
        let pass = self.gate.as_ref().map(crate::testing::Gate::enter);
        // Nobody asks how far it is, because the window shows the old text.
        Work::begin(0, move |progress| {
            #[cfg(test)]
            if let Some(pass) = &pass {
                pass.open()?;
            }
            let opened = Opened::of(&path)?;
            let stamp = opened.stamp;
            if opened.is_whole() && opened.length.max(known.text.len_bytes() as u64) <= UNASKED {
                let file = opened.read(known.fallback, |_, _| Ok(()));
                let changed = file.and_then(|file| known.against(file, |_| Ok(()), |_| Ok(())));
                return compared(changed, stamp, &path);
            }
            let go_on = |done: u64| {
                #[cfg(test)]
                if let Some(pass) = &pass {
                    pass.wait(done)?;
                }
                progress.reached(done);
                if progress.is_stopped() {
                    return Err(End::Stopped);
                }
                Ok(())
            };
            compared(known.renew(opened, &memory, go_on, progress), stamp, &path)
        })
    }
}

/// The text of a file before another program changed it.
struct Known {
    text: Rope,
    /// The encoding that the file was in.
    encoding: Encoding,
    /// How it is taken when it is neither marked nor UTF-8.
    fallback: Fallback,
}

impl Known {
    /// Holds what the file has now, which is `opened`, against the text, with
    /// the memory for what differs from `memory`; `go_on` is asked before each
    /// block. Returns whether bytes of the file are no text in its encoding,
    /// too.
    fn renew(
        self,
        mut opened: Opened,
        memory: &Memory,
        mut go_on: impl FnMut(u64) -> Result<(), End>,
        progress: &Progress,
    ) -> Result<(Renewed, bool), End> {
        if let Some(mut file) = opened.in_utf8(self.encoding) {
            if let Some(renewed) = self.against_bytes(&mut file, memory, &mut go_on)? {
                return Ok((renewed, false));
            }
            // It is no UTF-8 any more. Reading all of it tells what it is.
            opened.back_to_start()?;
        }
        let length = opened.length;
        let promise = memory.promise(needed(length))?;
        let mut watch = Watched::new(length, promise, progress);
        let file = opened.read(self.fallback, |read, text| {
            go_on(read)?;
            watch.reached(read, text)
        })?;
        let taken = needed(file.text.len_bytes() as u64);
        let has_room = |difference: &Difference| {
            let needed = needed_for(difference);
            Ok(watch.promise.renew(needed, taken)?)
        };
        self.against(file, go_on, has_room)
    }

    /// Holds the bytes of a file against the text and reads only what differs,
    /// which `None` says is no UTF-8.
    fn against_bytes(
        &self,
        file: &mut InFile<'_>,
        memory: &Memory,
        go_on: &mut impl FnMut(u64) -> Result<(), End>,
    ) -> Result<Option<Renewed>, End> {
        let mut done = 0;
        let found = difference(&self.text, file, |compared| {
            done = compared as u64;
            go_on(done)
        });
        let Some(difference) = found? else {
            return Ok(Some(Renewed::same(self.encoding)));
        };
        // It holds until the lines are in the text.
        let _promise = memory.promise(needed_for(&difference))?;
        let Difference { gone, came } = difference;
        let mut bytes = vec![0; came.len()];
        let mut at = came.start;
        for block in bytes.chunks_mut(BLOCK) {
            go_on(done)?;
            file.read_at(at, block)?;
            at += block.len();
            done += block.len() as u64;
        }
        let inserted = String::from_utf8(bytes).ok();
        let renew = |inserted| Renewed::with(&self.text, gone, inserted, self.encoding);
        Ok(inserted.map(renew))
    }

    /// Holds `file`, which is read, against the text; `has_room` is asked
    /// before the lines that differ are copied.
    fn against(
        &self,
        file: TextFile,
        mut go_on: impl FnMut(u64) -> Result<(), End>,
        has_room: impl FnOnce(&Difference) -> Result<(), End>,
    ) -> Result<(Renewed, bool), End> {
        let go_on = |compared: usize| go_on(compared as u64);
        let difference = difference(&self.text, &mut &file.text, go_on)?;
        if let Some(difference) = &difference {
            has_room(difference)?;
        }
        let lossy = file.lossy;
        let renewed = Renewed::of(file, difference, &self.text, self.encoding);
        Ok((renewed, lossy))
    }
}

/// Why the text of the file at `path` cannot be changed, of which some bytes
/// are no text with `lossy`.
fn lock_of(path: &Path, lossy: bool) -> Option<Lock> {
    if lossy {
        Some(Lock::Lossy)
    } else {
        Lock::of(path)
    }
}

/// What came of reading `file` at `path`, which had `stamp`, with the reason
/// why its text cannot be changed.
fn found(
    file: Result<TextFile, End>,
    stamp: Option<FileStamp>,
    path: &Path,
    digest: bool,
) -> Result<Found, Unreadable> {
    match file {
        Ok(file) => Ok(Found {
            stamp,
            lock: lock_of(path, file.lossy),
            digest: digest.then(|| file.text.digest()),
            file,
        }),
        Err(end) => end.reason().map(|()| Found {
            stamp,
            lock: Some(Lock::NotText),
            ..Found::default()
        }),
    }
}

/// The same of holding it against the text that it had.
fn compared(
    changed: Result<(Renewed, bool), End>,
    stamp: Option<FileStamp>,
    path: &Path,
) -> Result<Compared, Unreadable> {
    match changed {
        Ok((renewed, lossy)) => Ok(Compared {
            stamp,
            renewed,
            lock: lock_of(path, lossy),
        }),
        Err(end) => end.reason().map(|()| Compared {
            stamp,
            lock: Some(Lock::NotText),
            ..Compared::default()
        }),
    }
}

/// A read on its thread as it goes on.
struct Watched<'a> {
    /// How many bytes the file had when it was opened.
    length: u64,
    /// The memory for what is still to come.
    promise: Promise,
    /// From how many bytes on that is asked for again.
    next: u64,
    progress: &'a Progress,
}

impl<'a> Watched<'a> {
    const fn new(length: u64, promise: Promise, progress: &'a Progress) -> Self {
        Self {
            length,
            promise,
            next: STRETCH,
            progress,
        }
    }

    /// Notes that `read` bytes of the file are read, which gave `text` bytes of
    /// text, and tells whether the read goes on.
    fn reached(&mut self, read: u64, text: usize) -> Result<(), End> {
        if self.progress.is_stopped() {
            return Err(End::Stopped);
        }
        self.progress.reached(read);
        if read >= self.next {
            self.next = read + STRETCH;
            // One that has grown since, or that has no size, goes on for
            // another stretch.
            let rest = match self.length.checked_sub(read) {
                Some(rest) if rest > 0 => rest,
                _ => STRETCH,
            };
            // The rest gives as much text for its bytes as what is read.
            let text = text as u64;
            let rest = u128::from(rest) * u128::from(text) / u128::from(read);
            let rest = u64::try_from(rest).unwrap_or(u64::MAX);
            self.promise.renew(needed(rest), needed(text))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
