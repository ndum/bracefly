//! A window that never shows, and COM, for tests.

use crate::win32::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, CreateWindowExW, DestroyWindow, HWND,
    PCWSTR, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, w,
};

/// COM on this thread, as the one of the windows has it as long as the editor runs. A test
/// that asks the shell needs it: once no thread has it any more, Windows takes libraries away,
/// also those in which another thread just is.
pub(crate) struct Com;

impl Com {
    pub(crate) fn begin() -> Self {
        // SAFETY: the call has no requirements, and dropping what it gives ends it.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.expect("COM");
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: it stands for a beginning on this thread.
        unsafe { CoUninitialize() };
    }
}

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
