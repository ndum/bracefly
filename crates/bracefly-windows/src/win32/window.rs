//! Windows with their messages, timers and menus, the screens, and what draws and styles the
//! edge of a window.

use super::*;

handles! { HBITMAP HBRUSH HCURSOR HDC HGDIOBJ HHOOK HICON HMENU HMONITOR }

callbacks! {
    HOOKPROC(i32, WPARAM, LPARAM) -> LRESULT;
    TIMERPROC(HWND, u32, usize, u32);
    WNDPROC(HWND, u32, WPARAM, LPARAM) -> LRESULT;
}

constants! {
    HWND {
        HWND_BOTTOM = HWND(without_provenance_mut(1)),
        HWND_BROADCAST = HWND(without_provenance_mut(65_535)),
    }
    PCWSTR {
        IDC_ARROW = PCWSTR(without_provenance(32_512)),
        IDC_HAND = PCWSTR(without_provenance(32_649)),
        IDC_IBEAM = PCWSTR(without_provenance(32_513)),
        IDC_SIZENS = PCWSTR(without_provenance(32_645)),
        IDC_SIZEWE = PCWSTR(without_provenance(32_644)),
    }
    i32 {
        CW_USEDEFAULT = -2_147_483_648,
    }
    u16 {
        XBUTTON1 = 1,
        XBUTTON2 = 2,
    }
    u32 {
        HTCAPTION = 2,
        HTCLIENT = 1,
        HTCLOSE = 20,
        HTMAXBUTTON = 9,
        HTMINBUTTON = 8,
        HTTOP = 12,
        HTTOPLEFT = 13,
        HTTOPRIGHT = 14,
        ICON_BIG = 1,
        ICON_SMALL = 0,
        MSGF_MENU = 2,
        SC_CLOSE = 0xF060,
        SC_KEYMENU = 0xF100,
        SC_MAXIMIZE = 0xF030,
        SC_MINIMIZE = 0xF020,
        SC_MOVE = 0xF010,
        SC_RESTORE = 0xF120,
        SC_SIZE = 0xF000,
        SIZE_MINIMIZED = 1,
        WM_ACTIVATE = 0x0006,
        WM_APP = 0x8000,
        WM_CAPTURECHANGED = 0x0215,
        WM_CHAR = 0x0102,
        WM_CLOSE = 0x0010,
        WM_CONTEXTMENU = 0x007B,
        WM_DESTROY = 0x0002,
        WM_DISPLAYCHANGE = 0x007E,
        WM_DPICHANGED = 0x02E0,
        WM_DROPFILES = 0x0233,
        WM_ENDSESSION = 0x0016,
        WM_ERASEBKGND = 0x0014,
        WM_GETOBJECT = 0x003D,
        WM_IME_COMPOSITION = 0x010F,
        WM_IME_ENDCOMPOSITION = 0x010E,
        WM_IME_REQUEST = 0x0288,
        WM_IME_SETCONTEXT = 0x0281,
        WM_IME_STARTCOMPOSITION = 0x010D,
        WM_KEYDOWN = 0x0100,
        WM_KEYUP = 0x0101,
        WM_KILLFOCUS = 0x0008,
        WM_LBUTTONDBLCLK = 0x0203,
        WM_LBUTTONDOWN = 0x0201,
        WM_LBUTTONUP = 0x0202,
        WM_MBUTTONDOWN = 0x0207,
        WM_MOUSEHWHEEL = 0x020E,
        WM_MOUSELEAVE = 0x02A3,
        WM_MOUSEMOVE = 0x0200,
        WM_MOUSEWHEEL = 0x020A,
        WM_NCCALCSIZE = 0x0083,
        WM_NCCREATE = 0x0081,
        WM_NCDESTROY = 0x0082,
        WM_NCHITTEST = 0x0084,
        WM_NCLBUTTONDBLCLK = 0x00A3,
        WM_NCLBUTTONDOWN = 0x00A1,
        WM_NCLBUTTONUP = 0x00A2,
        WM_NCMOUSELEAVE = 0x02A2,
        WM_NCMOUSEMOVE = 0x00A0,
        WM_NCRBUTTONDOWN = 0x00A4,
        WM_NCRBUTTONUP = 0x00A5,
        WM_PAINT = 0x000F,
        WM_QUERYENDSESSION = 0x0011,
        WM_RBUTTONDOWN = 0x0204,
        WM_SETCURSOR = 0x0020,
        WM_SETFOCUS = 0x0007,
        WM_SETICON = 0x0080,
        WM_SETTINGCHANGE = 0x001A,
        WM_SIZE = 0x0005,
        WM_SYSCHAR = 0x0106,
        WM_SYSCOMMAND = 0x0112,
        WM_SYSKEYDOWN = 0x0104,
        WM_SYSKEYUP = 0x0105,
        WM_THEMECHANGED = 0x031A,
        WM_TIMER = 0x0113,
        WM_XBUTTONDOWN = 0x020B,
        WM_XBUTTONUP = 0x020C,
    }
}

numbers! {
    DWMWINDOWATTRIBUTE(i32) {
        DWMWA_USE_IMMERSIVE_DARK_MODE = 20,
    }
    GDI_IMAGE_TYPE(u32) {
        IMAGE_ICON = 1,
    }
    GET_STOCK_OBJECT_FLAGS(i32) {
        DC_BRUSH = 18,
    }
    IMAGE_FLAGS(u32) {
        LR_DEFAULTCOLOR = 0,
    }
    MESSAGEBOX_RESULT(i32) {
        IDCANCEL = 2,
        IDNO = 7,
        IDOK = 1,
        IDYES = 6,
    }
    MONITOR_FROM_FLAGS(u32) {
        MONITOR_DEFAULTTONEAREST = 2,
    }
    PEEK_MESSAGE_REMOVE_TYPE(u32) {
        PM_REMOVE = 1,
    }
    SHOW_WINDOW_CMD(i32) {
        SW_HIDE = 0,
        SW_RESTORE = 9,
        SW_SHOWMAXIMIZED = 3,
        SW_SHOWMINIMIZED = 2,
        SW_SHOWNORMAL = 1,
    }
    SYSTEM_METRICS_INDEX(i32) {
        SM_CXDOUBLECLK = 36,
        SM_CXICON = 11,
        SM_CXPADDEDBORDER = 92,
        SM_CXSMICON = 49,
        SM_CYDOUBLECLK = 37,
        SM_CYSIZEFRAME = 33,
    }
    SYSTEM_PARAMETERS_INFO_ACTION(u32) {
        SPI_GETHIGHCONTRAST = 0x42,
        SPI_GETMOUSEVANISH = 0x1020,
        SPI_GETWHEELSCROLLCHARS = 0x6C,
        SPI_GETWHEELSCROLLLINES = 0x68,
    }
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(u32) {}
    WINDOWS_HOOK_ID(i32) {
        WH_MSGFILTER = -1,
    }
    WINDOW_EX_STYLE(u32) {
        WS_EX_NOACTIVATE = 0x0800_0000,
    }
    WINDOW_LONG_PTR_INDEX(i32) {
        GWLP_USERDATA = -21,
    }
    WINDOW_STYLE(u32) {
        WS_OVERLAPPEDWINDOW = 0x00CF_0000,
    }
}

flags! {
    MENU_ITEM_FLAGS(u32) {
        MF_BYCOMMAND = 0,
        MF_BYPOSITION = 0x0400,
        MF_CHECKED = 0x08,
        MF_ENABLED = 0,
        MF_GRAYED = 0x01,
        MF_HILITE = 0x80,
        MF_POPUP = 0x10,
        MF_SEPARATOR = 0x0800,
        MF_STRING = 0,
        MF_UNCHECKED = 0,
    }
    MESSAGEBOX_STYLE(u32) {
        MB_DEFBUTTON2 = 0x0100,
        MB_ICONERROR = 0x10,
        MB_ICONINFORMATION = 0x40,
        MB_ICONWARNING = 0x30,
        MB_OK = 0,
        MB_OKCANCEL = 0x01,
        MB_SETFOREGROUND = 0x0001_0000,
        MB_YESNOCANCEL = 0x03,
    }
    SEND_MESSAGE_TIMEOUT_FLAGS(u32) {
        SMTO_ABORTIFHUNG = 0x02,
        SMTO_BLOCK = 0x01,
    }
    SET_WINDOW_POS_FLAGS(u32) {
        SWP_NOACTIVATE = 0x10,
        SWP_NOMOVE = 0x02,
        SWP_NOSIZE = 0x01,
        SWP_NOZORDER = 0x04,
        SWP_SHOWWINDOW = 0x40,
    }
    TRACK_POPUP_MENU_FLAGS(u32) {
        TPM_NOANIMATION = 0x4000,
        TPM_NONOTIFY = 0x80,
        TPM_RETURNCMD = 0x0100,
        TPM_RIGHTBUTTON = 0x02,
        TPM_VERTICAL = 0x40,
    }
    WINDOWPLACEMENT_FLAGS(u32) {
        WPF_RESTORETOMAXIMIZED = 2,
    }
    WNDCLASS_STYLES(u32) {
        CS_HREDRAW = 2,
        CS_VREDRAW = 1,
    }
}

structures! {
    MONITORINFO {
        cbSize: u32,
        rcMonitor: RECT,
        rcWork: RECT,
        dwFlags: u32,
    }
    CREATESTRUCTW {
        lpCreateParams: *mut c_void,
        hInstance: HINSTANCE,
        hMenu: HMENU,
        hwndParent: HWND,
        cy: i32,
        cx: i32,
        y: i32,
        x: i32,
        style: i32,
        lpszName: PCWSTR,
        lpszClass: PCWSTR,
        dwExStyle: WINDOW_EX_STYLE,
    }
    MSG {
        hwnd: HWND,
        message: u32,
        wParam: WPARAM,
        lParam: LPARAM,
        time: u32,
        pt: POINT,
    }
    TPMPARAMS {
        cbSize: u32,
        rcExclude: RECT,
    }
    WINDOWPLACEMENT {
        length: u32,
        flags: WINDOWPLACEMENT_FLAGS,
        showCmd: u32,
        ptMinPosition: POINT,
        ptMaxPosition: POINT,
        rcNormalPosition: RECT,
    }
    WNDCLASSEXW {
        cbSize: u32,
        style: WNDCLASS_STYLES,
        lpfnWndProc: WNDPROC,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: HINSTANCE,
        hIcon: HICON,
        hCursor: HCURSOR,
        hbrBackground: HBRUSH,
        lpszMenuName: PCWSTR,
        lpszClassName: PCWSTR,
        hIconSm: HICON,
    }
}

functions! {
    "user32.dll" {
        fn AllowSetForegroundWindow(process: u32) -> BOOL as Result<()>;
        fn AppendMenuW(
            menu: HMENU, flags: MENU_ITEM_FLAGS, item: usize, text: PCWSTR,
        ) -> BOOL as Result<()>;
        fn CallNextHookEx(
            hook: Option<HHOOK>, code: i32, wparam: WPARAM, lparam: LPARAM,
        ) -> LRESULT;
        fn ClientToScreen(window: HWND, point: *mut POINT) -> BOOL;
        fn CreateCaret(
            window: HWND, picture: Option<HBITMAP>, width: i32, height: i32,
        ) -> BOOL as Result<()>;
        fn CreatePopupMenu() -> HMENU as Result<HMENU>;
        fn CreateWindowExW(
            extended: WINDOW_EX_STYLE, class: PCWSTR, name: PCWSTR, style: WINDOW_STYLE, x: i32,
            y: i32, width: i32, height: i32, parent: Option<HWND>, menu: Option<HMENU>,
            program: Option<HINSTANCE>, own: Option<*const c_void>,
        ) -> HWND as Result<HWND>;
        fn DefWindowProcW(
            window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM,
        ) -> LRESULT;
        fn DestroyCaret() -> BOOL as Result<()>;
        fn DestroyIcon(icon: HICON) -> BOOL as Result<()>;
        fn DestroyMenu(menu: HMENU) -> BOOL as Result<()>;
        fn DestroyWindow(window: HWND) -> BOOL as Result<()>;
        fn DispatchMessageW(message: *const MSG) -> LRESULT;
        fn EnableMenuItem(menu: HMENU, item: u32, flags: MENU_ITEM_FLAGS) -> BOOL;
        fn EnableWindow(window: HWND, is_enabled: bool) -> BOOL;
        fn EndMenu() -> BOOL as Result<()>;
        fn FillRect(context: HDC, area: *const RECT, brush: HBRUSH) -> i32;
        fn GetClientRect(window: HWND, area: *mut RECT) -> BOOL as Result<()>;
        fn GetCursor() -> HCURSOR;
        fn GetCursorPos(point: *mut POINT) -> BOOL as Result<()>;
        fn GetDpiForWindow(window: HWND) -> u32;
        fn GetMenuItemCount(menu: Option<HMENU>) -> i32;
        fn GetMenuState(menu: HMENU, item: u32, flags: MENU_ITEM_FLAGS) -> u32;
        fn GetMessageTime() -> i32;
        fn GetMessageW(message: *mut MSG, window: Option<HWND>, first: u32, last: u32) -> BOOL;
        fn GetMonitorInfoW(monitor: HMONITOR, about: *mut MONITORINFO) -> BOOL;
        fn GetSubMenu(menu: HMENU, place: i32) -> HMENU;
        fn GetSystemMenu(window: HWND, resets: bool) -> HMENU;
        fn GetSystemMetrics(measure: SYSTEM_METRICS_INDEX) -> i32;
        fn GetSystemMetricsForDpi(measure: SYSTEM_METRICS_INDEX, dpi: u32) -> i32;
        fn GetWindowLongPtrW(window: HWND, what: WINDOW_LONG_PTR_INDEX) -> isize;
        fn GetWindowPlacement(window: HWND, place: *mut WINDOWPLACEMENT) -> BOOL as Result<()>;
        fn InSendMessage() -> BOOL;
        fn InvalidateRect(
            window: Option<HWND>, area: Option<*const RECT>, erases: bool,
        ) -> BOOL;
        fn IsIconic(window: HWND) -> BOOL;
        fn IsWindowEnabled(window: HWND) -> BOOL;
        fn IsZoomed(window: HWND) -> BOOL;
        fn KillTimer(window: Option<HWND>, timer: usize) -> BOOL as Result<()>;
        fn LoadCursorW(program: Option<HINSTANCE>, name: PCWSTR) -> HCURSOR as Result<HCURSOR>;
        fn LoadIconW(program: Option<HINSTANCE>, name: PCWSTR) -> HICON as Result<HICON>;
        fn LoadImageW(
            program: Option<HINSTANCE>, name: PCWSTR, kind: GDI_IMAGE_TYPE, width: i32,
            height: i32, flags: IMAGE_FLAGS,
        ) -> HANDLE as Result<HANDLE>;
        fn MessageBoxW(
            owner: Option<HWND>, text: PCWSTR, title: PCWSTR, style: MESSAGEBOX_STYLE,
        ) -> MESSAGEBOX_RESULT;
        fn MonitorFromRect(area: *const RECT, otherwise: MONITOR_FROM_FLAGS) -> HMONITOR;
        fn MonitorFromWindow(window: HWND, otherwise: MONITOR_FROM_FLAGS) -> HMONITOR;
        fn PeekMessageW(
            message: *mut MSG, window: Option<HWND>, first: u32, last: u32,
            flags: PEEK_MESSAGE_REMOVE_TYPE,
        ) -> BOOL;
        fn PostMessageW(
            window: Option<HWND>, message: u32, wparam: WPARAM, lparam: LPARAM,
        ) -> BOOL as Result<()>;
        fn PostQuitMessage(code: i32);
        fn PtInRect(area: *const RECT, point: POINT) -> BOOL;
        fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
        fn ScreenToClient(window: HWND, point: *mut POINT) -> BOOL;
        fn SendMessageTimeoutW(
            window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM,
            flags: SEND_MESSAGE_TIMEOUT_FLAGS, milliseconds: u32, answer: Option<*mut usize>,
        ) -> LRESULT;
        fn SendMessageW(
            window: HWND, message: u32, wparam: Option<WPARAM>, lparam: Option<LPARAM>,
        ) -> LRESULT;
        fn SetCaretPos(x: i32, y: i32) -> BOOL as Result<()>;
        fn SetCursor(cursor: Option<HCURSOR>) -> HCURSOR;
        fn SetForegroundWindow(window: HWND) -> BOOL;
        fn SetTimer(
            window: Option<HWND>, timer: usize, milliseconds: u32, function: TIMERPROC,
        ) -> usize;
        fn SetWindowLongPtrW(window: HWND, what: WINDOW_LONG_PTR_INDEX, value: isize) -> isize;
        fn SetWindowPlacement(
            window: HWND, place: *const WINDOWPLACEMENT,
        ) -> BOOL as Result<()>;
        fn SetWindowPos(
            window: HWND, behind: Option<HWND>, x: i32, y: i32, width: i32, height: i32,
            flags: SET_WINDOW_POS_FLAGS,
        ) -> BOOL as Result<()>;
        fn SetWindowTextW(window: HWND, text: PCWSTR) -> BOOL as Result<()>;
        fn SetWindowsHookExW(
            kind: WINDOWS_HOOK_ID, function: HOOKPROC, program: Option<HINSTANCE>, thread: u32,
        ) -> HHOOK as Result<HHOOK>;
        fn ShowWindow(window: HWND, how: SHOW_WINDOW_CMD) -> BOOL;
        fn SystemParametersInfoW(
            what: SYSTEM_PARAMETERS_INFO_ACTION, number: u32, value: Option<*mut c_void>,
            flags: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        ) -> BOOL as Result<()>;
        fn TrackPopupMenu(
            menu: HMENU, flags: TRACK_POPUP_MENU_FLAGS, x: i32, y: i32, reserved: Option<i32>,
            window: HWND, area: Option<*const RECT>,
        ) -> BOOL;
        fn TrackPopupMenuEx(
            menu: HMENU, flags: u32, x: i32, y: i32, window: HWND,
            about: Option<*const TPMPARAMS>,
        ) -> BOOL;
        fn TranslateMessage(message: *const MSG) -> BOOL;
        fn UnhookWindowsHookEx(hook: HHOOK) -> BOOL as Result<()>;
        fn UpdateWindow(window: HWND) -> BOOL;
        fn ValidateRect(window: Option<HWND>, area: Option<*const RECT>) -> BOOL;
    }
    "gdi32.dll" {
        fn GetStockObject(what: GET_STOCK_OBJECT_FLAGS) -> HGDIOBJ;
        fn SetDCBrushColor(context: HDC, color: COLORREF) -> COLORREF;
    }
    "dwmapi.dll" {
        fn DwmSetWindowAttribute(
            window: HWND, what: DWMWINDOWATTRIBUTE, value: *const c_void, size: u32,
        ) -> HRESULT as Result<()>;
    }
}
