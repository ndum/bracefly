//! Replacing a file in one step with `ReplaceFileW`.

use std::fs::File;
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::FromRawHandle as _;
use std::path::Path;

use bracefly_core::file::{
    Way, WriteOut, alone, make_temporary, replace_through_temporary, write_in_place,
};

use crate::size;
use crate::wide;
use crate::win32::{
    CREATE_NEW, ConvertStringSecurityDescriptorToSecurityDescriptorW, CreateFileW,
    ERROR_ACCESS_DENIED, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_NONE,
    GENERIC_WRITE, HLOCAL, LocalFree, MOVE_FILE_FLAGS, MOVEFILE_WRITE_THROUGH, MoveFileExW, PCWSTR,
    PSECURITY_DESCRIPTOR, REPLACE_FILE_FLAGS, ReplaceFileW, SDDL_REVISION_1, SECURITY_ATTRIBUTES,
    w,
};

/// Lets `make` make something with these attributes, which nobody but its owner can open:
/// a file without the rights that its folder gives, or a pipe.
///
/// # Errors
///
/// If Windows does not know such rights.
pub(crate) fn for_owner_alone<T>(make: impl FnOnce(&SECURITY_ATTRIBUTES) -> T) -> io::Result<T> {
    let mut rights = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the text ends with a zero.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;OW)"),
            SDDL_REVISION_1,
            &raw mut rights,
            None,
        )?;
    }
    let made = make(&SECURITY_ATTRIBUTES {
        nLength: size::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: rights.0,
        bInheritHandle: false.into(),
    });
    // SAFETY: the description is used no more, and the call above made it.
    unsafe { LocalFree(Some(HLOCAL(rights.0))) };
    Ok(made)
}

/// Makes the temporary file at `path`. One that `is_private` can be opened by its owner
/// alone, until `ReplaceFileW` gives it the rights of the file whose place it takes.
fn make(path: &Path, is_private: bool) -> io::Result<File> {
    if !is_private {
        return make_temporary(path, false);
    }
    let name = wide(path);
    let made = alone(path, || {
        // SAFETY: the name ends with a zero and lives for the call; the handle belongs to
        // the file alone.
        let file = for_owner_alone(|attributes| unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                Some(&raw const *attributes),
                CREATE_NEW,
                // A link that somebody put there is something as well. Without this a
                // link to a file that is not there yet would have that made.
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        });
        let file = file.and_then(|file| file)?;
        // SAFETY: a new handle that nobody else has.
        Ok(unsafe { File::from_raw_handle(file.0) })
    });
    // Not every drive knows such rights.
    made.or_else(|_| make_temporary(path, true))
}

/// Opens the file at `path` to be read and written. A link that somebody put there meanwhile
/// is neither followed nor written to.
fn open_itself(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    let file = options.open(path)?;
    if file.metadata()?.is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

/// Gives the entry at `from` the name `to`, unless one has it already: the editor looks for
/// that before, but another program can make one in the same moment.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both paths are null-terminated UTF-16 strings that live for the call.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS::default(),
        )
    }
}

/// Writes `contents` to a temporary file and lets it replace `path`: through
/// `ReplaceFileW` when the file exists, which keeps its creation time,
/// attributes and security, and through `MoveFileExW` when it is new or when
/// `ReplaceFileW` failed after the old file had gone. Where the user may write
/// the file but not hand its rights to another one, as on some shared drives,
/// it is written in its place.
pub(crate) fn replace_file(path: &Path, contents: &dyn WriteOut) -> io::Result<()> {
    let ready = |temporary: &Path| {
        if path.exists() {
            // Windows lets a virus scanner look through a new file when it is
            // opened for the first time. ReplaceFileW would wait for that
            // with the old file in its hands, which most programs cannot open
            // then: 0.15 s for 1 MB, 0.6 s from 20 MB on.
            drop(File::open(temporary));
        }
    };
    let put = |temporary: &Path, path: &Path| {
        let (target, source) = (wide(path), wide(temporary));
        let is_there = path.exists();
        // SAFETY: both paths are null-terminated UTF-16 strings that live
        // for the calls.
        let done = unsafe {
            if is_there {
                // Without the flag that lets the file go on with other rights than
                // it had, and nobody the wiser.
                ReplaceFileW(
                    PCWSTR(target.as_ptr()),
                    PCWSTR(source.as_ptr()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS::default(),
                    None,
                    None,
                )
            } else {
                MoveFileExW(
                    PCWSTR(source.as_ptr()),
                    PCWSTR(target.as_ptr()),
                    MOVEFILE_WRITE_THROUGH,
                )
            }
        };
        match done {
            Err(error) if is_there && ERROR_ACCESS_DENIED.is(&error) => {
                write_in_place(temporary, path, open_itself, File::sync_all)?;
                let _ = std::fs::remove_file(temporary);
                Ok(())
            }
            done => done,
        }
    };
    let way = Way {
        make,
        flush: File::sync_all,
        ready,
        put,
    };
    replace_through_temporary(path, contents, &way)
}

#[cfg(test)]
mod tests {
    use super::{make, open_itself, rename, replace_file, wide};
    use bracefly_core::system_error::SystemError;
    use std::fs;
    use std::io::Write as _;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use crate::win32::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, DACL_SECURITY_INFORMATION, HLOCAL,
        LocalFree, PCWSTR, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        SDDL_REVISION_1, SetFileSecurityW,
    };

    /// A folder of the test called `name`, which goes with this.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("bracefly-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        /// Changes the rights of `path` as `icacls` takes them.
        fn give(path: &Path, rights: &[&str]) {
            let done = Command::new("icacls").arg(path).args(rights).output();
            let done = done.expect("a part of Windows");
            assert!(
                done.status.success(),
                "{}",
                String::from_utf8_lossy(&done.stdout)
            );
        }

        /// Gives `path` the `rights`, written as Windows does for programs, and leaves no
        /// other ones. On some computers a new folder has some for administrators that it
        /// does not have from its own folder.
        fn set(path: &Path, rights: &str) {
            let (path, rights) = (wide(path), wide(rights));
            let mut made = PSECURITY_DESCRIPTOR::default();
            let part = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
            // SAFETY: both texts end with a zero, and what Windows made of the second one is
            // freed after its last use.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(rights.as_ptr()),
                    SDDL_REVISION_1,
                    &raw mut made,
                    None,
                )
                .expect("rights");
                let done = SetFileSecurityW(PCWSTR(path.as_ptr()), part, made);
                LocalFree(Some(HLOCAL(made.0)));
                done.expect("they are changed");
            }
        }

        /// The rights of the file at `path`, as Windows writes them for programs, and each
        /// of them once. Whether the system handed them on by itself makes no difference:
        /// on some computers a file has the same ones twice after it was renamed.
        fn rights(&self, path: &Path) -> String {
            let list = self.0.join("rights");
            let done = Command::new("icacls")
                .arg(path)
                .arg("/save")
                .arg(&list)
                .output();
            assert!(done.expect("a part of Windows").status.success());
            let bytes = fs::read(&list).expect("a list");
            fs::remove_file(&list).expect("it goes");
            let units: Vec<u16> = { bytes.as_chunks::<2>().0.iter() }
                .map(|two| u16::from_le_bytes(*two))
                .collect();
            let text = String::from_utf16_lossy(&units);
            let text = text.lines().nth(1).expect("the rights");
            let (kind, text) = text.split_once('(').expect("some rights");
            let mut each: Vec<String> = Vec::new();
            for right in text.trim_end_matches(')').split(")(") {
                let right = right.replacen(";ID;", ";;", 1);
                if !each.contains(&right) {
                    each.push(right);
                }
            }
            // Whether it takes none from its folder.
            let kind = if kind.contains('P') { "D:P" } else { "D:" };
            format!("{kind}({})", each.join(")("))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_name_takes_no_place_of_another_file() {
        let folder = Folder::new("rename");
        let [a, b, large, inner] =
            ["a.txt", "b.txt", "A.TXT", "inner"].map(|name| folder.0.join(name));
        fs::write(&a, "a").expect("a file");
        fs::write(&b, "b").expect("a file");
        let error = rename(&a, &b).expect_err("it is taken");
        assert_eq!(SystemError::from(error), SystemError::Exists);
        assert_eq!(fs::read_to_string(&b).expect("the file"), "b");
        // The same name in other letters is that of the entry itself.
        rename(&a, &large).expect("renamed");
        let names = fs::read_dir(&folder.0).expect("the folder").flatten();
        let mut names: Vec<_> = names.map(|entry| entry.file_name()).collect();
        names.sort();
        assert_eq!(names, ["A.TXT", "b.txt"]);
        fs::create_dir(&inner).expect("a folder");
        rename(&inner, &folder.0.join("other")).expect("renamed");
        assert!(folder.0.join("other").is_dir() && !inner.exists());
    }

    /// Somebody else can put a link into the folder where the temporary file goes, or into the
    /// place of the file, also one to a file that is not there yet.
    #[test]
    fn a_link_in_the_way_is_not_followed() {
        let folder = Folder::new("in-the-way");
        let [temporary, path, away] =
            ["a.tmp", "a.txt", "away.txt"].map(|name| folder.0.join(name));
        for (is_private, is_there) in [(true, false), (true, true), (false, false), (false, true)] {
            if is_there {
                fs::write(&away, "mine").expect("a file");
            }
            if std::os::windows::fs::symlink_file(&away, &temporary).is_err() {
                return;
            }
            let mut file = make(&temporary, is_private).expect("a file");
            file.write_all(b"text").expect("written");
            drop(file);
            let kind = fs::symlink_metadata(&temporary)
                .expect("a file")
                .file_type();
            assert!(kind.is_file(), "{is_private} {is_there}");
            let other = fs::read_to_string(&away).ok();
            assert_eq!(other.as_deref(), is_there.then_some("mine"));
            fs::remove_file(&temporary).expect("it goes");
            let _ = fs::remove_file(&away);
        }
        fs::write(&away, "mine").expect("a file");
        std::os::windows::fs::symlink_file(&away, &path).expect("a link");
        assert!(open_itself(&path).is_err());
        assert_eq!(fs::read_to_string(&away).expect("the file"), "mine");
        assert!(open_itself(&away).is_ok());
    }

    /// Those of its folder as well as rights of its own.
    #[test]
    fn a_file_keeps_its_rights() {
        let folder = Folder::new("rights");
        let path = folder.0.join("a.txt");
        replace_file(&path, &"one").expect("a new file");
        let usual = folder.rights(&path);
        let other = folder.0.join("b.txt");
        fs::write(&other, "one").expect("a file");
        assert_eq!(usual, folder.rights(&other), "it has those of the folder");
        replace_file(&path, &"two").expect("it is saved");
        assert_eq!(folder.rights(&path), usual);
        // Everybody may read the folder, and nobody but the user the file.
        Folder::give(&folder.0, &["/grant", "*S-1-1-0:(OI)(CI)R"]);
        Folder::set(&path, "D:P(A;;FA;;;OW)");
        let narrow = folder.rights(&path);
        assert!(!narrow.contains("WD") && narrow != usual, "{narrow}");
        // Neither does the temporary file have more.
        let temporary = folder.0.join("a.tmp");
        drop(make(&temporary, true).expect("a file"));
        assert_eq!(folder.rights(&temporary), narrow);
        replace_file(&path, &"three").expect("it is saved");
        assert_eq!(folder.rights(&path), narrow);
        assert_eq!(fs::read_to_string(&path).expect("the file"), "three");
    }

    /// By this mark Windows asks before it runs something that came from elsewhere.
    #[test]
    fn a_file_keeps_the_mark_of_a_download() {
        let folder = Folder::new("mark");
        let path = folder.0.join("a.ps1");
        let mark = folder.0.join("a.ps1:Zone.Identifier");
        let zone = "[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(&path, "one").expect("a file");
        fs::write(&mark, zone).expect("a stream beside its text");
        replace_file(&path, &"two").expect("it is saved");
        assert_eq!(fs::read_to_string(&path).expect("the file"), "two");
        assert_eq!(fs::read_to_string(&mark).expect("the mark"), zone);
    }

    /// Some shared drives let nobody change the rights of a file, not even its owner.
    #[test]
    fn a_file_keeps_its_rights_where_nobody_may_change_them() {
        let folder = Folder::new("shared");
        let inner = folder.0.join("inner");
        fs::create_dir_all(&inner).expect("a folder");
        let path = inner.join("a.txt");
        fs::write(&path, "one").expect("a file");
        // Its owner may read, write and delete it.
        Folder::set(&path, "D:P(A;;0x1301bf;;;OW)");
        let others = ["/grant", "*S-1-1-0:(OI)(CI)R", "*S-1-3-4:(OI)(CI)(M)"];
        Folder::give(&inner, &others);
        let before = folder.rights(&path);
        replace_file(&path, &"two").expect("it is saved");
        assert_eq!(fs::read_to_string(&path).expect("the file"), "two");
        assert_eq!(folder.rights(&path), before);
        assert_eq!(fs::read_dir(&inner).expect("the folder").count(), 1);
    }

    /// A file that is replaced goes, which its rights can forbid to somebody who may
    /// write it.
    #[test]
    fn a_file_that_nobody_may_replace_is_written_in_its_place() {
        let folder = Folder::new("place");
        let inner = folder.0.join("inner");
        fs::create_dir_all(&inner).expect("a folder");
        let path = inner.join("a.txt");
        fs::write(&path, "a longer text").expect("a file");
        // Another name of the same file, which another file in its place would not have.
        let twin = folder.0.join("twin.txt");
        fs::hard_link(&path, &twin).expect("a second name");
        // Its owner may read and write it.
        Folder::set(&path, "D:P(A;;0x16019f;;;OW)");
        // Files can be made in the folder, and only the ones that one made deleted.
        Folder::set(&inner, "D:P(A;;0x1601bf;;;OW)");
        let saved = ["short", "one that is much longer"].map(|text| {
            let saved = replace_file(&path, &text);
            let there = [&path, &twin].map(|path| fs::read_to_string(path).ok());
            let is_there = there.iter().all(|there| there.as_deref() == Some(text));
            (saved.map_err(SystemError::from), is_there)
        });
        let files = fs::read_dir(&inner).expect("the folder").count();
        for path in [&inner, &path] {
            Folder::set(path, "D:P(A;;FA;;;OW)");
        }
        assert_eq!(saved, [(Ok(()), true), (Ok(()), true)]);
        assert_eq!(files, 1);
    }

    #[test]
    fn a_file_that_another_program_has_open_stays_and_the_error_says_why() {
        let name = format!("bracefly-replace-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("a.txt");
        for text in ["one", "two"] {
            replace_file(&path, &text).expect("nobody has it open");
            assert_eq!(fs::read_to_string(&path).expect("the file"), text);
        }
        // Nobody else may do anything with it, only read it, or only read and
        // write it: a file that is replaced is deleted.
        for share in [0, 1, 3] {
            let mut open = fs::OpenOptions::new();
            let open = open.read(true).share_mode(share).open(&path);
            let open = open.expect("the file opens");
            let error = replace_file(&path, &"three").expect_err("it is in use");
            assert_eq!(SystemError::from(&error), SystemError::InUse, "{share}");
            drop(open);
            assert_eq!(fs::read_to_string(&path).expect("the file"), "two");
            let files = fs::read_dir(&folder).expect("the folder").count();
            assert_eq!(files, 1, "no file is left behind");
        }
        let error = replace_file(Path::new(".."), &"").expect_err("no file");
        assert_eq!(SystemError::from(&error), SystemError::InvalidName);
        let error = replace_file(&folder.join("no").join("a.txt"), &"").expect_err("no folder");
        assert_eq!(SystemError::from(&error), SystemError::Missing);
        fs::remove_dir_all(&folder).expect("the folder goes");
    }
}
