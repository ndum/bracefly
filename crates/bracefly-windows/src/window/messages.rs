//! What becomes of the messages to a window, by what they are about. Each of these functions
//! takes those of its own and answers nothing for the others, which then go on to the next one
//! and at last to the system.

use bracefly_core::access::Act;
use bracefly_core::ui::{Event, Modifiers, MouseAction};

use super::drawing::{await_rest, described, described_frame, do_act, paint};
use super::keys::finish_composition;
use super::pointer::{mouse, move_pointer, title_part};
use super::{
    ACCESS_ACT, ACCESS_REFRESH, BACKGROUND_DONE, BUSY, CAPTURE_REQUEST, COMMAND_REQUEST,
    DEVICE_LOST, DEVICE_READY, DRAIN_REQUEST, Leave, MENU_BAR_REQUEST, MENU_REQUEST,
    MODIFIERS_REQUEST, Message, QUIT_REQUEST, REQUESTS, STARTED, State, WAKE_TIMER, call_app,
    change_scale, dispatch, drain, drop_files, follow_setting, go_away, is_checked, may_close,
    opened, quiet, quit_all, wake_waiting,
};
use super::{keys, menus, pointer};
use crate::mouse::point;
use crate::win32::{
    DefWindowProcW, DestroyWindow, GetFocus, HDC, HTCAPTION, HTCLIENT, InvalidateRect, KillTimer,
    LRESULT, SIZE_MINIMIZED, ValidateRect, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION,
    WM_ERASEBKGND, WM_GETOBJECT, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_REQUEST,
    WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_PAINT,
    WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_SETCURSOR, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE,
    WM_SYSCHAR, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_THEMECHANGED, WM_TIMER,
    WM_XBUTTONDOWN, WM_XBUTTONUP,
};
use crate::{checks, device, keyboard, title_bar};

/// The keys, the characters that come of them, and what an input method composes.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn of_the_keys(state: *mut State, message: Message) -> Option<LRESULT> {
    let Message {
        window,
        code,
        wparam,
        lparam,
    } = message;
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    Some(unsafe {
        match code {
            WM_KEYDOWN | WM_SYSKEYDOWN => keys::down(state, message),
            WM_KEYUP | WM_SYSKEYUP => keys::up(state, message),
            WM_SYSCOMMAND if (*state).alt.stops(wparam, lparam) => LRESULT(0),
            // F10 and Alt alone ask for the menus, which the title bar has;
            // Alt+Space for the menu of the system.
            WM_SYSCOMMAND if keyboard::asks_for_menu(wparam, lparam) => {
                dispatch(state, &Event::MenuKey);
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
            WM_IME_REQUEST
                if (*state)
                    .caret
                    .answer(window, wparam, lparam, (*state).composed.as_ref()) =>
            {
                LRESULT(1)
            }
            _ => return None,
        }
    })
}

/// The mouse over the content of the window.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn of_the_mouse(state: *mut State, message: Message) -> Option<LRESULT> {
    let Message { code, lparam, .. } = message;
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    Some(unsafe {
        match code {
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
            _ => return None,
        }
    })
}

/// The title bar, which the editor draws itself, and the mouse over it.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn of_the_title_bar(state: *mut State, message: Message) -> Option<LRESULT> {
    let Message {
        window,
        code,
        wparam,
        lparam,
    } = message;
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    Some(unsafe {
        match code {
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
            _ => return None,
        }
    })
}

/// The window as a whole: its size and look, whether it has the keys, what is dropped on it,
/// and its end.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn of_the_window(state: *mut State, message: Message) -> Option<LRESULT> {
    let Message {
        window,
        code,
        wparam,
        lparam,
    } = message;
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    Some(unsafe {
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
            // The driver of the graphics card may have gone or come back, as at
            // its update: the next frame finds out.
            WM_DISPLAYCHANGE => {
                device::look_again();
                let _ = InvalidateRect(Some(window), None, false);
                message.default()
            }
            WM_SETTINGCHANGE => follow_setting(state, message),
            // Another theme, as when a scheme of high contrast comes or goes,
            // which has menus of its own.
            WM_THEMECHANGED => {
                crate::appearance::style_frame_and_menus(window, (*state).appearance());
                message.default()
            }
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
            WM_DROPFILES => drop_files(state, message),
            WM_CLOSE => {
                if (*state).has_ended && BUSY.get() {
                    // An installer closes the windows also while one of them asks
                    // something. The call that asks has its window still.
                    (*state).closes = true;
                } else if (*state).has_ended || may_close(state, Leave::Window) {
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
            WM_DESTROY => go_away(state, message),
            _ => return None,
        }
    })
}

/// What the editor tells its windows itself, also from other threads, what programs ask the
/// parts of a window, and what a check asks.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn of_the_editor(state: *mut State, message: Message) -> Option<LRESULT> {
    let Message {
        window,
        code,
        wparam,
        lparam,
    } = message;
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    Some(unsafe {
        match code {
            WM_TIMER if wparam.0 == WAKE_TIMER => {
                let _ = KillTimer(Some(window), WAKE_TIMER);
                dispatch(state, &Event::Tick);
                LRESULT(0)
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
            STARTED | DRAIN_REQUEST => {
                // A call in it can have shown a box, during which others came to wait.
                if drain(state) {
                    wake_waiting();
                }
                LRESULT(0)
            }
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
            DEVICE_READY => {
                device::receive();
                await_rest(true);
                LRESULT(0)
            }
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
                    do_act(state, &act);
                }
                LRESULT(0)
            }
            COMMAND_REQUEST if is_checked() => {
                let command = checks::command(wparam.0);
                if let Some(command) = command {
                    dispatch(state, &Event::Command(command));
                }
                LRESULT(0)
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
            DEVICE_LOST if is_checked() => {
                if let Some(renderer) = (*state).renderer.as_ref() {
                    renderer.give_up();
                }
                let _ = InvalidateRect(Some(window), None, false);
                LRESULT(0)
            }
            CAPTURE_REQUEST if is_checked() => {
                (*state).capture_waits = false;
                let _ = InvalidateRect(Some(window), None, false);
                LRESULT(0)
            }
            _ => return None,
        }
    })
}
