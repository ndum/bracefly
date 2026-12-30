//! What keeps the program apart from its surroundings, before it does anything else.

use crate::size;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// How the variables begin that are for checks of the editor.
const OWN: &str = "BRACEFLY_";

/// Has Windows look for libraries in its own folder alone, and takes the variables for
/// checks away from an editor with the rights of an administrator.
///
/// The program can lie among downloads, where any page of the network can put a file, and
/// many libraries of Windows look for their own parts beside the program. Every program of
/// the user can set variables for the next one that starts, and those for checks answer
/// questions and name files to write to.
///
/// # Safety
///
/// Nothing else of the program may run yet, because no other thread may read the
/// environment while it changes.
pub unsafe fn stand_apart() {
    // SAFETY: a setting of this process.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    if !is_elevated() {
        return;
    }
    let own = std::env::vars_os().map(|(name, _)| name);
    let own = own.filter(|name| {
        let name = name.to_string_lossy();
        name.get(..OWN.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(OWN))
    });
    for name in own.collect::<Vec<_>>() {
        // SAFETY: the caller guarantees that this is the only thread.
        unsafe { std::env::remove_var(name) };
    }
}

/// Whether this process has the rights of an administrator.
fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: a query of the token of this process, which is closed after it, into a
    // structure of the size that is given.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).is_err() {
            return false;
        }
        let known = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size::<TOKEN_ELEVATION>(),
            &raw mut length,
        );
        let _ = CloseHandle(token);
        known.is_ok() && elevation.TokenIsElevated != 0
    }
}
