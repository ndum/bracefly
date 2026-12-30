//! Replacing a file in one step with the file manager, and what else has to do
//! with files.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use bracefly_core::file::{ReplaceFile, WriteOut, make_temporary, replace_through_temporary};
use objc2::rc::Retained;
use objc2_foundation::{
    NSCocoaErrorDomain, NSError, NSFileLockingError, NSFileManager,
    NSFileManagerItemReplacementOptions, NSFileNoSuchFileError, NSFileReadInvalidFileNameError,
    NSFileReadNoPermissionError, NSFileReadNoSuchFileError, NSFileWriteFileExistsError,
    NSFileWriteInvalidFileNameError, NSFileWriteNoPermissionError, NSFileWriteOutOfSpaceError,
    NSFileWriteVolumeReadOnlyError, NSString, NSURL,
};

/// The replace of macOS, which threads may use as well.
pub(crate) struct MacReplace;

impl ReplaceFile for MacReplace {
    /// Writes `contents` to a temporary file and lets it replace `path`:
    /// through the file manager's `replaceItemAtURL` when the file exists,
    /// which keeps its creation date, permissions and Finder information, and
    /// through a rename when it is new. Where the user may write the file but not
    /// take it away, as on some shared drives, it is written in its place.
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
        replace_through_temporary(path, contents, make_temporary, flush, |temporary, path| {
            if path.exists() && !may_go(path) {
                write_in_place(temporary, path)?;
                let _ = fs::remove_file(temporary);
                Ok(())
            } else if path.exists() {
                keep_mark_of_download(path, temporary);
                NSFileManager::defaultManager()
                    .replaceItemAtURL_withItemAtURL_backupItemName_options_resultingItemURL_error(
                        &file_url(path),
                        &file_url(temporary),
                        None,
                        NSFileManagerItemReplacementOptions::empty(),
                        None,
                    )
                    .map_err(|error| io_error(&error))
            } else {
                fs::rename(temporary, path)
            }
        })
    }
}

/// Whether the user may take the file at `path` away, which is what gives its place to
/// another one: rights of its own can forbid that and still let its contents change, and
/// so does a folder like that of the system for all users with the files of others.
fn may_go(path: &Path) -> bool {
    /// `_DELETE_OK` of `sys/unistd.h`. The file manager has a question of its own for
    /// this, which does not look at the rights of the file.
    const DELETE: c_int = 1 << 12;
    unsafe extern "C" {
        fn access(path: *const c_char, mode: c_int) -> c_int;
    }
    CString::new(path.as_os_str().as_bytes()).is_ok_and(|path| {
        // SAFETY: the path ends in a zero and lives for the call.
        unsafe { access(path.as_ptr(), DELETE) == 0 }
    })
}

/// Writes what is in `from` into the file at `path` itself, which keeps its rights. That
/// is not one step. So the file gets its new length first: some full disks say so while
/// the old text is still whole.
fn write_in_place(from: &Path, path: &Path) -> io::Result<()> {
    /// `O_NOFOLLOW` of `sys/fcntl.h`.
    const NOT_A_LINK: c_int = 0x100;
    let mut from = File::open(from)?;
    let mut options = File::options();
    // A link that somebody put there meanwhile is not followed.
    options.write(true).custom_flags(NOT_A_LINK);
    let mut to = options.open(path)?;
    let length = from.metadata()?.len();
    if to.metadata()?.len() < length {
        to.set_len(length)?;
    }
    io::copy(&mut from, &mut to)?;
    to.set_len(length)?;
    flush(&to)
}

/// Gives the file at `to` the mark of a download that the one at `from` has, by which
/// macOS asks before it runs what came from elsewhere. The file manager takes that for a
/// part of the old contents and leaves it out. Without a mark, or on a drive that knows
/// none, nothing happens.
fn keep_mark_of_download(from: &Path, to: &Path) {
    const MARK: &CStr = c"com.apple.quarantine";
    unsafe extern "C" {
        fn getxattr(
            path: *const c_char,
            name: *const c_char,
            value: *mut c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> isize;
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }
    let [Ok(from), Ok(to)] = [from, to].map(|path| CString::new(path.as_os_str().as_bytes()))
    else {
        return;
    };
    let mut value = [0_u8; 1024];
    let (start, size) = (value.as_mut_ptr().cast::<c_void>(), value.len());
    // SAFETY: the paths and the name end in a zero and live for the calls, which use the
    // value within its size.
    unsafe {
        let size = getxattr(from.as_ptr(), MARK.as_ptr(), start, size, 0, 0);
        if let Ok(size) = usize::try_from(size) {
            setxattr(to.as_ptr(), MARK.as_ptr(), start, size, 0, 0);
        }
    }
}

/// Brings what was written to `file` to the disk before anything that is
/// written later, such as the replace: whatever cuts a save off, the old file
/// or the new one is there and never a part of one. To have the drive empty its
/// cache, as `File::sync_all` does on macOS, takes twenty times as long and
/// promises no more, because the replace stays in that cache.
fn flush(file: &File) -> io::Result<()> {
    /// `F_BARRIERFSYNC` and `F_FULLFSYNC` of `sys/fcntl.h`.
    const BARRIER: c_int = 85;
    const WHOLE_CACHE: c_int = 51;
    unsafe extern "C" {
        fn fcntl(file: c_int, command: c_int, ...) -> c_int;
        fn fsync(file: c_int) -> c_int;
    }
    let file = file.as_raw_fd();
    // SAFETY: the file is open, and neither command takes a value. A file
    // system that does not know the one, such as that of a server, may know
    // the next.
    let is_done = unsafe {
        fcntl(file, BARRIER) != -1 || fcntl(file, WHOLE_CACHE) != -1 || fsync(file) != -1
    };
    if is_done {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Gives the entry at `from` the name `to`, or fails when something has it.
pub(crate) fn rename_alone(from: &Path, to: &Path) -> io::Result<()> {
    /// `RENAME_EXCL`, and `ENOTSUP` of a drive that does not know it.
    const ALONE: c_uint = 4;
    const UNKNOWN: i32 = 45;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let [own, other] = [from, to].map(|path| CString::new(path.as_os_str().as_bytes()));
    let (own, other) = (own?, other?);
    // SAFETY: both paths end in a zero and live for the call.
    if unsafe { renamex_np(own.as_ptr(), other.as_ptr(), ALONE) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(UNKNOWN) {
        return fs::rename(from, to);
    }
    Err(error)
}

/// `error` of the file manager as Rust has those of the system, so that the
/// interface has words for the usual ones.
#[expect(non_upper_case_globals, reason = "the names of Foundation")]
pub(crate) fn io_error(error: &NSError) -> io::Error {
    // SAFETY: a constant of Foundation.
    let domain = unsafe { NSCocoaErrorDomain };
    let is_cocoa = error.domain().isEqualToString(domain);
    let kind = match error.code() {
        _ if !is_cocoa => None,
        NSFileNoSuchFileError | NSFileReadNoSuchFileError => Some(ErrorKind::NotFound),
        NSFileReadNoPermissionError | NSFileWriteNoPermissionError => {
            Some(ErrorKind::PermissionDenied)
        }
        NSFileReadInvalidFileNameError | NSFileWriteInvalidFileNameError => {
            Some(ErrorKind::InvalidFilename)
        }
        NSFileWriteFileExistsError => Some(ErrorKind::AlreadyExists),
        NSFileWriteOutOfSpaceError => Some(ErrorKind::StorageFull),
        NSFileWriteVolumeReadOnlyError => Some(ErrorKind::ReadOnlyFilesystem),
        NSFileLockingError => Some(ErrorKind::ResourceBusy),
        _ => None,
    };
    let words = || io::Error::other(error.localizedDescription().to_string());
    kind.map_or_else(words, io::Error::from)
}

/// The file URL of `path`.
pub(crate) fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::{MacReplace, rename_alone};
    use bracefly_core::file::ReplaceFile as _;
    use bracefly_core::system_error::SystemError;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    /// A folder of the test called `name`, which goes with this.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("bracefly-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        /// The names of what lies in it.
        fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.0).expect("the folder");
            let name = |entry: fs::DirEntry| entry.file_name().to_string_lossy().into_owned();
            entries
                .map(|entry| name(entry.expect("an entry")))
                .collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What `program` of the system says with these arguments and `path`.
    fn says(program: &str, arguments: &[&str], path: &Path) -> String {
        let done = Command::new(program).args(arguments).arg(path).output();
        let done = done.expect("a part of macOS");
        assert!(done.status.success(), "{program} {arguments:?}: {done:?}");
        String::from_utf8(done.stdout).expect("text")
    }

    /// A save keeps the birth of a file and who may do what with it.
    #[test]
    fn a_replaced_file_keeps_what_the_system_knows_of_it() {
        let folder = Folder::new("replace");
        let path = folder.0.join("a.txt");
        MacReplace.replace_file(&path, &"one").expect("a new file");
        let permissions = fs::Permissions::from_mode(0o640);
        fs::set_permissions(&path, permissions).expect("other permissions");
        let known = |path: &Path| {
            let data = fs::metadata(path).expect("the file");
            let born = data.created().expect("its birth");
            (born, data.permissions().mode() & 0o777)
        };
        let (born, mode) = known(&path);
        assert_eq!(mode, 0o640);
        MacReplace
            .replace_file(&path, &"two")
            .expect("another text");
        assert_eq!(fs::read_to_string(&path).expect("the file"), "two");
        let (kept, mode) = known(&path);
        assert_eq!(mode, 0o640);
        // The file manager hands the birth on as a floating number of seconds,
        // which rounds it to a tenth of a microsecond.
        let off = kept
            .duration_since(born)
            .unwrap_or_else(|early| early.duration());
        assert!(off < Duration::from_micros(1), "{off:?}");
        assert_eq!(folder.names(), ["a.txt"], "no file is left behind");
        let nowhere = folder.0.join("no").join("a.txt");
        let error = MacReplace.replace_file(&nowhere, &"");
        let error = error.expect_err("no folder");
        assert_eq!(SystemError::from(&error), SystemError::Missing);
    }

    /// The marks that others put on a file stay, and so does that of a download, by which
    /// macOS asks before it runs something.
    #[test]
    fn a_replaced_file_keeps_its_marks() {
        const DOWNLOAD: &str = "com.apple.quarantine";
        let folder = Folder::new("marks");
        let path = folder.0.join("a.sh");
        fs::write(&path, "one").expect("a file");
        let mark = |name: &str| says("/usr/bin/xattr", &["-p", name], &path);
        let marks = [(DOWNLOAD, "0083;5f000000;Safari;"), ("user.own", "value")];
        for (name, value) in marks {
            says("/usr/bin/xattr", &["-w", name, value], &path);
        }
        for text in ["two", "three"] {
            MacReplace.replace_file(&path, &text).expect("a new text");
            assert_eq!(fs::read_to_string(&path).expect("the file"), text);
            for (name, value) in marks {
                assert_eq!(mark(name).trim_end(), value, "{name}");
            }
        }
        // A new file has none.
        let other = folder.0.join("b.sh");
        MacReplace.replace_file(&other, &"one").expect("a file");
        let names = says("/usr/bin/xattr", &[], &other);
        assert!(!names.contains(DOWNLOAD), "{names}");
    }

    /// The file manager hands the rights of a file on to the one that takes its place
    /// before it finds that it cannot: that one could not go any more either.
    #[test]
    fn a_file_that_nobody_may_take_away_is_written_in_its_place() {
        let folder = Folder::new("in-place");
        let path = folder.0.join("a.txt");
        fs::write(&path, "one, and more").expect("a file");
        fs::hard_link(&path, folder.0.join("b.txt")).expect("another name");
        says("/bin/chmod", &["+a", "everyone deny delete"], &path);
        for text in ["two", "three, which is longer than both"] {
            MacReplace.replace_file(&path, &text).expect("a new text");
            // It is the same file.
            for name in ["a.txt", "b.txt"] {
                let read = fs::read_to_string(folder.0.join(name));
                assert_eq!(read.expect("the file"), text);
            }
            let mut names = folder.names();
            names.sort();
            assert_eq!(names, ["a.txt", "b.txt"], "no file is left behind");
        }
        let rights = says("/bin/ls", &["-le"], &path);
        assert!(rights.contains("everyone deny delete"), "{rights}");
        says("/bin/chmod", &["-N"], &path);
    }

    #[test]
    fn a_new_name_takes_no_place_of_another_entry() {
        let folder = Folder::new("rename");
        let [from, to] = ["a.txt", "b.txt"].map(|name| folder.0.join(name));
        fs::write(&from, "own").expect("a file");
        rename_alone(&from, &to).expect("the name is free");
        fs::write(&from, "another").expect("a file");
        let refused = rename_alone(&from, &to).expect_err("the name is taken");
        assert_eq!(SystemError::from(&refused), SystemError::Exists);
        let read = [&from, &to].map(|path| fs::read_to_string(path).expect("the file"));
        assert_eq!(read, ["another", "own"]);
    }
}
