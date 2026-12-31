//! What stands in the way of a file: why its text cannot be changed, the mark
//! of the system that protects it, and the one of a file that lies on a server
//! only.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::Path;

use crate::save::FileStamp;

/// Why the text of a file cannot be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// The file has the mark of the system that protects it from writing, which
    /// the user can have removed: the attribute on Windows, the owner's missing
    /// permission on macOS.
    Protected,
    /// The system does not let the editor write the file for another reason,
    /// such as the rights of the user or a disk that is read-only.
    Denied,
    /// Bytes of the file are no text in its encoding and would not come back,
    /// or all of it is none and only shows as one.
    Lossy,
    /// The file is not text, so there is nothing to show of it.
    NotText,
    /// The text belongs to no file but to the editor: About Bracefly.
    Own,
    /// The text of the file is not there yet, or could not be read.
    Unread,
}

impl Lock {
    /// Whether the system lets the editor write the file at `path`, which need
    /// not exist: the file is opened for writing, and closed again at once, so
    /// that no other program is kept from it.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let error = OpenOptions::new().write(true).open(path).err()?;
        if !matches!(
            error.kind(),
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
        ) {
            return None;
        }
        let protected = FileStamp::of(path).is_ok_and(|stamp| stamp.protected);
        Some(if protected {
            Self::Protected
        } else {
            Self::Denied
        })
    }

    /// Takes the mark that protects the file at `path` from it.
    ///
    /// # Errors
    ///
    /// If the system does not allow it.
    pub(crate) fn remove(path: &Path) -> io::Result<()> {
        let mut permissions = fs::metadata(path)?.permissions();
        allow_writing(&mut permissions);
        fs::set_permissions(path, permissions)
    }
}

/// Whether `permissions` have the mark of [`Lock::Protected`].
#[cfg(unix)]
pub(crate) fn is_protected(permissions: &fs::Permissions) -> bool {
    use std::os::unix::fs::PermissionsExt;
    permissions.mode() & 0o200 == 0
}

/// Whether `permissions` have the mark of [`Lock::Protected`].
#[cfg(not(unix))]
pub(crate) fn is_protected(permissions: &fs::Permissions) -> bool {
    permissions.readonly()
}

/// Whether the file that `metadata` describes lies only on a server, as those
/// do that OneDrive and iCloud keep online only: reading it would load it, and
/// opening it on Windows can.
#[cfg(windows)]
pub(crate) fn is_online_only(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    /// `FILE_ATTRIBUTE_OFFLINE`, `FILE_ATTRIBUTE_RECALL_ON_OPEN` and
    /// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`.
    const ELSEWHERE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    metadata.file_attributes() & ELSEWHERE != 0
}

/// Whether the file that `metadata` describes lies only on a server, as those
/// do that OneDrive and iCloud keep online only: reading it would load it.
#[cfg(target_os = "macos")]
pub(crate) fn is_online_only(metadata: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    /// `SF_DATALESS`.
    const DATALESS: u32 = 0x4000_0000;
    metadata.st_flags() & DATALESS != 0
}

/// No other system marks such files.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const fn is_online_only(_metadata: &fs::Metadata) -> bool {
    false
}

/// Lets the owner write a file with `permissions`, and nobody else.
#[cfg(unix)]
fn allow_writing(permissions: &mut fs::Permissions) {
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(permissions.mode() | 0o200);
}

/// Clears the attribute that protects a file with `permissions`.
#[cfg(not(unix))]
fn allow_writing(permissions: &mut fs::Permissions) {
    permissions.set_readonly(false);
}

#[cfg(test)]
mod tests {
    use super::Lock;
    use crate::file::{RenameReplace, TextFile, WriteError};
    use crate::testing::Place;
    use std::path::Path;

    /// Protects the file at `path` with the mark of the system, or not.
    fn protect(path: &Path, protected: bool) {
        let mut permissions = std::fs::metadata(path).expect("there").permissions();
        if protected {
            permissions.set_readonly(true);
            std::fs::set_permissions(path, permissions).expect("allowed");
        } else {
            Lock::remove(path).expect("allowed");
        }
    }

    #[test]
    fn a_protected_file_is_not_written_until_its_protection_is_removed() {
        let place = Place::new("protected");
        place.write("a.txt", "old");
        let path = place.join("a.txt");
        let content = || std::fs::read_to_string(&path).expect("readable");
        let new = TextFile::decode(b"new").expect("text");
        assert_eq!(Lock::of(&path), None);
        assert_eq!(content(), "old", "asking changes nothing");
        protect(&path, true);
        assert_eq!(Lock::of(&path), Some(Lock::Protected));
        let refused = Err(WriteError::Locked(Lock::Protected));
        assert_eq!(new.write(&path, &RenameReplace), refused);
        assert_eq!(content(), "old");
        protect(&path, false);
        assert_eq!(Lock::of(&path), None);
        assert_eq!(new.write(&path, &RenameReplace), Ok(()));
        assert_eq!(content(), "new");
        // A file that does not exist has nothing that protects it.
        assert_eq!(Lock::of(&place.join("b.txt")), None);
        assert!(!place.join("b.txt").exists());
        assert!(Lock::remove(&place.join("b.txt")).is_err());
    }

    /// An access list lets nobody write the file, while a replace of it
    /// would work, because that needs only the rights to the folder.
    #[cfg(windows)]
    #[test]
    fn a_file_that_its_access_list_protects_is_not_replaced_either() {
        let place = Place::new("denied");
        place.write("a.txt", "old");
        let path = place.join("a.txt");
        place.deny_writing("a.txt", true);
        assert_eq!(Lock::of(&path), Some(Lock::Denied));
        let new = TextFile::decode(b"new").expect("text");
        let refused = Err(WriteError::Locked(Lock::Denied));
        assert_eq!(new.write(&path, &RenameReplace), refused);
        assert_eq!(std::fs::read(&path).expect("readable"), b"old");
        place.deny_writing("a.txt", false);
        assert_eq!(new.write(&path, &RenameReplace), Ok(()));
        assert_eq!(std::fs::read(&path).expect("readable"), b"new");
    }

    /// That passes, so it is a failure of the write, which the user can try
    /// again.
    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_uses_alone_is_not_locked() {
        use crate::system_error::SystemError;
        use std::os::windows::fs::OpenOptionsExt;
        let place = Place::new("in-use");
        place.write("a.txt", "old");
        let path = place.join("a.txt");
        let user = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .expect("nobody else uses it");
        assert_eq!(Lock::of(&path), None);
        let new = TextFile::decode(b"new").expect("text");
        let failed = new.write(&path, &RenameReplace);
        // It cannot be replaced, and Windows says no more than that.
        assert_eq!(failed, Err(WriteError::System(SystemError::Denied)));
        drop(user);
        assert_eq!(new.write(&path, &RenameReplace), Ok(()));
        assert_eq!(std::fs::read(&path).expect("readable"), b"new");
    }
}
