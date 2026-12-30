//! Moving a file or folder to the Recycle Bin, through the shell's file
//! operation.

use std::io;
use std::path::Path;

use bracefly_core::system_error::SystemError;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
    SHFileOperationW,
};
use windows::core::PCWSTR;

use crate::dialog::Modal;
use crate::wide;

/// `ERROR_CANCELLED`, the answer of the shell when the user said no.
const REFUSED: i32 = 1223;

/// Moves the file or folder at `path` to the Recycle Bin without the shell's
/// progress, as Explorer does; returns whether it is gone. What the bin cannot
/// take, on a drive of the network or because it is too large, the shell asks
/// about before it deletes it for good, and the user can say no. The shell must
/// not be told to confirm everything itself (`FOF_NOCONFIRMATION`): it would
/// delete on the network without a word.
pub(crate) fn move_to_trash(owner: HWND, path: &Path) -> Result<bool, SystemError> {
    // Without a full path the shell ignores the undo and deletes for good.
    let full = std::path::absolute(path)?;
    // A list of paths, each ended by a zero, the list by a second one.
    let mut from = wide(&full);
    from.push(0);
    let flags = FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT;
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: owner,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: u16::try_from(flags.0).unwrap_or_default(),
        ..SHFILEOPSTRUCTW::default()
    };
    let _modal = Modal::over(owner);
    // SAFETY: the structure and the list it points to live through the
    // call, which runs on the window's own thread.
    match unsafe { SHFileOperationW(&raw mut operation) } {
        // The shell gave up without a word.
        0 if operation.fAnyOperationsAborted.as_bool() => Err(SystemError::Cancelled),
        0 => Ok(true),
        REFUSED => Ok(false),
        code => Err(reason_of(code)),
    }
}

/// What `code`, the outcome of `SHFileOperationW`, says. Most of them are the
/// numbers of Windows; those of the shell from before Windows had such numbers
/// mean something else than these (Microsoft's documentation).
fn reason_of(code: i32) -> SystemError {
    match code {
        // DE_OPCANCELLED.
        0x75 => SystemError::Cancelled,
        // DE_ACCESSDENIEDSRC.
        0x78 => SystemError::Denied,
        // DE_PATHTOODEEP, DE_FILENAMETOOLONG and DE_ERROR_MAX.
        0x79 | 0x81 | 0xB7 => SystemError::InvalidName,
        // DE_INVALIDFILES: there is no such path.
        0x7C => SystemError::Missing,
        // DE_SRC_IS_CDROM, DE_SRC_IS_DVD and DE_SRC_IS_CDRECORD.
        0x86..=0x88 => SystemError::WriteProtected,
        // The others of the shell have no words.
        0x71..=0x85 | 0x402 | 0x1_0000.. => {
            SystemError::Other("SHFileOperation".to_owned(), Some(code))
        }
        _ => io::Error::from_raw_os_error(code).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{move_to_trash, reason_of};
    use bracefly_core::system_error::SystemError;
    use windows::Win32::Foundation::HWND;

    #[test]
    fn the_shell_says_why_it_takes_nothing() {
        // Nothing lies there, so nothing goes into the bin of the user.
        let nowhere = std::env::temp_dir().join("bracefly-none").join("a.txt");
        assert_eq!(
            move_to_trash(HWND::default(), &nowhere),
            Err(SystemError::Missing)
        );
        assert_eq!(reason_of(0x75), SystemError::Cancelled);
        assert_eq!(reason_of(0x78), SystemError::Denied);
        for too_long in [0x79, 0x81, 0xB7] {
            assert_eq!(reason_of(too_long), SystemError::InvalidName);
        }
        assert_eq!(reason_of(0x7C), SystemError::Missing);
        assert_eq!(reason_of(0x87), SystemError::WriteProtected);
        // The numbers of Windows, and one of the shell without words.
        assert_eq!(reason_of(5), SystemError::Denied);
        assert_eq!(reason_of(32), SystemError::InUse);
        for wordless in [0x74, 0x85, 0x402, 0x1_0000, 0x1_0074] {
            let other = SystemError::Other("SHFileOperation".to_owned(), Some(wordless));
            assert_eq!(reason_of(wordless), other);
        }
    }
}
