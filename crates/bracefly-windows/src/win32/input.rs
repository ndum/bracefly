//! The keyboard, the mouse, and the input methods for scripts that no keyboard has.

use super::*;

handles! { HIMC HKL }

constants! {
    u32 {
        ATTR_TARGET_CONVERTED = 1,
        ATTR_TARGET_NOTCONVERTED = 3,
        CFS_CANDIDATEPOS = 0x40,
        CFS_EXCLUDE = 0x80,
        CFS_POINT = 0x02,
        CS_NOMOVECARET = 0x4000,
        IMR_QUERYCHARPOSITION = 6,
        ISC_SHOWUICOMPOSITIONWINDOW = 0x8000_0000,
    }
}

numbers! {
    MAP_VIRTUAL_KEY_TYPE(u32) {
        MAPVK_VK_TO_CHAR = 2,
        MAPVK_VK_TO_VSC = 0,
        MAPVK_VSC_TO_VK_EX = 3,
    }
    NOTIFY_IME_ACTION(u32) {
        NI_COMPOSITIONSTR = 21,
    }
    NOTIFY_IME_INDEX(u32) {
        CPS_COMPLETE = 1,
    }
    VIRTUAL_KEY(u16) {
        VK_BACK = 8,
        VK_CONTROL = 17,
        VK_DELETE = 46,
        VK_DOWN = 40,
        VK_END = 35,
        VK_ESCAPE = 27,
        VK_F10 = 121,
        VK_F12 = 123,
        VK_F2 = 113,
        VK_F3 = 114,
        VK_F4 = 115,
        VK_F6 = 117,
        VK_F7 = 118,
        VK_F8 = 119,
        VK_F9 = 120,
        VK_HOME = 36,
        VK_INSERT = 45,
        VK_LEFT = 37,
        VK_LWIN = 91,
        VK_MENU = 18,
        VK_NEXT = 34,
        VK_PRIOR = 33,
        VK_PROCESSKEY = 229,
        VK_RETURN = 13,
        VK_RIGHT = 39,
        VK_RWIN = 92,
        VK_SHIFT = 16,
        VK_SPACE = 32,
        VK_TAB = 9,
        VK_UP = 38,
    }
}

flags! {
    IME_COMPOSITION_STRING(u32) {
        GCS_COMPATTR = 0x10,
        GCS_COMPSTR = 0x08,
        GCS_CURSORPOS = 0x80,
        GCS_RESULTSTR = 0x0800,
    }
    TRACKMOUSEEVENT_FLAGS(u32) {
        TME_LEAVE = 2,
        TME_NONCLIENT = 16,
    }
}

structures! {
    CANDIDATEFORM {
        dwIndex: u32,
        dwStyle: u32,
        ptCurrentPos: POINT,
        rcArea: RECT,
    }
    COMPOSITIONFORM {
        dwStyle: u32,
        ptCurrentPos: POINT,
        rcArea: RECT,
    }
    #[derive(PartialEq)]
    IMECHARPOSITION {
        dwSize: u32,
        dwCharPos: u32,
        pt: POINT,
        cLineHeight: u32,
        rcDocument: RECT,
    }
    TRACKMOUSEEVENT {
        cbSize: u32,
        dwFlags: TRACKMOUSEEVENT_FLAGS,
        hwndTrack: HWND,
        dwHoverTime: u32,
    }
}

functions! {
    "user32.dll" {
        fn GetDoubleClickTime() -> u32;
        fn GetFocus() -> HWND;
        fn GetKeyState(key: i32) -> i16;
        fn GetKeyboardLayout(thread: u32) -> HKL;
        fn GetKeyboardState(keys: &mut [u8; 256])
            as (keys.as_mut_ptr() => *mut u8) -> BOOL as Result<()>;
        fn MapVirtualKeyExW(code: u32, kind: MAP_VIRTUAL_KEY_TYPE, layout: Option<HKL>) -> u32;
        fn ReleaseCapture() -> BOOL as Result<()>;
        fn SetCapture(window: HWND) -> HWND;
        fn ToUnicodeEx(
            key: u32, scan: u32, keys: &[u8; 256], text: &mut [u16], flags: u32,
            layout: Option<HKL>,
        ) as (
            key => u32, scan => u32, keys.as_ptr() => *const u8, text.as_mut_ptr() => *mut u16,
            count(text).cast_signed() => i32, flags => u32, layout.pass() => HKL,
        ) -> i32;
        fn TrackMouseEvent(about: *mut TRACKMOUSEEVENT) -> BOOL as Result<()>;
    }
    "imm32.dll" {
        fn ImmGetCompositionStringW(
            context: HIMC, what: IME_COMPOSITION_STRING, answer: Option<*mut c_void>, size: u32,
        ) -> i32;
        fn ImmGetContext(window: HWND) -> HIMC;
        fn ImmNotifyIME(
            context: HIMC, action: NOTIFY_IME_ACTION, what: NOTIFY_IME_INDEX, value: u32,
        ) -> BOOL;
        fn ImmReleaseContext(window: HWND, context: HIMC) -> BOOL;
        fn ImmSetCandidateWindow(context: HIMC, form: *const CANDIDATEFORM) -> BOOL;
        fn ImmSetCompositionWindow(context: HIMC, form: *const COMPOSITIONFORM) -> BOOL;
    }
}
