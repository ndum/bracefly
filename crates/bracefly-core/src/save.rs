//! Writing texts to their files from any thread. Automatic saving writes in the
//! background on a snapshot of the text, while closing a tab writes at once;
//! every write carries a number that grows with each one, and a file is written
//! only by a number higher than the one that wrote it last, so an older
//! snapshot that finishes late never replaces a newer text. Nor does a write
//! replace what another program wrote since the editor looked at the file last.

use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crate::comparing::BLOCK;
use crate::encoding::Encoding;
use crate::file::{self, Guarded, ReplaceFile, TextFile, WriteError, WriteOut, is_protected};
use crate::history::State;

/// What a file holds of a text: the state that the text had when it was
/// written or read, and the encoding of the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Version {
    /// The state of the text's history.
    pub state: State,
    /// How the file encodes the text.
    pub encoding: Encoding,
}

/// What a file looks like right after the editor wrote it: its time of
/// modification and its size, by which the watcher tells the editor's own saves
/// apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    /// The time of the last modification.
    pub modified: SystemTime,
    /// The size in bytes.
    pub len: u64,
    /// Whether the file has the mark of the system that protects it from
    /// writing.
    pub protected: bool,
}

impl FileStamp {
    /// The stamp of the file at `path` now.
    ///
    /// # Errors
    ///
    /// If the file's metadata cannot be read.
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        Self::from_metadata(&std::fs::metadata(path)?)
    }

    /// The stamp of the file that `metadata` describes.
    ///
    /// # Errors
    ///
    /// If the system keeps no time of modification.
    pub(crate) fn from_metadata(metadata: &Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            len: metadata.len(),
            protected: is_protected(&metadata.permissions()),
        })
    }

    /// Whether nobody has written the file between the two stamps.
    pub(crate) fn same_content(self, other: Self) -> bool {
        self.modified == other.modified && self.len == other.len
    }
}

/// What a write counts on of the file that it replaces: where another program
/// wrote it since, or removed it, it waits for the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Known {
    /// How the file was when the editor read or wrote it last; `None` where
    /// there was none.
    pub stamp: Option<FileStamp>,
    /// The number of the last write of the same text in the background, whose
    /// end may not be noted yet: the file can be as that write left it, too.
    pub running: Option<u64>,
}

/// The last write of the editor to a file.
#[derive(Debug, Default)]
struct Last {
    /// Its number.
    number: u64,
    /// The stamp of the file after it and the digest of what it wrote;
    /// `None` when that is not known.
    left: Option<(FileStamp, u64)>,
}

impl Last {
    /// Whether the file at `path` is neither the one that is `known` nor what
    /// the write that may have ended since left there.
    fn is_overtaken(&self, path: &Path, known: Known) -> bool {
        let now = match FileStamp::of(path) {
            Ok(stamp) => Some(stamp),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            // The write tells what is wrong there.
            Err(_) => return false,
        };
        let is_as = |stamp: Option<FileStamp>| match (stamp, now) {
            (None, None) => true,
            (Some(stamp), Some(now)) => {
                stamp.same_content(now) || self.has_only_another_time(path, stamp, now)
            }
            _ => false,
        };
        let is_done = known.running == Some(self.number);
        let left = self.left.filter(|_| is_done);
        !is_as(known.stamp) && !left.is_some_and(|(stamp, _)| is_as(Some(stamp)))
    }

    /// Whether the file at `path`, whose stamp was `known` and is `now`, still
    /// holds what this write left there. Some drives and programs that copy
    /// files give one another time after it was written.
    fn has_only_another_time(&self, path: &Path, known: FileStamp, now: FileStamp) -> bool {
        self.left.is_some_and(|(stamp, digest)| {
            stamp.same_content(known)
                && stamp.len == now.len
                && digest_of(path).is_ok_and(|now| now == digest)
        })
    }
}

/// A number that differs for files whose bytes differ, made of the one at
/// `path`.
fn digest_of(path: &Path) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut block = vec![0; BLOCK];
    let mut hasher = DefaultHasher::new();
    loop {
        match file.read(&mut block) {
            Ok(0) => return Ok(hasher.finish()),
            Ok(read) => hasher.write(&block[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// A text whose digest, as [`digest_of`] makes it, is known once it is
/// written out.
struct Digested<'a> {
    file: &'a TextFile,
    digest: Cell<u64>,
}

impl WriteOut for Digested<'_> {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        let mut passing = Passing {
            to,
            hasher: DefaultHasher::new(),
        };
        self.file.write_out(&mut passing)?;
        self.digest.set(passing.hasher.finish());
        Ok(())
    }
}

/// Makes the digest of what goes to `to`.
struct Passing<'a> {
    to: &'a mut dyn Write,
    hasher: DefaultHasher,
}

impl Write for Passing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.to.write(bytes)?;
        self.hasher.write(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// The writes of the editor: the replace of the system and, per file, the
/// last write, behind a lock that a write holds.
#[derive(Clone)]
pub(crate) struct Writer {
    replace: Arc<dyn ReplaceFile + Send + Sync>,
    files: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<Last>>>>>,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Writer")
    }
}

impl Writer {
    /// A writer that replaces files through `replace`.
    #[must_use]
    pub(crate) fn new(replace: Arc<dyn ReplaceFile + Send + Sync>) -> Self {
        Self {
            replace,
            files: Arc::default(),
        }
    }

    /// The last write of the file at `path`.
    fn last_of(&self, path: &Path) -> Arc<Mutex<Last>> {
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(files.entry(path.to_path_buf()).or_default())
    }

    /// Lets `write` have the file at `path` alone as write `number`: no
    /// other write of the editor to it happens meanwhile, so that what
    /// `write` reads of the file and what it writes belong together. Returns
    /// `None` without calling it when a write with a higher number wrote the
    /// file already.
    pub(crate) fn alone<T, E>(
        &self,
        path: &Path,
        number: u64,
        write: impl FnOnce(&dyn ReplaceFile) -> Result<T, E>,
    ) -> Result<Option<T>, E> {
        let last = self.last_of(path);
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.number >= number {
            return Ok(None);
        }
        let written = write(&*self.replace)?;
        *last = Last { number, left: None };
        Ok(Some(written))
    }

    /// Writes `file` to `path` as write `number`, unless a write with a
    /// higher number wrote the file already; returns the file's stamp after
    /// the write, or `None` when it was skipped. Writes to one file happen
    /// one after the other. The file there has to be the one that is `known`;
    /// with `None` it is written whatever lies there, because the user said
    /// so.
    ///
    /// # Errors
    ///
    /// Why the file is not written.
    pub(crate) fn write(
        &self,
        file: &TextFile,
        path: &Path,
        number: u64,
        known: Option<Known>,
    ) -> Result<Option<FileStamp>, WriteError> {
        let last = self.last_of(path);
        let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.number >= number {
            return Ok(None);
        }
        let fits = || !known.is_some_and(|known| last.is_overtaken(path, known));
        if !fits() {
            return Err(WriteError::Overtaken);
        }
        file.holds().map_err(WriteError::Lacking)?;
        let contents = Digested {
            file,
            digest: Cell::default(),
        };
        // Until the text is on the disk another program can write the file, too.
        let guarded = Guarded::new(&contents, &fits);
        let written = file::write_out(path, &guarded, &*self.replace);
        if guarded.was_refused() {
            return Err(WriteError::Overtaken);
        }
        written?;
        // The file is written, whatever comes of the stamp.
        *last = Last { number, left: None };
        let stamp = FileStamp::of(path).map_err(|error| WriteError::System(error.into()))?;
        last.left = Some((stamp, contents.digest.get()));
        Ok(Some(stamp))
    }
}

#[cfg(test)]
mod tests {
    use super::{FileStamp, Known, Writer, digest_of};
    use crate::comparing::BLOCK;
    use crate::encoding::Encoding;
    use crate::file::{RenameReplace, ReplaceFile, TextFile, WriteError, WriteOut};
    use crate::testing::Place;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, SystemTime};

    fn file(text: &str) -> TextFile {
        TextFile::decode(text.as_bytes()).expect("text")
    }

    /// The tests of what other programs write count on this.
    #[test]
    fn a_file_that_is_written_again_has_another_stamp_however_soon() {
        let place = Place::new("stamps");
        place.write("a.txt", "0");
        let stamp = || FileStamp::of(&place.join("a.txt")).expect("a stamp");
        for number in 0..50 {
            let before = stamp();
            place.write("a.txt", (number % 10).to_string());
            assert!(!before.same_content(stamp()), "write {number}");
        }
    }

    /// A writer and the file `a.txt` with "one" in a folder of the test.
    fn one_file(test: &str) -> (Place, PathBuf, Writer) {
        let place = Place::new(test);
        place.write("a.txt", "one");
        let path = place.join("a.txt");
        (place, path, Writer::new(Arc::new(RenameReplace)))
    }

    /// The file at `path` as it is now.
    fn known(path: &Path) -> Known {
        Known {
            stamp: FileStamp::of(path).ok(),
            running: None,
        }
    }

    #[test]
    fn a_write_waits_for_the_user_where_another_program_was_at_the_file() {
        let (place, path, writer) = one_file("overtaken");
        let before = known(&path);
        place.write("a.txt", "theirs");
        let mine = file("mine");
        let overtaken = Err(WriteError::Overtaken);
        assert_eq!(writer.write(&mine, &path, 1, Some(before)), overtaken);
        // A file that came where none was belongs to another program, too.
        let nothing = Some(Known::default());
        assert_eq!(writer.write(&mine, &path, 1, nothing), overtaken);
        assert_eq!(std::fs::read_to_string(&path).expect("there"), "theirs");
        // The failed ones left the way free for one that knows the file.
        let written = writer.write(&mine, &path, 1, Some(known(&path)));
        assert_eq!(written, Ok(FileStamp::of(&path).ok()));
        // One that is gone is written again as a new one only.
        let before = known(&path);
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(writer.write(&mine, &path, 2, Some(before)), overtaken);
        assert!(!path.exists());
        assert!(writer.write(&mine, &path, 2, nothing).is_ok());
        // What the user chose in a dialog goes over whatever is there.
        place.write("a.txt", "theirs again");
        assert!(writer.write(&mine, &path, 3, None).is_ok());
        assert_eq!(std::fs::read_to_string(&path).expect("there"), "mine");
    }

    /// Another program writes the file, or removes it, while the text is on its way to the
    /// disk.
    #[test]
    fn a_write_waits_for_the_user_also_where_another_program_came_at_last() {
        struct Late(PathBuf, bool);
        impl ReplaceFile for Late {
            fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
                if self.1 {
                    std::fs::remove_file(&self.0)?;
                } else {
                    std::fs::write(&self.0, "theirs")?;
                }
                RenameReplace.replace_file(path, contents)
            }
        }
        for removes in [false, true] {
            let (_place, path, _) = one_file("at-last");
            let writer = Writer::new(Arc::new(Late(path.clone(), removes)));
            let known = Some(known(&path));
            let written = writer.write(&file("mine"), &path, 1, known);
            assert_eq!(written, Err(WriteError::Overtaken));
            let there = std::fs::read_to_string(&path).ok();
            assert_eq!(there.as_deref(), (!removes).then_some("theirs"));
        }
    }

    #[test]
    fn a_write_of_the_same_text_before_is_no_other_program() {
        let (place, path, writer) = one_file("running");
        let before = known(&path);
        let running = |number| {
            Some(Known {
                running: Some(number),
                ..before
            })
        };
        assert!(writer.write(&file("two"), &path, 1, Some(before)).is_ok());
        // Nobody has noted its end yet, and the next one follows at once.
        assert!(writer.write(&file("three"), &path, 2, running(1)).is_ok());
        assert_eq!(std::fs::read_to_string(&path).expect("there"), "three");
        // Write 3 has not begun: the file is as the write before left it,
        // which this one does not know of.
        let overtaken = Err(WriteError::Overtaken);
        assert_eq!(writer.write(&file("four"), &path, 4, running(3)), overtaken);
        // After its own write another program was there.
        place.write("a.txt", "theirs");
        assert_eq!(writer.write(&file("four"), &path, 4, running(2)), overtaken);
    }

    #[test]
    fn a_file_that_got_another_time_and_kept_its_content_is_the_same() {
        let (place, path, writer) = one_file("times");
        let first = writer.write(&file("two"), &path, 1, None).expect("written");
        let first = Some(Known {
            stamp: first,
            running: None,
        });
        let later = SystemTime::now() + Duration::from_secs(5);
        let set_time = || {
            let file = std::fs::OpenOptions::new().write(true).open(&path);
            file.and_then(|file| file.set_modified(later)).expect("set");
        };
        set_time();
        let second = writer
            .write(&file("three"), &path, 2, first)
            .expect("written");
        let second = Some(Known {
            stamp: second,
            running: None,
        });
        // Another content of the same length is another file.
        place.write("a.txt", "THREE");
        set_time();
        let overtaken = Err(WriteError::Overtaken);
        assert_eq!(writer.write(&file("four"), &path, 3, second), overtaken);
        // And so is what the editor itself wrote before it took a newer one.
        place.write("a.txt", "three");
        set_time();
        assert_eq!(writer.write(&file("four"), &path, 3, first), overtaken);
        assert!(writer.write(&file("four"), &path, 3, second).is_ok());
    }

    #[test]
    fn the_digest_of_a_write_is_that_of_the_file() {
        let (_place, path, writer) = one_file("digest");
        let mut file = file(&"Gr\u{F6}sse\n".repeat(BLOCK / 4));
        for (number, encoding) in (1..).zip(Encoding::ALL) {
            file.encoding = encoding;
            let stamp = writer.write(&file, &path, number, None).expect("written");
            let last = writer.last_of(&path);
            let left = last.lock().expect("no panic").left.expect("a digest");
            assert_eq!(Some(left.0), stamp);
            assert_eq!(left.1, digest_of(&path).expect("a file"), "{encoding:?}");
        }
        assert!(digest_of(&path.with_extension("none")).is_err());
    }

    #[test]
    fn an_older_write_never_replaces_a_newer_one() {
        let place = Place::new("writer");
        let path = place.join("a.txt");
        let writer = Writer::new(Arc::new(RenameReplace));
        let stamp = writer.write(&file("new"), &path, 2, None).expect("written");
        assert_eq!(stamp.map(|stamp| stamp.len), Some(3));
        // Write 1 finishes later and is skipped.
        assert_eq!(writer.write(&file("old!"), &path, 1, None), Ok(None));
        assert_eq!(std::fs::read_to_string(&path).expect("readable"), "new");
        // A failed write reports the system's message.
        let missing = place.join("no such folder").join("b.txt");
        assert!(writer.write(&file("x"), &missing, 3, None).is_err());
        // Each file counts its own writes.
        let other = place.join("b.txt");
        assert!(
            writer
                .write(&file("other"), &other, 1, None)
                .is_ok_and(|stamp| stamp.is_some())
        );
        // Who only looks at a file and leaves it does not count as a write.
        let looked: Result<Option<()>, &str> = writer.alone(&path, 9, |_| Err("left"));
        assert_eq!(looked, Err("left"));
        assert!(
            writer
                .write(&file("newer"), &path, 3, None)
                .is_ok_and(|stamp| stamp.is_some())
        );
    }

    /// Counts the writes under way, all together and for each file, and
    /// holds each until two are, for ten seconds at most.
    #[derive(Default)]
    struct Meeting {
        inside: Mutex<(usize, usize, HashMap<PathBuf, usize>)>,
        entered: Condvar,
    }

    impl ReplaceFile for Meeting {
        fn replace_file(&self, path: &Path, _contents: &dyn WriteOut) -> std::io::Result<()> {
            let mut inside = self.inside.lock().expect("the counts");
            inside.0 += 1;
            inside.1 = inside.1.max(inside.0);
            let of_file = inside.2.entry(path.to_path_buf()).or_default();
            *of_file += 1;
            assert_eq!(*of_file, 1, "two writes to {}", path.display());
            self.entered.notify_all();
            let (mut inside, _) = self
                .entered
                .wait_timeout_while(inside, Duration::from_secs(10), |inside| inside.1 < 2)
                .expect("the counts");
            inside.0 -= 1;
            *inside.2.entry(path.to_path_buf()).or_default() -= 1;
            Ok(())
        }
    }

    #[test]
    fn files_are_written_side_by_side_and_one_file_by_one_write_at_a_time() {
        let meeting = Arc::new(Meeting::default());
        let writer = Writer::new(Arc::clone(&meeting) as Arc<dyn ReplaceFile + Send + Sync>);
        std::thread::scope(|scope| {
            for number in 1..=8 {
                let writer = writer.clone();
                scope.spawn(move || {
                    let path = if number % 2 == 0 { "a.txt" } else { "b.txt" };
                    let _ = writer.write(&file("x"), Path::new(path), number, None);
                });
            }
        });
        assert_eq!(meeting.inside.lock().expect("the counts").1, 2);
    }
}
