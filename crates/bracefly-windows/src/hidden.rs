//! A window that never shows, for tests.

use crate::win32::{
    CreateWindowExW, DestroyWindow, HWND, PCWSTR, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, w,
};

/// A window of a class of the system's, which closes when it is dropped.
pub(crate) struct HiddenWindow(pub(crate) HWND);

impl HiddenWindow {
    pub(crate) fn new() -> Self {
        // SAFETY: a window of this thread without anything of the program's.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                PCWSTR::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                None,
                None,
                None,
                None,
            )
        };
        Self(window.expect("a window"))
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread and is open.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
