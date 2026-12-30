//! The mouse over a window and its title bar, and how the pointer looks.

use super::{BUSY, dispatch, drawing::viewport, quiet};
use super::{Message, State};
use crate::keyboard::modifiers;
use crate::mouse::{lines_of_a_notch, point, wheel};
use crate::size;
use crate::title_bar;
use bracefly_core::ui::{Command, Event, MouseAction, PointerShape, TitlePart};
use windows::Win32::Foundation::{LRESULT, POINT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursor, GetCursorPos, GetMessageTime, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZENS,
    IDC_SIZEWE, LoadCursorW, SPI_GETMOUSEVANISH, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetCursor,
    SystemParametersInfoW, WM_MOUSEHWHEEL, WM_MOUSEMOVE, XBUTTON1, XBUTTON2,
};
use windows::core::BOOL;

/// The left button goes down.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn press(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        (*state).press_button();
        (*state).title_button = None;
        let (x, y) = point(lparam);
        let clicks = (*state).count_click(GetMessageTime(), x, y);
        // The window keeps the mouse while the button is held, so that
        // a drag outside it still selects.
        SetCapture(window);
        (*state).pressed = true;
        mouse(state, MouseAction::Press { clicks }, (x, y));
        LRESULT(0)
    }
}

/// The left button goes up.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn release(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { lparam, .. } = message;
        // Giving the mouse back sends `WM_CAPTURECHANGED` at once,
        // which has to find that the button is up.
        if std::mem::take(&mut (*state).pressed) {
            let _ = ReleaseCapture();
            let at = point(lparam);
            mouse(state, MouseAction::Release, at);
            if (*state).pointer.is_some() {
                (*state).pointer = Some(at);
            }
            shape_pointer(state, at);
        }
        LRESULT(0)
    }
}

/// Another window took the mouse, for example a dialog: the drag ends. The message does
/// not say where.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn lose_mouse(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, .. } = message;
        if std::mem::take(&mut (*state).pressed) {
            let mut at = POINT::default();
            let _ = GetCursorPos(&raw mut at);
            let _ = ScreenToClient(window, &raw mut at);
            mouse(state, MouseAction::Release, (at.x, at.y));
        }
        LRESULT(0)
    }
}

/// The middle button goes down.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn press_middle(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message {
            window: _, lparam, ..
        } = message;
        (*state).press_button();
        let (x, y) = point(lparam);
        #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
        let event = Event::MiddlePress {
            x: x as f32,
            y: y as f32,
        };
        dispatch(state, &event);
        LRESULT(0)
    }
}

/// The thumb buttons go back and forward; the high word says which one it is.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn press_thumb(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, .. } = message;
        (*state).press_button();
        let button = u16::try_from((wparam.0 >> 16) & 0xFFFF).unwrap_or_default();
        let command = match button {
            XBUTTON1 => Some(Command::Back),
            XBUTTON2 => Some(Command::Forward),
            _ => None,
        };
        if let Some(command) = command {
            dispatch(state, &Event::Command(command));
        }
        LRESULT(1)
    }
}

/// The secondary button or a key asks for the menu of what it is at.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn ask_for_menu(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        // The secondary button gives the point on the screen; the menu
        // key and Shift+F10 give -1, -1.
        let (x, y) = point(lparam);
        let at = if (x, y) == (-1, -1) {
            None
        } else {
            let mut pointer = POINT { x, y };
            let _ = ScreenToClient(window, &raw mut pointer);
            if !is_inside((pointer.x, pointer.y), (*state).size) {
                return message.default();
            }
            #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
            Some((pointer.x as f32, pointer.y as f32))
        };
        dispatch(state, &Event::ContextMenu(at));
        LRESULT(0)
    }
}

/// A wheel turns.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn turn_wheel(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message {
            window,
            wparam,
            lparam,
            ..
        } = message;
        // Alt was not pressed alone when the wheel turned with it.
        (*state).alt.turn_wheel();
        let sideways = message.code == WM_MOUSEHWHEEL;
        // The wheel's message carries the pointer in screen
        // coordinates.
        let (x, y) = point(lparam);
        let mut pointer = POINT { x, y };
        let _ = ScreenToClient(window, &raw mut pointer);
        #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
        let event = Event::Scroll {
            wheel: wheel(wparam, sideways, lines_of_a_notch(sideways)),
            x: pointer.x as f32,
            y: pointer.y as f32,
        };
        dispatch(state, &event);
        LRESULT(0)
    }
}

/// The pointer moves over the title bar or an edge.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn move_over_frame(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message {
            window,
            wparam,
            lparam,
            ..
        } = message;
        if title_bar::is_button(wparam) {
            move_pointer(state, title_bar::place(window, lparam), true);
        } else if (*state).pointer.take().is_some() {
            dispatch(state, &Event::Pointer(None));
        }
        message.default()
    }
}

/// The move that comes with it shapes the pointer over the client area; over the frame
/// the system does. A button shows one that typing has hidden.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn show_pointer(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { lparam, .. } = message;
        if u32::try_from((lparam.0 >> 16) & 0xFFFF) != Ok(WM_MOUSEMOVE)
            && let Some(at) = (*state).pointer
        {
            shape_pointer(state, at);
        }
        LRESULT(1)
    }
}

/// Whether the point `(x, y)` lies in a client area of the size
/// `(width, height)`.
pub(super) fn is_inside((x, y): (i32, i32), (width, height): (u32, u32)) -> bool {
    let is_in = |place: i32, size: u32| u32::try_from(place).is_ok_and(|place| place < size);
    is_in(x, width) && is_in(y, height)
}

/// The part of the title bar at the point `(x, y)` of the client area; `None`
/// below it and while an app is busy.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn title_part(state: *mut State, (x, y): (i32, i32)) -> Option<TitlePart> {
    if BUSY.get() {
        return None;
    }
    // SAFETY: the caller guarantees that `state` is live, and no app is busy.
    unsafe {
        let viewport = viewport(state)?;
        #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
        let (x, y) = (x as f32, y as f32);
        (*state).app.title_part(x, y, &viewport)
    }
}

/// The pointer moved to `at` in the client area, without the left button: the
/// app learns it, and the pointer takes the shape of that place. On a button of
/// the title bar, which the system counts to the frame, `in_frame` is true.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn move_pointer(state: *mut State, at: (i32, i32), in_frame: bool) {
    // SAFETY: the caller guarantees that `state` is live; the structure for
    // the system has its size and outlives the call.
    unsafe {
        // The system tells once that the pointer left the window. In a check
        // the real pointer is elsewhere, and the message would come at once.
        if (*state).pointer.is_none() && !quiet() {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size::<TRACKMOUSEEVENT>(),
                dwFlags: if in_frame {
                    TME_LEAVE | TME_NONCLIENT
                } else {
                    TME_LEAVE
                },
                hwndTrack: (*state).window,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&raw mut track);
        }
        // The system repeats the place of a pointer at rest whenever windows
        // open or close, and a busy app has no use for it.
        let has_moved = (*state).pointer != Some(at);
        if !BUSY.get() && has_moved {
            (*state).pointer = Some(at);
            #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
            let place = (at.0 as f32, at.1 as f32);
            dispatch(state, &Event::Pointer(Some(place)));
        }
        if has_moved || !is_pointer_hidden() {
            shape_pointer(state, at);
        }
    }
}

/// Gives the pointer at `at` in the client area the shape that the app has
/// for that place.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn shape_pointer(state: *mut State, (x, y): (i32, i32)) {
    // SAFETY: the caller guarantees that `state` is live, and no app is busy;
    // the cursors belong to the system.
    unsafe {
        if BUSY.get() {
            return;
        }
        let Some(viewport) = viewport(state) else {
            return;
        };
        if !is_inside((x, y), (*state).size) {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
        let shape = (*state).app.pointer_shape(x as f32, y as f32, &viewport);
        let name = match shape {
            PointerShape::Text => IDC_IBEAM,
            PointerShape::Arrow => IDC_ARROW,
            PointerShape::Columns => IDC_SIZEWE,
            PointerShape::Rows => IDC_SIZENS,
            PointerShape::Link => IDC_HAND,
        };
        if let Ok(cursor) = LoadCursorW(None, name) {
            SetCursor(Some(cursor));
        }
    }
}

/// Hides the pointer over the window until it moves, because the user types,
/// if Windows is set to do so. As in the text fields of Windows a character
/// hides it, and no other key.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn hide_pointer(state: *mut State) {
    // SAFETY: the caller guarantees that `state` is live; the setting is
    // written as one `BOOL`.
    unsafe {
        if (*state).pointer.is_none() || (*state).pressed || is_pointer_hidden() {
            return;
        }
        let mut hides = BOOL(0);
        let _ = SystemParametersInfoW(
            SPI_GETMOUSEVANISH,
            0,
            Some((&raw mut hides).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if hides.as_bool() {
            SetCursor(None);
        }
    }
}

/// Whether the pointer has no shape, as after [`hide_pointer`].
pub(super) fn is_pointer_hidden() -> bool {
    // SAFETY: a plain query of this thread.
    unsafe { GetCursor() }.is_invalid()
}

/// Hands an action of the left mouse button at a point of the client area to
/// the app.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn mouse(state: *mut State, action: MouseAction, (x, y): (i32, i32)) {
    // SAFETY: the caller guarantees that `state` is live.
    let modifiers = unsafe { (*state).mouse_modifiers }.unwrap_or_else(modifiers);
    #[expect(clippy::cast_precision_loss, reason = "pixel positions of a window")]
    let event = Event::Mouse {
        action,
        x: x as f32,
        y: y as f32,
        modifiers,
    };
    // SAFETY: the caller guarantees that `state` is live.
    unsafe { dispatch(state, &event) };
}
