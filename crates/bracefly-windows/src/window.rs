//! The Win32 window: its class, its messages, and the calls of its app.

mod drawing;
mod keys;
mod menus;
mod messages;
mod pointer;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, VecDeque};
use std::io::{Error, Result};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use bracefly_core::composition::Composition;
use bracefly_core::gesture::DoublePress;
use bracefly_core::theme::Appearance;
use bracefly_core::ui::{
    App, BarMenu, Command, Event, Language, MenuEntry, Modifiers, Placement, Platform, Style,
};

use crate::access::Access;
use crate::caret::Caret;
use crate::icon::{ICON, Icons};
use crate::keyboard::AltKey;
use crate::platform::WindowsPlatform;
use crate::render::Renderer;
use crate::size;
use crate::win32::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, CoInitializeEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, DragAcceptFiles, DragFinish, DragQueryFileW, GWLP_USERDATA, GetClientRect,
    GetDoubleClickTime, GetMessageW, GetModuleHandleW, GetSystemMetrics, GetWindowLongPtrW, HDROP,
    HWND, HWND_BOTTOM, IDC_ARROW, InvalidateRect, KillTimer, LPARAM, LRESULT, LoadCursorW,
    LoadIconW, MSG, PCWSTR, PostMessageW, PostQuitMessage, RECT, RegisterClassExW, SHOW_WINDOW_CMD,
    SM_CXDOUBLECLK, SM_CYDOUBLECLK, SW_HIDE, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPlacement,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOWPLACEMENT,
    WM_APP, WM_CLOSE, WM_NCCREATE, WM_NCDESTROY, WNDCLASSEXW, WPARAM, WS_EX_NOACTIVATE,
    WS_OVERLAPPEDWINDOW, w,
};
use crate::{device, wide};
use drawing::{change_device, tell_of_device, viewport};
use keys::finish_composition;
use pointer::{is_pointer_hidden, shape_pointer};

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

/// What waits until no app is busy.
#[derive(Debug)]
enum Deferred {
    Event(Event),
    /// The keys of a shortcut, usually for this command. What they do is for the app to say,
    /// and otherwise they are this key.
    Shortcut(Command, Option<Event>),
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
    /// How the app wants to look and which language it speaks, kept for when the app is busy.
    style: Style,
    language: Language,
    size: (u32, u32),
    /// The first half of a surrogate pair from `WM_CHAR`.
    high_surrogate: Option<u16>,
    /// Whether the capture waits for [`CAPTURE_REQUEST`].
    capture_waits: bool,
    /// Whether Windows has said that the program ends.
    has_ended: bool,
    /// Whether the window closes once no call of an app runs any more.
    closes: bool,
    /// What an input method composes.
    composed: Option<Composition>,
    /// What screen readers know of the window.
    access: Access,
    /// What came while an app was busy, such as the end of a save in the background, for when
    /// the apps are free again.
    deferred: Vec<Deferred>,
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
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
        let instance = GetModuleHandleW(PCWSTR::null())?;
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
            return Err(Error::last_os_error());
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
        language: app.language(),
        app,
        title,
        size: (0, 0),
        high_surrogate: None,
        capture_waits: capture.is_some() && std::env::var_os("BRACEFLY_CAPTURE_WAIT").is_some(),
        has_ended: false,
        closes: false,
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
        let instance = GetModuleHandleW(PCWSTR::null())?;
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
        let shown = state_of(window).map_or_else(
            || Err(Error::last_os_error()),
            |state| show(state, placement),
        );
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
        if code == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(state));
            return message.default();
        }
        let answer = messages::of_the_keys(state, message)
            .or_else(|| messages::of_the_mouse(state, message))
            .or_else(|| messages::of_the_title_bar(state, message))
            .or_else(|| messages::of_the_window(state, message))
            .or_else(|| messages::of_the_editor(state, message));
        answer.unwrap_or_else(|| message.default())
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
        let count = DragQueryFileW(drop, u32::MAX, None, 0);
        let mut paths = Vec::new();
        for index in 0..count {
            let length = DragQueryFileW(drop, index, None, 0);
            let mut name = vec![0_u16; length as usize + 1];
            DragQueryFileW(drop, index, Some(name.as_mut_ptr()), length + 1);
            name.pop();
            paths.push(PathBuf::from(std::ffi::OsString::from_wide(&name)));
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
            (*state).deferred.push(Deferred::Event(event.clone()));
        } else if let Some(size) = viewport(state) {
            call_app(state, |app, platform| app.handle(event, &size, platform));
        }
        if !BUSY.get() {
            // The window is not done yet when the first events reach it, and a start can
            // show a box. The app starts with a message of its own.
            if !(*state).unstarted {
                drain(state);
            }
            wake_waiting();
        }
    }
}

/// Starts the app of a window if it waits for that, and hands it the
/// events that came before or while an app was busy, in their order, and then
/// what later starts ask for. All of that waits until the window can draw.
/// Returns whether the app got any of it.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn drain(state: *mut State) -> bool {
    let mut got_any = false;
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        if (*state).unstarted && !BUSY.get() && (*state).renderer.is_some() {
            (*state).unstarted = false;
            got_any = true;
            call_app(state, |app, platform| app.started(platform));
            let _ = InvalidateRect(Some((*state).window), None, false);
        }
        while !BUSY.get()
            && !(*state).deferred.is_empty()
            && let Some(size) = viewport(state)
        {
            let event = match (*state).deferred.remove(0) {
                Deferred::Event(event) => Some(event),
                Deferred::Shortcut(command, key) => {
                    let command = (*state).app.of_shortcut(command, true);
                    command.map(Event::Command).or(key)
                }
            };
            got_any = true;
            if let Some(event) = event {
                call_app(state, |app, platform| app.handle(&event, &size, platform));
            }
        }
        while !BUSY.get()
            && let Some(size) = viewport(state)
            && let Some(request) = REQUESTS.with_borrow_mut(VecDeque::pop_front)
        {
            got_any = true;
            let (paths, wait) = request.taken();
            let event = Event::OpenPaths {
                paths,
                wait,
                routed: false,
            };
            call_app(state, |app, platform| app.handle(&event, &size, platform));
        }
    }
    got_any
}

/// Asks the windows that wait for their start or hold events of a busy
/// time to take them, through their message queues, one of them to take
/// what later starts ask for, and those to close that could not before.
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
            if state_of(window).is_some_and(|state| std::mem::take(&mut (*state).closes)) {
                let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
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
        (*state).language = (*state).app.language();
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
    use crate::win32::{LPARAM, MSG, PM_REMOVE, PeekMessageW, PostMessageW, WPARAM};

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
