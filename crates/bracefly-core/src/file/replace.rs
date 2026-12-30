//! The safe save: what a file is to hold goes to a temporary file, which then
//! takes the place of the file in one step.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// What a file is to hold, which writes itself out: that of a large text goes
/// to the disk block by block, without a copy of the whole in memory.
pub trait WriteOut {
    /// Writes all of it to `to`.
    ///
    /// # Errors
    ///
    /// As `to`.
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()>;
}

/// Bytes, as they are.
impl<T: AsRef<[u8]>> WriteOut for T {
    fn write_out(&self, to: &mut dyn Write) -> io::Result<()> {
        to.write_all(self.as_ref())
    }
}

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
        replace_through_temporary(path, contents, make_temporary, File::sync_all, put)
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

/// Writes `contents` to a temporary file in the folder of `path`, which `make`
/// makes as [`make_temporary`] does, lets `flush` bring it to the disk before
/// what follows, and `put` give it the place of `path`, where a file lies or
/// not: the safe save of every system.
///
/// After a failure the file at `path` has its old content, and the temporary
/// file goes. But a system can fail halfway, when the old file has gone
/// already, as `ReplaceFileW` does with its errors 1176 and 1177. Then the
/// temporary file holds the only copy on the disk: it takes the free place,
/// and where that fails too, it stays.
///
/// # Errors
///
/// If the temporary file cannot be written or `put` fails.
pub fn replace_through_temporary(
    path: &Path,
    contents: &dyn WriteOut,
    make: impl Fn(&Path, bool) -> io::Result<File>,
    flush: impl Fn(&File) -> io::Result<()>,
    put: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let name = path.file_name().ok_or(ErrorKind::InvalidFilename)?;
    let mut temporary_name = std::ffi::OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(".bracefly-{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);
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
    let Err(error) = put(&temporary, path) else {
        return Ok(());
    };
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
    use super::{RenameReplace, ReplaceFile as _, make_temporary, replace_through_temporary};
    use crate::testing::Place;
    use std::cell::Cell;
    use std::path::Path;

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
            replace_through_temporary(&path, &text, make_temporary, flush, put).is_ok()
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
        replace_through_temporary(&path, &"text", make_temporary, flush, put).expect("it is saved");
        assert_eq!(content(&path), "text");
        // What does not reach the disk leaves the file as it was, and nothing
        // beside it.
        let fails = |_: &std::fs::File| Err(std::io::Error::other("no space"));
        assert!(replace_through_temporary(&path, &"more", make_temporary, fails, put).is_err());
        assert_eq!(content(&path), "text");
        assert_eq!(std::fs::read_dir(&*place).expect("listable").count(), 1);
    }

    /// Somebody else can foretell the name of the temporary file and put another one
    /// there, or a link to one outside of the folder.
    #[test]
    fn what_lies_in_the_place_of_the_temporary_file_is_not_written_to() {
        let place = Place::new("planted");
        place.write("work/a.txt", "old");
        place.write("home/rc", "mine");
        let (path, other) = (place.join("work/a.txt"), place.join("home/rc"));
        let planted = place.join(format!("work/.a.txt.bracefly-{}.tmp", std::process::id()));
        type Link = fn(&Path, &Path) -> std::io::Result<()>;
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
            replace_through_temporary(&path, &"text", make, |_| Ok(()), put).expect("it is saved");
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
