//! The safe save: what a file is to hold goes to a temporary file, which then
//! takes the place of the file in one step.

use std::cell::Cell;
use std::fmt;
use std::fs::{self, File};
use std::hash::{BuildHasher as _, RandomState};
use std::io::{self, ErrorKind, Read as _, Seek as _, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// What a file is to hold, which writes itself out: that of a large text goes
/// to the disk block by block, without a copy of the whole in memory.
pub trait WriteOut {
    /// Writes all of it to `to`.
    ///
    /// # Errors
    ///
    /// As `to`.
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()>;

    /// Whether the file is still the one that this is for. That is asked right before
    /// this takes its place, which can be a while after all of it was written out.
    fn is_wanted(&self) -> bool {
        true
    }
}

/// Bytes, as they are.
impl<T: AsRef<[u8]>> WriteOut for T {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        to.write_all(self.as_ref())
    }
}

/// Contents for a file as somebody knows it: `fits` tells whether it still is that one.
pub(crate) struct Guarded<'a> {
    contents: &'a dyn WriteOut,
    fits: &'a dyn Fn() -> bool,
    was_refused: Cell<bool>,
}

impl<'a> Guarded<'a> {
    pub(crate) fn new(contents: &'a dyn WriteOut, fits: &'a dyn Fn() -> bool) -> Self {
        Self {
            contents,
            fits,
            was_refused: Cell::new(false),
        }
    }

    /// Whether the file was another one at last, so that it was left as it is.
    pub(crate) const fn was_refused(&self) -> bool {
        self.was_refused.get()
    }
}

impl WriteOut for Guarded<'_> {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        self.contents.write_out(to)
    }

    fn is_wanted(&self) -> bool {
        let fits = (self.fits)();
        self.was_refused.set(!fits);
        fits
    }
}

/// The error of a write that broke off halfway in the file itself, which has neither its
/// old contents nor all of the new ones now. The new ones are whole in another file.
#[derive(Debug)]
pub(crate) struct Torn {
    /// That other file.
    pub(crate) whole: PathBuf,
    error: io::Error,
}

impl Torn {
    /// What `error` says of it, if it is one.
    pub(crate) fn of(error: &io::Error) -> Option<&Self> {
        error.get_ref()?.downcast_ref()
    }
}

impl fmt::Display for Torn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "written only in part: {}", self.error)
    }
}

impl std::error::Error for Torn {}

/// Replaces the content of a file in one step.
pub trait ReplaceFile {
    /// Writes `contents` to a temporary file and lets it replace the file at
    /// `path`, which need not exist yet and is no link.
    ///
    /// # Errors
    ///
    /// If the temporary file cannot be written or the replace fails; the file
    /// at `path` then keeps its old content. [`replace_through_temporary`]
    /// says what a failure halfway leaves.
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> io::Result<()>;

    /// Writes `contents` into the file at `path` as [`Self::replace_file`]
    /// does. Where a link lies there, that is the file behind it, so that the
    /// link stays.
    ///
    /// # Errors
    ///
    /// As [`Self::replace_file`], and if the link leads nowhere.
    fn write_file(&self, path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
        if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink()) {
            self.replace_file(&fs::canonicalize(path)?, contents)
        } else {
            self.replace_file(path, contents)
        }
    }
}

/// The portable fallback of [`ReplaceFile`]: a temporary file renamed over
/// the target. A rename gives the file the temporary file's metadata, so the
/// platform crates replace it with the system's own calls, which keep the
/// metadata.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenameReplace;

impl ReplaceFile for RenameReplace {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
        let put = |temporary: &Path, path: &Path| fs::rename(temporary, path);
        let way = Way {
            make: make_temporary,
            flush: File::sync_all,
            ready: |_: &Path| (),
            put,
        };
        replace_through_temporary(path, contents, &way)
    }
}

/// Makes the temporary file at `path`. Whatever lies there goes first and is not opened:
/// it can be what an earlier call left, but also a link that somebody else put into the
/// folder and that leads to another file of the user. A file `is_private` when it takes
/// the place of another one, which can have narrower rights than a new file gets.
///
/// # Errors
///
/// If it cannot be made.
pub fn make_temporary(path: &Path, is_private: bool) -> io::Result<File> {
    alone(path, || {
        let mut options = File::options();
        options.write(true).create_new(true);
        if is_private {
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        }
        options.open(path)
    })
}

/// Lets `make` make the file at `path`, after what lies there has gone. `make` fails where
/// something is.
///
/// # Errors
///
/// As `make`, and if what lies there cannot go.
pub fn alone(path: &Path, make: impl Fn() -> io::Result<File>) -> io::Result<File> {
    match make() {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            fs::remove_file(path)?;
            make()
        }
        made => made,
    }
}

/// The most bytes of a file that are kept while others are written in their place.
const MOST_KEPT: u64 = 64 << 20;

/// Writes what is in the file at `from` into the one at `path` itself, which `open` opens to
/// be read and written and which keeps its rights, and has `flush` bring it to the disk. That
/// is not one step: where it breaks off, the old contents come back.
///
/// # Errors
///
/// If it cannot be written. Where the old contents do not come back either, the error says
/// so, and what is at `from` is all that there is.
pub fn write_in_place(
    from: &Path,
    path: &Path,
    open: impl FnOnce(&Path) -> io::Result<File>,
    flush: impl Fn(&File) -> io::Result<()>,
) -> io::Result<()> {
    let mut new = File::open(from)?;
    let mut to = open(path)?;
    let (length, was) = (new.metadata()?.len(), to.metadata()?.len());
    let old = if was <= MOST_KEPT {
        let mut old = Vec::new();
        to.read_to_end(&mut old)?;
        to.rewind()?;
        Some(old)
    } else {
        None
    };
    // The file gets its new length first: a full disk says so while the old text is whole.
    let written = to
        .set_len(length)
        .and_then(|()| io::copy(&mut new, &mut to))
        .and_then(|_| flush(&to));
    let Err(error) = written else {
        return Ok(());
    };
    let back = old.is_some_and(|old| {
        let back = to
            .rewind()
            .and_then(|()| to.write_all(&old))
            .and_then(|()| to.set_len(old.len() as u64));
        back.and_then(|()| flush(&to)).is_ok()
    });
    if back {
        return Err(error);
    }
    let (kind, whole) = (error.kind(), from.to_path_buf());
    Err(io::Error::new(kind, Torn { whole, error }))
}

/// How a system lets a new file take the place of another one.
pub struct Way<Make, Flush, Ready, Put> {
    /// Makes the temporary file, as [`make_temporary`] does.
    pub make: Make,
    /// Brings it to the disk before what follows.
    pub flush: Flush,
    /// Does with the file, which is closed by then, what takes its time and changes
    /// nothing: between this and `put` nobody else is to write the other one.
    pub ready: Ready,
    /// Gives it the place of the other one, where a file lies or not.
    pub put: Put,
}

/// Where the temporary file of the one at `path` lies: beside it, with its name in the front.
/// Nobody else can foresee the rest, so that nobody puts something there first. It is the
/// same as long as the program runs, which finds again what a failure halfway left.
fn temporary_of(path: &Path) -> io::Result<PathBuf> {
    /// What of a long name has room beside the rest.
    const LETTERS: usize = 60;
    static OWN: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    let name = path.file_name().ok_or(ErrorKind::InvalidFilename)?;
    let start: String = name.to_string_lossy().chars().take(LETTERS).collect();
    let mark = OWN.hash_one(path);
    Ok(path.with_file_name(format!(".{start}.bracefly-{mark:016x}.tmp")))
}

/// Writes `contents` to a temporary file in the folder of `path` and lets it take the
/// place of `path` in the `way` of the system: the safe save of every system.
///
/// After a failure the file at `path` has its old content, and the temporary
/// file goes. But a system can fail halfway, when the old file has gone
/// already, as `ReplaceFileW` does with its errors 1176 and 1177. Then the
/// temporary file holds the only copy on the disk: it takes the free place,
/// and where that fails too, it stays. It stays also where [`write_in_place`] could not
/// bring the old contents back.
///
/// # Errors
///
/// If the temporary file cannot be written, if the contents are no longer wanted there, or
/// if `put` fails.
pub fn replace_through_temporary<Make, Flush, Ready, Put>(
    path: &Path,
    contents: &dyn WriteOut,
    way: &Way<Make, Flush, Ready, Put>,
) -> io::Result<()>
where
    Make: Fn(&Path, bool) -> io::Result<File>,
    Flush: Fn(&File) -> io::Result<()>,
    Ready: Fn(&Path),
    Put: Fn(&Path, &Path) -> io::Result<()>,
{
    let Way {
        make,
        flush,
        ready,
        put,
    } = way;
    let temporary = temporary_of(path)?;
    // Whether the disk had a copy before: the file, or what an earlier call
    // that failed halfway left of it. Then one stays when `put` fails, too;
    // of a new file nothing does.
    let is_there = path.exists();
    // Without going where a link leads that somebody put there.
    let had_copy = is_there || temporary.symlink_metadata().is_ok();
    let mut file = make(&temporary, is_there)?;
    let written = contents.write_out(&mut file).and_then(|()| flush(&file));
    drop(file);
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
        return written;
    }
    ready(&temporary);
    if !contents.is_wanted() {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::other("the file is another one by now"));
    }
    let Err(error) = put(&temporary, path) else {
        return Ok(());
    };
    if Torn::of(&error).is_some() {
        return Err(error);
    }
    if matches!(path.try_exists(), Ok(false)) && put(&temporary, path).is_ok() {
        return Ok(());
    }
    if path.exists() || !had_copy {
        let _ = fs::remove_file(&temporary);
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::{
        Guarded, RenameReplace, ReplaceFile as _, Torn, Way, WriteOut, make_temporary,
        replace_through_temporary, temporary_of, write_in_place,
    };
    use crate::testing::Place;
    use std::cell::Cell;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    /// Replaces the file at `path` with what these do.
    fn replace(
        path: &Path,
        contents: &dyn WriteOut,
        make: impl Fn(&Path, bool) -> io::Result<File>,
        flush: impl Fn(&File) -> io::Result<()>,
        put: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let ready = |_: &Path| ();
        let way = Way {
            make,
            flush,
            ready,
            put,
        };
        replace_through_temporary(path, contents, &way)
    }

    #[test]
    fn a_replace_that_fails_halfway_leaves_a_copy_on_the_disk() {
        let place = Place::new("halfway");
        let path = place.join("a.txt");
        // The next tries that fail, and whether the old file goes with them,
        // as with the errors 1176 and 1177 of ReplaceFileW.
        let (failures, takes_the_old) = (Cell::new(0), Cell::new(true));
        let put = |temporary: &Path, path: &Path| {
            if failures.get() == 0 {
                return std::fs::rename(temporary, path);
            }
            failures.set(failures.get() - 1);
            if takes_the_old.get() {
                let _ = std::fs::remove_file(path);
            }
            Err(std::io::Error::other("halfway"))
        };
        let write = |text: &str, count: usize| {
            failures.set(count);
            let flush = std::fs::File::sync_all;
            replace(&path, &text, make_temporary, flush, put).is_ok()
        };
        let files = || -> Vec<(bool, String)> {
            let entries = std::fs::read_dir(&*place).expect("listable");
            let entries = entries.map(|entry| entry.expect("an entry").path());
            entries
                .map(|entry| (entry == path, std::fs::read_to_string(entry).expect("text")))
                .collect()
        };
        let is = |at_its_place: bool, text: &str| vec![(at_its_place, text.to_owned())];
        // Of a new file nothing is left where it cannot have its name.
        assert!(!write("one", 2));
        assert_eq!(files(), []);
        assert!(write("one", 1));
        assert_eq!(files(), is(true, "one"));
        // The old file has gone: the new one takes the free place.
        assert!(write("two", 1));
        assert_eq!(files(), is(true, "two"));
        // Where that fails too, the text stays beside it, as after a second
        // save that fails.
        for text in ["three", "four"] {
            assert!(!write(text, 2));
            assert_eq!(files(), is(false, text));
        }
        assert!(write("five", 0));
        assert_eq!(files(), is(true, "five"));
        // The old file is still there: the temporary one goes.
        takes_the_old.set(false);
        assert!(!write("six", 2));
        assert_eq!(files(), is(true, "five"));
    }

    /// After a power failure there is the old file or the new one, so the contents
    /// reach the disk before they take the place.
    #[test]
    fn a_save_is_flushed_before_it_takes_its_place() {
        let place = Place::new("flushed");
        let path = place.join("a.txt");
        place.write("a.txt", "old");
        let content = |path: &Path| std::fs::read_to_string(path).expect("readable");
        let flushed = Cell::new(false);
        let flush = |file: &std::fs::File| {
            assert_eq!(file.metadata()?.len(), 4, "all of it is written");
            flushed.set(true);
            Ok(())
        };
        let put = |temporary: &Path, path: &Path| {
            assert!(flushed.get());
            assert_eq!(content(path), "old");
            std::fs::rename(temporary, path)
        };
        replace(&path, &"text", make_temporary, flush, put).expect("it is saved");
        assert_eq!(content(&path), "text");
        // What does not reach the disk leaves the file as it was, and nothing
        // beside it.
        let fails = |_: &std::fs::File| Err(std::io::Error::other("no space"));
        assert!(replace(&path, &"more", make_temporary, fails, put).is_err());
        assert_eq!(content(&path), "text");
        assert_eq!(std::fs::read_dir(&*place).expect("listable").count(), 1);
    }

    /// A virus scanner can take its time with the temporary file, and another program can
    /// write the other one meanwhile.
    #[test]
    fn contents_that_are_no_longer_wanted_leave_the_file_alone() {
        let place = Place::new("wanted");
        let path = place.join("a.txt");
        place.write("a.txt", "old");
        let content = || std::fs::read_to_string(&path).expect("readable");
        let fits = || content() == "old";
        let guarded = Guarded::new(&"mine", &fits);
        let way = Way {
            make: make_temporary,
            flush: File::sync_all,
            ready: |temporary: &Path| {
                assert_eq!(std::fs::read(temporary).expect("closed"), b"mine");
                place.write("a.txt", "theirs");
            },
            put: |temporary: &Path, path: &Path| std::fs::rename(temporary, path),
        };
        assert!(replace_through_temporary(&path, &guarded, &way).is_err());
        assert!(guarded.was_refused());
        assert_eq!(content(), "theirs");
        assert_eq!(std::fs::read_dir(&*place).expect("listable").count(), 1);
    }

    /// Where a file is written itself and that breaks off, its old text comes back. Where
    /// that does not go either, the new one stays in the other file, and the error says so.
    #[test]
    fn a_write_in_place_that_breaks_off_leaves_one_of_the_two_texts() {
        let place = Place::new("in-place");
        let path = place.join("a.txt");
        let open = |path: &Path| File::options().read(true).write(true).open(path);
        let content = || std::fs::read_to_string(&path).expect("readable");
        for (old, new) in [("short", "a longer one"), ("a longer one", "short")] {
            place.write("a.txt", old);
            place.write("new.txt", new);
            let from = place.join("new.txt");
            // The disk takes nothing the first time.
            let tries = Cell::new(0);
            let flush = |_: &File| {
                tries.set(tries.get() + 1);
                if tries.get() == 1 {
                    return Err(io::Error::other("no space"));
                }
                Ok(())
            };
            let failed = write_in_place(&from, &path, open, flush).expect_err("no space");
            assert!(Torn::of(&failed).is_none());
            assert_eq!(content(), old);
            // It takes nothing at all.
            let flush = |_: &File| Err(io::Error::other("no space"));
            let failed = write_in_place(&from, &path, open, flush).expect_err("no space");
            assert_eq!(Torn::of(&failed).expect("torn").whole, from);
            // Then what was to replace it stays, too.
            let put = |temporary: &Path, path: &Path| write_in_place(temporary, path, open, flush);
            let failed = replace(&path, &new, make_temporary, File::sync_all, put);
            let failed = failed.expect_err("no space");
            let whole = &Torn::of(&failed).expect("torn").whole;
            assert_eq!(std::fs::read_to_string(whole).expect("kept"), new);
            std::fs::remove_file(whole).expect("removed");
            // And without a fault it is written.
            write_in_place(&from, &path, open, File::sync_all).expect("written");
            assert_eq!(content(), new);
        }
    }

    /// Somebody else can have seen the name of the temporary file at an earlier save, and
    /// put another one there, or a link to one outside of the folder.
    #[test]
    fn what_lies_in_the_place_of_the_temporary_file_is_not_written_to() {
        type Link = fn(&Path, &Path) -> std::io::Result<()>;
        let place = Place::new("planted");
        place.write("work/a.txt", "old");
        place.write("home/rc", "mine");
        let (path, other) = (place.join("work/a.txt"), place.join("home/rc"));
        let planted = temporary_of(&path).expect("a name");
        let links: [(&str, Link); 2] = [
            ("hard", |other, planted| std::fs::hard_link(other, planted)),
            ("symbolic", |other, planted| {
                #[cfg(windows)]
                return std::os::windows::fs::symlink_file(other, planted);
                #[cfg(unix)]
                std::os::unix::fs::symlink(other, planted)
            }),
        ];
        for (kind, link) in links {
            // Windows lets only some make a symbolic one.
            if link(&other, &planted).is_err() {
                assert_ne!(kind, "hard");
                continue;
            }
            RenameReplace
                .replace_file(&path, &kind)
                .expect("it is saved");
            let content = |path: &Path| std::fs::read_to_string(path).expect("readable");
            assert_eq!(
                (content(&path), content(&other)),
                (kind.to_owned(), "mine".to_owned())
            );
            let is_link = path.symlink_metadata().expect("a file").is_symlink();
            assert!(!is_link && planted.symlink_metadata().is_err(), "{kind}");
        }
    }

    /// The names of files are as long as a system lets them be, and the temporary file lies
    /// beside each.
    #[test]
    fn the_temporary_file_has_a_name_that_nobody_foresees() {
        let place = Place::new("temporary-name");
        let name = |path: &Path| {
            let temporary = temporary_of(path).expect("a name");
            assert_eq!(temporary.parent(), path.parent());
            let name = temporary.file_name().expect("a name").to_string_lossy();
            name.into_owned()
        };
        let (a, b) = (place.join("a.txt"), place.join("b.txt"));
        let own = name(&a);
        assert_eq!(own, name(&a));
        let mark = { own.strip_prefix(".a.txt.bracefly-") }
            .and_then(|rest| rest.strip_suffix(".tmp"))
            .expect("the name of its file, and what nobody foresees");
        assert_eq!(mark.len(), 16);
        assert!(!name(&b).contains(mark));
        let long = place.join(format!("{}.txt", "ä".repeat(120)));
        assert!(name(&long).len() < 200);
        std::fs::write(&long, "old").expect("a file");
        { RenameReplace.replace_file(&long, &"new") }.expect("it is saved");
        assert_eq!(std::fs::read_to_string(&long).expect("the file"), "new");
    }

    #[test]
    fn the_temporary_file_is_private_where_a_file_is_replaced() {
        let place = Place::new("private-for");
        let path = place.join("a.txt");
        for is_there in [false, true] {
            let make = |path: &Path, is_private: bool| {
                assert_eq!(is_private, is_there);
                make_temporary(path, is_private)
            };
            let put = |from: &Path, to: &Path| std::fs::rename(from, to);
            replace(&path, &"text", make, |_| Ok(()), put).expect("it is saved");
        }
    }

    /// The file that is replaced can have narrower rights than its folder gives.
    #[test]
    fn nobody_else_reads_the_temporary_file_of_one_that_is_there() {
        let place = Place::new("private");
        let path = place.join("a.tmp");
        let file = make_temporary(&path, true).expect("a file");
        #[cfg(windows)]
        assert!(
            std::fs::File::open(&path).is_err(),
            "it is open for one alone"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = file.metadata().expect("a file").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        drop(file);
        // A new file has the usual rights.
        drop(make_temporary(&path, false).expect("a file"));
        assert!(std::fs::File::open(&path).is_ok());
    }
}
