//! The Win32 window: its class, its messages, and the calls of its app.

mod drawing;
mod keys;
mod menus;
mod pointer;

use crate::size;
use drawing::{
    await_rest, change_device, described, described_frame, do_act, paint, tell_of_device, viewport,
};
use keys::finish_composition;
use pointer::{is_pointer_hidden, mouse, move_pointer, shape_pointer, title_part};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, VecDeque};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::access::Access;
use crate::caret::Caret;
use crate::icon::{ICON, Icons};
use crate::keyboard::AltKey;
use crate::mouse::point;
use crate::platform::WindowsPlatform;
use crate::render::Renderer;
use crate::{checks, device, keyboard, title_bar, wide};
use bracefly_core::access::Act;
use bracefly_core::composition::Composition;
use bracefly_core::gesture::DoublePress;
use bracefly_core::theme::Appearance;
use bracefly_core::ui::{
    App, BarMenu, Event, MenuEntry, Modifiers, MouseAction, Placement, Platform, Style,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect, ValidateRect};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetFocus};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HTCAPTION, HTCLIENT, HWND_BOTTOM, IDC_ARROW, KillTimer, LoadCursorW,
    LoadIconW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SHOW_WINDOW_CMD,
    SIZE_MINIMIZED, SM_CXDOUBLECLK, SM_CYDOUBLECLK, SW_HIDE, SW_SHOWMAXIMIZED, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW,
    SetWindowPlacement, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, WINDOWPLACEMENT, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION,
    WM_ERASEBKGND, WM_GETOBJECT, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_REQUEST,
    WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE,
    WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSEMOVE, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_PAINT, WM_QUERYENDSESSION, WM_RBUTTONDOWN,
    WM_SETCURSOR, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCHAR, WM_SYSCOMMAND, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_THEMECHANGED, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
};
use windows::core::{Error, PCWSTR, Result, w};

/// The name of the window class of Bracefly.
pub(crate) const CLASS_NAME: PCWSTR = w!("Bracefly");

/// Whether a check runs (`BRACEFLY_CAPTURE`): the windows then open behind
/// all others and do not take the focus, so that they cover nothing and the
/// keys of the person at the computer stay with the program they type into;
/// the check reaches the windows only through posted messages, and nobody
/// answers a box.
pub(crate) fn quiet() -> bool {
    std::env::var_os("BRACEFLY_CAPTURE").is_some()
}

/// Whether any check runs, also one with real keys: it has a session of its own
/// (`BRACEFLY_SESSION`). Only then the window answers the messages that are for
/// checks, because every program of the user can send any message.
fn is_checked() -> bool {
    quiet() || std::env::var_os("BRACEFLY_SESSION").is_some()
}

/// The message that brings what a program asks a part of the window to do through UI
/// Automation; `lparam` holds it in a box.
pub(crate) const ACCESS_ACT: u32 = WM_APP + 13;

/// The message that asks for a new description of the window, which the call waits for.
pub(crate) const ACCESS_REFRESH: u32 = WM_APP + 14;

/// The message that asks a window started with `BRACEFLY_CAPTURE_WAIT` to
/// capture its next frame, for checks that post keys to the window first.
const CAPTURE_REQUEST: u32 = WM_APP + 1;

/// The message that runs a command in a check, because posted key messages
/// cannot hold Control for `GetKeyState`; `wparam` is the number of the command
/// in [`checks`].
const COMMAND_REQUEST: u32 = WM_APP + 2;

/// The message that sets the modifiers of the mouse messages that follow, in
/// a check, because posted mouse messages cannot hold Alt for `GetKeyState`;
/// `wparam` adds 1 for Shift, 2 for Control and 4 for Alt, and 0 ends it.
const MODIFIERS_REQUEST: u32 = WM_APP + 3;

/// The message that hands the window the event of a task that ran in the
/// background; `lparam` holds the boxed event.
pub(crate) const BACKGROUND_DONE: u32 = WM_APP + 4;

/// The message that a new window posts itself, so that its app starts once
/// the call that opened it has ended.
const STARTED: u32 = WM_APP + 5;

/// The message that closes every window after asking each, for Quit.
pub(crate) const QUIT_REQUEST: u32 = WM_APP + 6;

/// The message that hands a window the events it got while another
/// window's app was busy.
const DRAIN_REQUEST: u32 = WM_APP + 7;

/// The message that a window posts itself to open a context menu once the
/// call of its app has ended, so that it draws and saves while the menu is
/// open; `lparam` holds the boxed [`Menu`]. The number before it is that of
/// the paths of a later start.
pub(crate) const MENU_REQUEST: u32 = WM_APP + 9;

/// The message by which the thread that made the hardware device tells that it
/// is done.
const DEVICE_READY: u32 = WM_APP + 10;

/// The message that makes the graphics device of a window count as lost, in a
/// check, because only its driver can end one.
const DEVICE_LOST: u32 = WM_APP + 11;

/// The message that a window posts itself to open the menus of its title bar,
/// for the same reason; `lparam` holds the boxed [`Menus`].
pub(crate) const MENU_BAR_REQUEST: u32 = WM_APP + 12;

/// The entries of a context menu, and where it opens, in physical pixels of
/// the client area.
pub(crate) type Menu = (Vec<MenuEntry>, (f32, f32));

/// The menus of the title bar, the one that opens first, and whether a key
/// asked for it.
pub(crate) type Menus = (Vec<BarMenu>, usize, bool);

/// The message that tells that the pointer left the window, once after it was
/// asked for (`WM_MOUSELEAVE`). The bindings have it with the common
/// controls, of which the editor uses nothing.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// The same for the frame, to which the buttons in the title bar belong
/// (`WM_NCMOUSELEAVE`).
const WM_NCMOUSELEAVE: u32 = 0x02A2;

/// The timer that wakes the app at the time it asked for, such as for automatic
/// saving.
pub(crate) const WAKE_TIMER: usize = 1;

thread_local! {
    /// The open windows of the editor with the numbers of their apps, for
    /// raising a window and for Quit.
    static WINDOWS: RefCell<Vec<(HWND, u64)>> = const { RefCell::new(Vec::new()) };
    /// Whether an app is busy in a call, in any window. The apps of the windows
    /// share their documents, so while one call may show a modal dialog, whose
    /// message loop reaches every window, every window's app is left alone.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// What later starts ask for and no window has taken yet, because an app is
    /// busy.
    static REQUESTS: RefCell<VecDeque<crate::ipc::Request>> =
        const { RefCell::new(VecDeque::new()) };
    /// Whether a window was to be drawn while an app was busy.
    static IS_FRAME_DUE: Cell<bool> = const { Cell::new(false) };
    /// The timer that waits for the windows to be at rest; zero while none
    /// runs.
    static REST_TIMER: Cell<usize> = const { Cell::new(0) };
}

/// The state of the window, owned by the window from `WM_NCCREATE` to
/// `WM_NCDESTROY` through its user data.
struct State {
    /// The window itself.
    window: HWND,
    renderer: Option<Renderer>,
    /// The icons in the sizes of its screen.
    icons: Option<Icons>,
    app: Box<dyn App>,
    /// The title that the window shows.
    title: String,
    /// How the app wants to look, kept for when the app is busy.
    style: Style,
    size: (u32, u32),
    /// The first half of a surrogate pair from `WM_CHAR`.
    high_surrogate: Option<u16>,
    /// Whether the capture waits for [`CAPTURE_REQUEST`].
    capture_waits: bool,
    /// Whether Windows has said that the program ends.
    has_ended: bool,
    /// What an input method composes.
    composed: Option<Composition>,
    /// What screen readers know of the window.
    access: Access,
    /// The events that came while an app was busy, such as the end of a
    /// save in the background, for when the apps are free again.
    deferred: Vec<Event>,
    /// Whether the app waits for its start, which comes once no call runs.
    unstarted: bool,
    /// Where to save the first frame as a PNG before the window closes
    /// itself, from the environment variable `BRACEFLY_CAPTURE`, for checks.
    capture: Option<std::path::PathBuf>,
    /// The time and place of the last press of the left button, and how many
    /// presses came in a row, for double and triple clicks.
    last_click: Option<(i32, i32, i32)>,
    clicks: u32,
    /// Whether the left button went down in the window and is still held.
    /// The window has the mouse for that time.
    pressed: bool,
    /// Where the pointer is, as the app knows it; none outside of the
    /// window. A drag leaves it where the button went down.
    pointer: Option<(i32, i32)>,
    /// What Windows knows of the place of the cursor.
    caret: Caret,
    /// Control pressed twice and held, for adding cursors.
    double_control: DoublePress,
    /// Shift pressed twice, for Search Everywhere.
    double_shift: DoublePress,
    /// Whether the character message of the last key with Alt belongs to a
    /// shortcut, so that it does not reach the system menu with its beep.
    shortcut_char: bool,
    /// The modifiers of the mouse messages in a check (`MODIFIERS_REQUEST`).
    mouse_modifiers: Option<Modifiers>,
    /// Whether the last key went to the app as a key, so that the character
    /// that Windows makes of it as well means nothing.
    has_key: bool,
    /// Whether the last keys were those of a shortcut that the user looks for, so
    /// that they type nothing.
    was_looked_up: bool,
    /// Whether Alt is the Alt key alone, which opens the menus.
    alt: AltKey,
    /// The button of the title bar over which the left button of the mouse went
    /// down, as the system numbers them.
    title_button: Option<WPARAM>,
}

impl State {
    /// Whether a terminal has the keys.
    fn has_raw_keys(&self) -> bool {
        !BUSY.get() && self.app.has_raw_keys()
    }

    /// Whether the app waits for the keys of a shortcut.
    fn waits_for_keys(&self) -> bool {
        !BUSY.get() && self.app.waits_for_keys()
    }

    /// Light or dark: what the app wants, or else what the system has.
    fn appearance(&self) -> Appearance {
        let own = self.style.appearance;
        own.unwrap_or_else(crate::appearance::current)
    }

    /// Ends the gestures of the modifier keys: the mouse came in between, or
    /// the window lost the keys.
    fn end_gestures(&mut self) {
        self.double_control = DoublePress::default();
        self.double_shift = DoublePress::default();
    }

    /// Notes that a button of the mouse went down, which is something else
    /// than a modifier key alone.
    fn press_button(&mut self) {
        self.end_gestures();
        self.alt.press_button();
    }

    /// Counts a press of the left button at `time` and `x`, `y`: one more
    /// than the last when it comes within the system's double-click time and
    /// rectangle, otherwise one.
    fn count_click(&mut self, time: i32, x: i32, y: i32) -> u32 {
        // SAFETY: plain queries of system settings.
        let (limit, width, height) = unsafe {
            (
                GetDoubleClickTime(),
                GetSystemMetrics(SM_CXDOUBLECLK),
                GetSystemMetrics(SM_CYDOUBLECLK),
            )
        };
        let in_a_row = self.last_click.is_some_and(|(last, last_x, last_y)| {
            time.wrapping_sub(last).cast_unsigned() <= limit
                && (x - last_x).abs() <= width / 2
                && (y - last_y).abs() <= height / 2
        });
        self.clicks = if in_a_row { self.clicks + 1 } else { 1 };
        self.last_click = Some((time, x, y));
        self.clicks
    }
}

/// Opens the windows of `windows`, each showing its app, at its place or where
/// the system puts a new window, the last in front, and runs the message loop
/// until the last window is closed. Each window asks its app for a frame
/// whenever it has to be drawn and hands it its events.
///
/// # Errors
///
/// If the window class cannot be registered, or the windows or their
/// renderers cannot be created.
pub fn run(
    windows: Vec<(Box<dyn App>, Option<Placement>)>,
    channel: Option<crate::ipc::Channel>,
) -> Result<()> {
    let result = run_windows(windows, channel);
    device::end();
    result
}

/// Does the work of [`run`], which lets go of the graphics devices after it.
fn run_windows(
    windows: Vec<(Box<dyn App>, Option<Placement>)>,
    channel: Option<crate::ipc::Channel>,
) -> Result<()> {
    // SAFETY: the calls follow the Win32 contract for windows on this thread:
    // the class is registered with a window procedure that lives for the
    // whole program, and the windows hand their states to the procedure.
    unsafe {
        // The system's dialogs are COM objects of this thread.
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size::<WNDCLASSEXW>(),
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_procedure),
            hInstance: instance.into(),
            // Until the window has icons in the sizes of its screen. A program
            // without the resource, such as a test, has the system's icon.
            hIcon: LoadIconW(Some(instance.into()), ICON).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&raw const class) == 0 {
            return Err(Error::from_thread());
        }
        let count = windows.len();
        // A check captures the window in front, which opens last.
        let capture = std::env::var_os("BRACEFLY_CAPTURE").map(std::path::PathBuf::from);
        for (index, (app, placement)) in windows.into_iter().enumerate() {
            let capture = if index + 1 == count {
                capture.clone()
            } else {
                None
            };
            create_window(app, placement, capture)?;
        }
        // Later starts hand their paths to this editor once its windows stand.
        if let Some(channel) = channel {
            crate::ipc::serve(channel);
        }
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
    // A start that no window took becomes the editor itself.
    REQUESTS.take().clear();
    Ok(())
}

/// Opens a window that shows `app`, at `placement` or where the system puts
/// a new window; with `capture`, its first frame is saved there for a check.
/// The app starts through a message, after any call that runs now.
///
/// # Safety
///
/// Must run on the thread of the windows, after the class is registered.
pub(crate) unsafe fn create_window(
    app: Box<dyn App>,
    placement: Option<Placement>,
    capture: Option<std::path::PathBuf>,
) -> Result<HWND> {
    let id = app.window_id();
    let title = app.title();
    let wide_title = wide(&title);
    let mut state = Some(Box::new(State {
        window: HWND::default(),
        renderer: None,
        icons: None,
        style: app.style(),
        app,
        title,
        size: (0, 0),
        high_surrogate: None,
        capture_waits: capture.is_some() && std::env::var_os("BRACEFLY_CAPTURE_WAIT").is_some(),
        has_ended: false,
        composed: None,
        access: Access::default(),
        deferred: Vec::new(),
        unstarted: true,
        capture,
        last_click: None,
        clicks: 0,
        pressed: false,
        pointer: None,
        caret: Caret::default(),
        double_control: DoublePress::default(),
        double_shift: DoublePress::default(),
        shortcut_char: false,
        has_key: false,
        was_looked_up: false,
        mouse_modifiers: None,
        alt: AltKey::default(),
        title_button: None,
    }));
    // SAFETY: the title and the state outlive `CreateWindowExW`. The window takes
    // the state as it begins, and one that ends before it stands frees it; what
    // no window took goes at the end of this function.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let extended = if quiet() {
            WS_EX_NOACTIVATE
        } else {
            WINDOW_EX_STYLE::default()
        };
        let window = CreateWindowExW(
            extended,
            CLASS_NAME,
            PCWSTR(wide_title.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance.into()),
            Some((&raw mut state).cast_const().cast()),
        )?;
        let shown = state_of(window)
            .map_or_else(|| Err(Error::from_thread()), |state| show(state, placement));
        if let Err(error) = shown {
            // It would stay unseen, and its app with it.
            let _ = DestroyWindow(window);
            return Err(error);
        }
        WINDOWS.with(|windows| windows.borrow_mut().push((window, id)));
        crate::ipc::set_target(Some(window));
        // Files dropped onto the window open in it.
        DragAcceptFiles(window, true);
        let _ = PostMessageW(Some(window), STARTED, WPARAM(0), LPARAM(0));
        Ok(window)
    }
}

/// Gives a new window what it draws with, and shows it at `placement` or where
/// the system has put it.
///
/// # Safety
///
/// `state` must be the live state of a window that no message reaches yet but
/// those of its making.
unsafe fn show(state: *mut State, placement: Option<Placement>) -> Result<()> {
    // SAFETY: the caller guarantees that `state` is live; it is used here only
    // between messages.
    unsafe {
        let window = (*state).window;
        // The title bar and the menus follow light or dark.
        crate::appearance::style_frame_and_menus(window, (*state).appearance());
        // The window shows once it can draw, so that it stands empty as shortly
        // as it can.
        let mut renderer = Renderer::new(window)?;
        renderer.choose_fonts(&(*state).style);
        (*state).renderer = Some(renderer);
        let quiet = quiet();
        if let Some(place) = placement {
            let how = if quiet {
                SW_HIDE
            } else if place.maximized {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNORMAL
            };
            // A window that comes to a screen with another scale takes the size
            // that the system suggests for that. So it goes there unseen first
            // and has its own size when it shows.
            place_window(window, place, SW_HIDE);
            place_window(window, place, how);
        }
        (*state).icons = Some(Icons::of(window));
        if quiet {
            let show = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, show);
        } else if placement.is_none() {
            let _ = ShowWindow(window, SW_SHOWNORMAL);
        }
        let mut client = RECT::default();
        GetClientRect(window, &raw mut client)?;
        let size = (
            u32::try_from(client.right - client.left).unwrap_or(0),
            u32::try_from(client.bottom - client.top).unwrap_or(0),
        );
        if let Some(renderer) = (*state).renderer.as_mut() {
            renderer.resize(size.0, size.1);
        }
        (*state).size = size;
    }
    Ok(())
}

/// Puts `window` to `place` and shows it as `how` says. The system moves one
/// that would lie off every screen back onto one.
fn place_window(window: HWND, place: Placement, how: SHOW_WINDOW_CMD) {
    let width = i32::try_from(place.width).unwrap_or(800);
    let height = i32::try_from(place.height).unwrap_or(600);
    let place = WINDOWPLACEMENT {
        length: size::<WINDOWPLACEMENT>(),
        showCmd: u32::try_from(how.0).unwrap_or_default(),
        rcNormalPosition: RECT {
            left: place.x,
            top: place.y,
            right: place.x.saturating_add(width),
            bottom: place.y.saturating_add(height),
        },
        ..WINDOWPLACEMENT::default()
    };
    // SAFETY: a window of this thread and a structure that says its size.
    unsafe {
        let _ = SetWindowPlacement(window, &raw const place);
    }
}

/// A message to a window, as Windows hands it over.
#[derive(Clone, Copy)]
struct Message {
    window: HWND,
    code: u32,
    wparam: WPARAM,
    lparam: LPARAM,
}

impl Message {
    /// Leaves it to the system.
    ///
    /// # Safety
    ///
    /// It is the one that is being handled.
    unsafe fn default(self) -> LRESULT {
        // SAFETY: as the caller says.
        unsafe { DefWindowProcW(self.window, self.code, self.wparam, self.lparam) }
    }
}

/// The window procedure of the main window.
extern "system" fn window_procedure(
    window: HWND,
    code: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let message = Message {
        window,
        code,
        wparam,
        lparam,
    };
    // SAFETY: Windows calls this procedure with a valid window handle and the
    // parameters of the message. The user data holds the state pointer from
    // `WM_NCCREATE` until `WM_NCDESTROY` frees it, and no other reference to
    // the state is alive while a message is handled.
    unsafe {
        if code == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            let given = create.lpCreateParams.cast::<Option<Box<State>>>();
            if let Some(mut state) = given.as_mut().and_then(Option::take) {
                state.window = window;
                SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(state) as isize);
            }
            return message.default();
        }
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut State;
        if state.is_null() {
            return message.default();
        }
        match code {
            // A minimized window reports a size of nothing. It keeps its
            // size, because what happens in it meanwhile, such as a file
            // that changed or the results of a search, is laid out for it.
            WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => LRESULT(0),
            WM_SIZE => {
                let size = (
                    u32::try_from(lparam.0 & 0xFFFF).unwrap_or(0),
                    u32::try_from((lparam.0 >> 16) & 0xFFFF).unwrap_or(0),
                );
                (*state).size = size;
                let _ = InvalidateRect(Some(window), None, false);
                if let Some(renderer) = (*state).renderer.as_mut() {
                    renderer.resize(size.0, size.1);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(window), None);
                paint(state);
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => keys::down(state, message),
            WM_KEYUP | WM_SYSKEYUP => keys::up(state, message),
            WM_SYSCOMMAND if (*state).alt.stops(wparam, lparam) => LRESULT(0),
            // F10 and Alt alone ask for the menus, which the title bar has;
            // Alt+Space for the menu of the system.
            WM_SYSCOMMAND if keyboard::asks_for_menu(wparam, lparam) => {
                dispatch(state, &Event::MenuKey);
                LRESULT(0)
            }
            WM_NCCALCSIZE => title_bar::client_area(window, wparam, lparam),
            WM_NCHITTEST => title_bar::hit(window, wparam, lparam, |at| title_part(state, at)),
            WM_NCMOUSEMOVE => pointer::move_over_frame(state, message),
            WM_NCMOUSELEAVE => {
                if (*state).pointer.take().is_some() {
                    dispatch(state, &Event::Pointer(None));
                }
                message.default()
            }
            // The system would draw its own button over that of the title bar.
            // What it is for comes when the button of the mouse goes up over
            // it again.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if title_bar::is_button(wparam) => {
                (*state).press_button();
                (*state).title_button = Some(wparam);
                LRESULT(0)
            }
            WM_NCLBUTTONDOWN => {
                (*state).press_button();
                (*state).title_button = None;
                message.default()
            }
            // The menu of the system for the window opens over the title bar as
            // over that of any other one.
            WM_NCRBUTTONDOWN if wparam.0 == HTCAPTION as usize => {
                (*state).press_button();
                LRESULT(0)
            }
            WM_NCRBUTTONUP if wparam.0 == HTCAPTION as usize => {
                if !BUSY.get() && !quiet() {
                    title_bar::window_menu(window, lparam);
                }
                LRESULT(0)
            }
            WM_NCLBUTTONUP if title_bar::is_button(wparam) => {
                if (*state).title_button.take() == Some(wparam) {
                    title_bar::press(window, wparam);
                }
                LRESULT(0)
            }
            // The character of a shortcut with Alt, such as the J of Alt+J,
            // would ring the bell of the missing menu.
            WM_SYSCHAR if (*state).shortcut_char => {
                (*state).shortcut_char = false;
                LRESULT(0)
            }
            WM_SYSCHAR if wparam.0 != usize::from(b' ') && (*state).has_raw_keys() => {
                keys::raw_character(state, message)
            }
            WM_CHAR => keys::character(state, message),
            WM_GETOBJECT => {
                let describe = || described(state);
                let answer = (*state).access.answer(window, (wparam, lparam), describe);
                answer.unwrap_or_else(|| message.default())
            }
            ACCESS_REFRESH => {
                if let Some((mut frame, area)) = described_frame(state)
                    && let Some(renewed) = (*state).access.renew(&mut frame, area)
                {
                    renewed.tell(GetFocus() == window);
                }
                LRESULT(0)
            }
            ACCESS_ACT => {
                if let Some(act) = opened::<Act>(code, lparam) {
                    do_act(state, act);
                }
                LRESULT(0)
            }
            // The editor shows itself what an input method composes, and Windows the
            // rest.
            WM_IME_SETCONTEXT => {
                DefWindowProcW(window, code, wparam, crate::ime::without_own_window(lparam))
            }
            WM_IME_STARTCOMPOSITION => LRESULT(0),
            WM_IME_COMPOSITION => keys::compose(state, message),
            WM_IME_ENDCOMPOSITION => {
                (*state).composed = None;
                dispatch(state, &Event::Composition(None));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => pointer::press(state, message),
            WM_MOUSEMOVE => {
                if (*state).pressed {
                    mouse(state, MouseAction::Drag, point(lparam));
                } else {
                    move_pointer(state, point(lparam), false);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => pointer::release(state, message),
            WM_CAPTURECHANGED => pointer::lose_mouse(state, message),
            WM_MBUTTONDOWN => pointer::press_middle(state, message),
            // The system makes the request for the menu of it at its release.
            WM_RBUTTONDOWN => {
                (*state).press_button();
                message.default()
            }
            WM_XBUTTONDOWN => pointer::press_thumb(state, message),
            // Left to the system it would become another request to go back
            // or forward (`WM_APPCOMMAND`).
            WM_XBUTTONUP => LRESULT(1),
            WM_MOUSELEAVE => {
                (*state).pointer = None;
                dispatch(state, &Event::Pointer(None));
                LRESULT(0)
            }
            WM_SETCURSOR if u32::try_from(lparam.0 & 0xFFFF) == Ok(HTCLIENT) => {
                pointer::show_pointer(state, message)
            }
            WM_CONTEXTMENU => pointer::ask_for_menu(state, message),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => pointer::turn_wheel(state, message),
            COMMAND_REQUEST if is_checked() => {
                let command = checks::command(wparam.0);
                if let Some(command) = command {
                    dispatch(state, &Event::Command(command));
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == WAKE_TIMER => {
                let _ = KillTimer(Some(window), WAKE_TIMER);
                dispatch(state, &Event::Tick);
                LRESULT(0)
            }
            DEVICE_READY => {
                device::receive();
                await_rest(true);
                LRESULT(0)
            }
            DEVICE_LOST if is_checked() => {
                if let Some(renderer) = (*state).renderer.as_ref() {
                    renderer.give_up();
                }
                let _ = InvalidateRect(Some(window), None, false);
                LRESULT(0)
            }
            // The driver of the graphics card may have gone or come back, as at
            // its update: the next frame finds out.
            WM_DISPLAYCHANGE => {
                device::look_again();
                let _ = InvalidateRect(Some(window), None, false);
                message.default()
            }
            BACKGROUND_DONE => {
                // SAFETY: a background thread boxed an event with this message.
                if let Some(event) = opened::<Event>(code, lparam) {
                    dispatch(state, &event);
                }
                LRESULT(0)
            }
            MENU_REQUEST => menus::open_menu(state, message),
            MENU_BAR_REQUEST => menus::open_menu_bar(state, message),
            WM_ACTIVATE => {
                // The low word is WA_INACTIVE (0) when the window loses the
                // activation, for automatic saving.
                let active = wparam.0 & 0xFFFF != 0;
                (*state).end_gestures();
                dispatch(state, &Event::Focus(active));
                message.default()
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                if code == WM_KILLFOCUS {
                    finish_composition(state);
                }
                (*state).caret.have_keys(window, code == WM_SETFOCUS);
                if code == WM_SETFOCUS {
                    (*state).access.got_keys();
                }
                LRESULT(0)
            }
            WM_IME_REQUEST
                if (*state)
                    .caret
                    .answer(window, wparam, lparam, (*state).composed.as_ref()) =>
            {
                LRESULT(1)
            }
            MODIFIERS_REQUEST if is_checked() => {
                let bits = wparam.0;
                (*state).mouse_modifiers = (bits != 0).then_some(Modifiers {
                    shift: bits & 1 != 0,
                    control: bits & 2 != 0,
                    alt: bits & 4 != 0,
                });
                LRESULT(0)
            }
            WM_CLOSE => {
                if (*state).has_ended || may_close(state, Leave::Window) {
                    let _ = DestroyWindow(window);
                }
                LRESULT(0)
            }
            // The user signs out or turns the computer off, which ends the
            // program without closing its windows: each is asked as when it
            // closes, and one that stays holds the end up.
            WM_QUERYENDSESSION => LRESULT(isize::from(may_close(state, Leave::Session))),
            // Every window agreed; the program ends once each has answered
            // this. An installer that has to replace the program closes the
            // windows after it.
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    (*state).has_ended = true;
                    call_app(state, |app, platform| {
                        app.session_ends(platform);
                        false
                    });
                }
                LRESULT(0)
            }
            STARTED | DRAIN_REQUEST => {
                drain(state);
                LRESULT(0)
            }
            WM_DROPFILES => drop_files(state, message),
            crate::ipc::OPEN_REQUEST => {
                // SAFETY: the thread of the pipe boxed a request with this
                // message.
                let request = opened::<crate::ipc::Request>(code, lparam);
                REQUESTS.with_borrow_mut(|requests| requests.extend(request));
                drain(state);
                wake_waiting();
                LRESULT(0)
            }
            QUIT_REQUEST => {
                quit_all();
                LRESULT(0)
            }

            CAPTURE_REQUEST if is_checked() => {
                (*state).capture_waits = false;
                let _ = InvalidateRect(Some(window), None, false);
                LRESULT(0)
            }
            // The renderer covers the whole window; erasing it first would
            // only flicker.
            WM_ERASEBKGND => {
                if !(*state)
                    .renderer
                    .as_ref()
                    .is_some_and(|renderer| renderer.has_shown)
                {
                    let context = HDC(wparam.0 as *mut _);
                    crate::appearance::fill(window, context, (*state).appearance());
                }
                LRESULT(1)
            }
            WM_DPICHANGED => change_scale(state, message),
            WM_DESTROY => go_away(state, message),
            WM_NCDESTROY => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(state));
                message.default()
            }
            WM_SETTINGCHANGE => follow_setting(state, message),
            // Another theme, as when a scheme of high contrast comes or goes,
            // which has menus of its own.
            WM_THEMECHANGED => {
                crate::appearance::style_frame_and_menus(window, (*state).appearance());
                message.default()
            }
            _ => message.default(),
        }
    }
}

/// Files were dropped on the window.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn drop_files(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, .. } = message;
        let drop = HDROP(wparam.0 as *mut std::ffi::c_void);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut paths = Vec::new();
        for index in 0..count {
            let length = DragQueryFileW(drop, index, None) as usize;
            let mut name = vec![0_u16; length + 1];
            DragQueryFileW(drop, index, Some(&mut name));
            paths.push(PathBuf::from(std::ffi::OsString::from_wide(
                &name[..length],
            )));
        }
        DragFinish(drop);
        dispatch(state, &Event::Dropped(paths));
        LRESULT(0)
    }
}

/// The window is on a screen with another scale.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn change_scale(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        let suggested = &*(lparam.0 as *const RECT);
        let _ = SetWindowPos(
            window,
            None,
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // One that keeps its size gets no message that it is to draw.
        let _ = InvalidateRect(Some(window), None, false);
        // The old ones go once the window has the new ones.
        let icons = Icons::of(window);
        (*state).icons = Some(icons);
        LRESULT(0)
    }
}

/// The window goes away: its app learns it, and the editor ends with its last
/// window.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn go_away(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, .. } = message;
        (*state).access.close(window);
        // The app learns that its window is gone; the editor ends with its last
        // window.
        call_app(state, |app, platform| {
            app.closed(platform);
            false
        });
        crate::watch::set(window, &[]);
        let left = WINDOWS.with(|windows| {
            let mut windows = windows.borrow_mut();
            windows.retain(|(known, _)| *known != window);
            crate::ipc::set_target(windows.first().map(|(other, _)| *other));
            windows.len()
        });
        // What a later start asked of this window is for another one.
        let requests = crate::ipc::waiting_for(window);
        REQUESTS.with_borrow_mut(|known| known.extend(requests));
        wake_waiting();
        if left == 0 {
            PostQuitMessage(0);
        }
        LRESULT(0)
    }
}

/// A setting of the system changed. For light and dark every window that follows the
/// system takes the new palette and title bar.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn follow_setting(_state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message {
            window: _, lparam, ..
        } = message;
        // Light or dark changed: every window that follows the system takes the
        // new palette and title bar.
        let area = lparam.0 as *const u16;
        let immersive = !area.is_null()
            && PCWSTR(area)
                .to_string()
                .is_ok_and(|text| text == "ImmersiveColorSet");
        if immersive && crate::appearance::refresh() {
            for known in open_windows() {
                if let Some(other) = state_of(known) {
                    crate::appearance::style_frame_and_menus(known, (*other).appearance());
                    let _ = InvalidateRect(Some(known), None, false);
                }
            }
        }
        message.default()
    }
}

/// The open windows.
pub(crate) fn open_windows() -> Vec<HWND> {
    WINDOWS.with(|windows| windows.borrow().iter().map(|(window, _)| *window).collect())
}

/// The state of `window`, one of [`open_windows`], which lives until the window
/// closes.
fn state_of(window: HWND) -> Option<*mut State> {
    // SAFETY: a window of this thread; its user data is its live state or null.
    let state = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *mut State;
    (!state.is_null()).then_some(state)
}

/// The open window whose app has the number `id`.
pub(crate) fn window_of(id: u64) -> Option<HWND> {
    WINDOWS.with(|windows| {
        let windows = windows.borrow();
        let found = windows.iter().find(|(_, known)| *known == id);
        found.map(|(window, _)| *window)
    })
}

/// The windows are at rest: takes the next step to the hardware device.
unsafe extern "system" fn at_rest(_window: HWND, _message: u32, timer: usize, _time: u32) {
    // SAFETY: the timer of this thread that has just run out.
    unsafe {
        let _ = KillTimer(None, timer);
    }
    REST_TIMER.set(0);
    // No window can draw while an app is busy; the next frame waits anew.
    if device::step(tell_of_device) && !BUSY.get() {
        change_device();
    }
}

/// Hands `event` to the app and asks for a new frame if it changed anything.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn dispatch(state: *mut State, event: &Event) {
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        if event.ends_composition() {
            finish_composition(state);
        }
        // A modal dialog of an app runs its own message loop; the event waits,
        // so that the end of a save or a chosen menu entry is not lost. So does
        // a key that comes before the message that starts the app: the file it
        // is typed into is read by the start.
        if BUSY.get() || (*state).unstarted {
            (*state).deferred.push(event.clone());
        } else if let Some(size) = viewport(state) {
            call_app(state, |app, platform| app.handle(event, &size, platform));
        }
        if !BUSY.get() {
            drain(state);
            wake_waiting();
        }
    }
}

/// Starts the app of a window if it waits for that, and hands it the
/// events that came before or while an app was busy, in their order, and then
/// what later starts ask for. All of that waits until the window can draw.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn drain(state: *mut State) {
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        if (*state).unstarted && !BUSY.get() && (*state).renderer.is_some() {
            (*state).unstarted = false;
            call_app(state, |app, platform| app.started(platform));
            let _ = InvalidateRect(Some((*state).window), None, false);
        }
        while !BUSY.get()
            && !(*state).deferred.is_empty()
            && let Some(size) = viewport(state)
        {
            let event = (*state).deferred.remove(0);
            call_app(state, |app, platform| app.handle(&event, &size, platform));
        }
        while !BUSY.get()
            && let Some(size) = viewport(state)
            && let Some(request) = REQUESTS.with_borrow_mut(VecDeque::pop_front)
        {
            let (paths, wait) = request.taken();
            let event = Event::OpenPaths {
                paths,
                wait,
                routed: false,
            };
            call_app(state, |app, platform| app.handle(&event, &size, platform));
        }
    }
}

/// Asks the windows that wait for their start or hold events of a busy
/// time to take them, through their message queues, and one of them to take
/// what later starts ask for.
fn wake_waiting() {
    let mut has_requests = REQUESTS.with_borrow(|requests| !requests.is_empty());
    for window in open_windows() {
        let takes = std::mem::take(&mut has_requests);
        // SAFETY: a window of this thread with its live state.
        unsafe {
            if state_of(window)
                .is_some_and(|state| takes || (*state).unstarted || !(*state).deferred.is_empty())
            {
                let _ = PostMessageW(Some(window), DRAIN_REQUEST, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Quit: asks every window's app as its close button does, and closes them all
/// when none was cancelled.
fn quit_all() {
    let windows = open_windows();
    for &window in &windows {
        // SAFETY: a window of this thread with its live state.
        if state_of(window).is_some_and(|state| unsafe { !may_close(state, Leave::Window) }) {
            return;
        }
    }
    for window in windows {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = DestroyWindow(window);
        }
    }
}

/// Hands `event` to the window procedure of `window` through its message
/// queue, from any thread.
pub(crate) fn post_event(window: HWND, event: Event) {
    post_box(window, BACKGROUND_DONE, event);
}

/// The boxes that are on the way, each with its message and its address. Every program of
/// the user can send any message with any number, and only one of these is an address.
static BOXES: Mutex<BTreeSet<(u32, isize)>> = Mutex::new(BTreeSet::new());

fn boxes() -> MutexGuard<'static, BTreeSet<(u32, isize)>> {
    BOXES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Posts `message` to `window` with `content` in a box, which whoever handles
/// the message takes with [`opened`]; returns whether it is on the way. When
/// the window is gone, the content goes here.
pub(crate) fn post_box<T: Send>(window: HWND, message: u32, content: T) -> bool {
    let content = Box::into_raw(Box::new(content));
    let own = (message, content as isize);
    boxes().insert(own);
    // SAFETY: whoever handles the message frees the box.
    let sent = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(own.1)) };
    if sent.is_err() && boxes().remove(&own) {
        // SAFETY: nobody else knows of the box.
        drop(unsafe { Box::from_raw(content) });
    }
    sent.is_ok()
}

/// The content of the box that came as `lparam` with `message`; `None` when nobody
/// here has sent it.
///
/// # Safety
///
/// What [`post_box`] sends with `message` must be a `T`.
pub(crate) unsafe fn opened<T: Send>(message: u32, lparam: LPARAM) -> Option<T> {
    let is_own = boxes().remove(&(message, lparam.0));
    // SAFETY: the box was made for this message and belongs to nobody else since it was
    // taken from the list.
    is_own.then(|| *unsafe { Box::from_raw(lparam.0 as *mut T) })
}

/// Calls the app with the services of the window while the window counts as
/// busy, then shows the app's title and style and asks for a new frame if the
/// call says so. A call while the app is busy is dropped.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn call_app(state: *mut State, call: impl FnOnce(&mut dyn App, &mut dyn Platform) -> bool) {
    // SAFETY: the caller guarantees that `state` is live; while the app is
    // busy, no other call reaches it, so the reference to it is the only one.
    unsafe {
        if BUSY.get() {
            return;
        }
        BUSY.set(true);
        let window = (*state).window;
        let mut platform = WindowsPlatform { window };
        let redraw = call(&mut *(*state).app, &mut platform);
        BUSY.set(false);
        if IS_FRAME_DUE.take() {
            for due in open_windows() {
                let _ = InvalidateRect(Some(due), None, false);
            }
        }
        let title = (*state).app.title();
        if title != (*state).title {
            let _ = SetWindowTextW(window, PCWSTR(wide(&title).as_ptr()));
            (*state).title = title;
        }
        let style = (*state).app.style();
        let is_new = style != (*state).style;
        if is_new {
            if !style.has_fonts_of(&(*state).style)
                && let Some(renderer) = (*state).renderer.as_mut()
            {
                renderer.choose_fonts(&style);
            }
            (*state).style = style;
            crate::appearance::style_frame_and_menus(window, (*state).appearance());
        }
        if redraw || is_new {
            let _ = InvalidateRect(Some(window), None, false);
            // What lies under a pointer at rest may have changed.
            if let Some(at) = (*state).pointer
                && !is_pointer_hidden()
            {
                shape_pointer(state, at);
            }
        }
    }
}

/// What an app is asked about.
#[derive(Clone, Copy)]
enum Leave {
    /// The user closes its window, or all of them.
    Window,
    /// Windows ends the session of the user.
    Session,
}

/// Asks the app whether its window may close; no while the app is busy, such
/// as with a dialog. One that stays is drawn again, because the question can
/// have brought another tab to the front.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn may_close(state: *mut State, leave: Leave) -> bool {
    let mut may_close = false;
    // SAFETY: as the caller guarantees.
    unsafe {
        finish_composition(state);
        call_app(state, |app, platform| {
            may_close = match leave {
                Leave::Window => app.close_requested(platform),
                Leave::Session => app.may_session_end(platform),
            };
            !may_close
        });
    }
    // What came while a question was open.
    wake_waiting();
    may_close
}

#[cfg(test)]
mod tests {
    use super::{BACKGROUND_DONE, MENU_REQUEST, opened, post_box};
    use crate::hidden::HiddenWindow;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, PostMessageW};

    /// Every program of the user can send any message with any number, and the window would
    /// take it for an address.
    #[test]
    fn only_boxes_of_the_editor_itself_are_opened() {
        let window = HiddenWindow::new();
        let sent = |message: u32| {
            let mut found = MSG::default();
            // SAFETY: a window of this thread.
            let is_there = unsafe {
                PeekMessageW(&raw mut found, Some(window.0), message, message, PM_REMOVE)
            };
            assert!(is_there.as_bool());
            found.lParam
        };
        // SAFETY: a window of this thread, and every message of this kind holds a text.
        unsafe {
            for number in [0, 1, 0x1234, -1] {
                PostMessageW(Some(window.0), BACKGROUND_DONE, WPARAM(0), LPARAM(number))
                    .expect("sent");
                assert_eq!(
                    opened::<String>(BACKGROUND_DONE, sent(BACKGROUND_DONE)),
                    None
                );
            }
            assert!(post_box(window.0, BACKGROUND_DONE, "one".to_owned()));
            let own = sent(BACKGROUND_DONE);
            // Neither with another message nor a second time.
            assert_eq!(opened::<String>(MENU_REQUEST, own), None);
            assert_eq!(
                opened::<String>(BACKGROUND_DONE, own).as_deref(),
                Some("one")
            );
            assert_eq!(opened::<String>(BACKGROUND_DONE, own), None);
        }
        let gone = HiddenWindow::new().0;
        assert!(!post_box(gone, BACKGROUND_DONE, "two".to_owned()));
    }
}
