//! What keeps the program apart from its surroundings, before it does anything else.

use crate::size;
use crate::win32::{
    CloseHandle, GetCurrentProcess, GetTokenInformation, HANDLE, LOAD_LIBRARY_SEARCH_SYSTEM32,
    OpenProcessToken, SetDefaultDllDirectories, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};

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
    // SAFETY: the pseudo handle of this process, which needs no closing.
    if !is_elevated(unsafe { GetCurrentProcess() }) {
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

/// Whether the process at `process`, a handle that may be asked, has the rights of an
/// administrator.
pub(crate) fn is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: a query of the token of the process, which is closed after it, into a
    // structure of the size that is given.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &raw mut token).is_err() {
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
