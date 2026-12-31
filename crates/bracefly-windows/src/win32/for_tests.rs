//! What only the tests use of Windows.

use super::*;

handles! { HDESK HIMCC HWINSTA }

constants! {
    D3D11_BIND_FLAG {
        D3D11_BIND_RENDER_TARGET = D3D11_BIND_FLAG(0x20),
    }
    OBJECT_SECURITY_INFORMATION {
        DACL_SECURITY_INFORMATION = OBJECT_SECURITY_INFORMATION(4),
        PROTECTED_DACL_SECURITY_INFORMATION = OBJECT_SECURITY_INFORMATION(0x8000_0000),
    }
    REG_SAM_FLAGS {
        KEY_ALL_ACCESS = REG_SAM_FLAGS(0x000F_003F),
    }
    TextPatternRangeEndpoint {
        TextPatternRangeEndpoint_Start = TextPatternRangeEndpoint(0),
    }
    UIA_HEADINGLEVEL_ID {
        HeadingLevel2 = UIA_HEADINGLEVEL_ID(80_052),
    }
    VIRTUAL_KEY {
        VK_ADD = VIRTUAL_KEY(107),
        VK_CAPITAL = VIRTUAL_KEY(20),
        VK_F24 = VIRTUAL_KEY(135),
        VK_NUMPAD7 = VIRTUAL_KEY(103),
        VK_OEM_1 = VIRTUAL_KEY(186),
        VK_OEM_2 = VIRTUAL_KEY(191),
        VK_OEM_COMMA = VIRTUAL_KEY(188),
        VK_OEM_MINUS = VIRTUAL_KEY(189),
        VK_OEM_PERIOD = VIRTUAL_KEY(190),
    }
    WIN32_ERROR {
        ERROR_INVALID_PARAMETER = WIN32_ERROR(87),
    }
    u32 {
        CFS_DEFAULT = 0,
        IMR_CANDIDATEWINDOW = 2,
    }
}

numbers! {
    ACE_REVISION(u32) {
        ACL_REVISION = 2,
    }
    DESKTOP_CONTROL_FLAGS(u32) {}
    MENU_ITEM_MASK(u32) {
        MIIM_STATE = 1,
    }
    MENU_ITEM_STATE(u32) {
        MFS_HILITE = 128,
    }
    USER_OBJECT_INFORMATION_INDEX(i32) {
        UOI_NAME = 2,
    }
}

structures! {
    COMPOSITIONSTRING {
        dwSize: u32,
        dwCompReadAttrLen: u32,
        dwCompReadAttrOffset: u32,
        dwCompReadClauseLen: u32,
        dwCompReadClauseOffset: u32,
        dwCompReadStrLen: u32,
        dwCompReadStrOffset: u32,
        dwCompAttrLen: u32,
        dwCompAttrOffset: u32,
        dwCompClauseLen: u32,
        dwCompClauseOffset: u32,
        dwCompStrLen: u32,
        dwCompStrOffset: u32,
        dwCursorPos: u32,
        dwDeltaStart: u32,
        dwResultReadClauseLen: u32,
        dwResultReadClauseOffset: u32,
        dwResultReadStrLen: u32,
        dwResultReadStrOffset: u32,
        dwResultClauseLen: u32,
        dwResultClauseOffset: u32,
        dwResultStrLen: u32,
        dwResultStrOffset: u32,
        dwPrivateSize: u32,
        dwPrivateOffset: u32,
    }
    GUITHREADINFO {
        cbSize: u32,
        flags: u32,
        hwndActive: HWND,
        hwndFocus: HWND,
        hwndCapture: HWND,
        hwndMenuOwner: HWND,
        hwndMoveSize: HWND,
        hwndCaret: HWND,
        rcCaret: RECT,
    }
    INPUTCONTEXT {
        hWnd: HWND,
        fOpen: BOOL,
        ptStatusWndPos: POINT,
        ptSoftKbdPos: POINT,
        fdwConversion: u32,
        fdwSentence: u32,
        lfFont: [u32; 23],
        cfCompForm: COMPOSITIONFORM,
        cfCandForm: [CANDIDATEFORM; 4],
        hCompStr: HIMCC,
        hCandInfo: HIMCC,
        hGuideLine: HIMCC,
        hPrivate: HIMCC,
        dwNumMsgBuf: u32,
        hMsgBuf: HIMCC,
        fdwInit: u32,
        dwReserve: [u32; 3],
    }
    MENUITEMINFOW {
        cbSize: u32,
        fMask: MENU_ITEM_MASK,
        fType: u32,
        fState: MENU_ITEM_STATE,
        wID: u32,
        hSubMenu: HMENU,
        hbmpChecked: HBITMAP,
        hbmpUnchecked: HBITMAP,
        dwItemData: usize,
        dwTypeData: PWSTR,
        cch: u32,
        hbmpItem: HBITMAP,
    }
    SECURITY_DESCRIPTOR {
        Revision: u8,
        Sbz1: u8,
        Control: u16,
        Owner: PSID,
        Group: PSID,
        Sacl: *mut c_void,
        Dacl: *mut c_void,
    }
}

functions! {
    "advapi32.dll" {
        fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor: PSECURITY_DESCRIPTOR, revision: u32, parts: OBJECT_SECURITY_INFORMATION,
            text: *mut PWSTR, length: Option<*mut u32>,
        ) -> BOOL as Result<()>;
        fn InitializeAcl(
            rights: *mut c_void, size: u32, revision: ACE_REVISION,
        ) -> BOOL as Result<()>;
        fn InitializeSecurityDescriptor(
            descriptor: PSECURITY_DESCRIPTOR, revision: u32,
        ) -> BOOL as Result<()>;
        fn RegLoadAppKeyW(
            file: PCWSTR, key: *mut HKEY, access: u32, options: u32, reserved: Option<u32>,
        ) -> WIN32_ERROR;
        fn SetFileSecurityW(
            name: PCWSTR, parts: OBJECT_SECURITY_INFORMATION, descriptor: PSECURITY_DESCRIPTOR,
        ) -> BOOL as Result<()>;
        fn SetSecurityDescriptorDacl(
            descriptor: PSECURITY_DESCRIPTOR, is_present: bool, rights: Option<*const c_void>,
            is_default: bool,
        ) -> BOOL as Result<()>;
    }
    "imm32.dll" {
        fn ImmGetCandidateWindow(context: HIMC, number: u32, form: *mut CANDIDATEFORM) -> BOOL;
        fn ImmGetCompositionWindow(context: HIMC, form: *mut COMPOSITIONFORM) -> BOOL;
        fn ImmLockIMC(context: HIMC) -> *mut INPUTCONTEXT;
        fn ImmLockIMCC(part: HIMCC) -> *mut c_void;
        fn ImmReSizeIMCC(part: HIMCC, size: u32) -> HIMCC;
        fn ImmUnlockIMC(context: HIMC) -> BOOL;
        fn ImmUnlockIMCC(part: HIMCC) -> BOOL;
    }
    "oleaut32.dll" {
        fn SafeArrayAccessData(
            array: *const SAFEARRAY, data: *mut *mut c_void,
        ) -> HRESULT as Result<()>;
        fn SafeArrayGetUBound(array: *const SAFEARRAY, dimension: u32) => i32;
        fn SafeArrayUnaccessData(array: *const SAFEARRAY) -> HRESULT as Result<()>;
    }
    "shell32.dll" {
        fn SHGetPathFromIDListW(list: *const ITEMIDLIST, path: &mut [u16; 260])
            as (list => *const ITEMIDLIST, path.as_mut_ptr() => *mut u16) -> BOOL;
    }
    "user32.dll" {
        fn CreateDesktopW(
            name: PCWSTR, device: PCWSTR, mode: Option<*const c_void>,
            flags: DESKTOP_CONTROL_FLAGS, access: u32,
            security: Option<*const SECURITY_ATTRIBUTES>,
        ) -> HDESK as Result<HDESK>;
        fn CreateWindowStationW(
            name: PCWSTR, flags: u32, access: u32, security: Option<*const SECURITY_ATTRIBUTES>,
        ) -> HWINSTA as Result<HWINSTA>;
        fn DeleteMenu(menu: HMENU, item: u32, flags: MENU_ITEM_FLAGS) -> BOOL as Result<()>;
        fn GetGUIThreadInfo(thread: u32, about: *mut GUITHREADINFO) -> BOOL as Result<()>;
        fn GetMenuItemID(menu: HMENU, place: i32) -> u32;
        fn GetProcessWindowStation() -> HWINSTA as Result<HWINSTA>;
        fn GetUserObjectInformationW(
            object: HANDLE, what: USER_OBJECT_INFORMATION_INDEX, answer: Option<*mut c_void>,
            size: u32, needed: Option<*mut u32>,
        ) -> BOOL as Result<()>;
        fn SetMenuItemInfoW(
            menu: HMENU, item: u32, is_place: bool, about: *const MENUITEMINFOW,
        ) -> BOOL as Result<()>;
        fn SetProcessWindowStation(station: HWINSTA) -> BOOL as Result<()>;
        fn SetThreadDesktop(desktop: HDESK) -> BOOL as Result<()>;
    }
}
