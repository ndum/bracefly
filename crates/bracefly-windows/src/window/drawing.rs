//! What a window shows: its frames, what screen readers get to know of them, and the
//! graphics device behind all windows, which comes a moment after the first frame.

use super::pointer::title_part;
use super::{BUSY, IS_FRAME_DUE, REST_TIMER};
use crate::render::Renderer;
use crate::{device, title_bar};
use bracefly_core::access::{Act, Window as Described};
use bracefly_core::frame::{Chrome, Frame, Rect, Viewport};
use bracefly_core::ui::TitlePart;
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, UpdateWindow};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    HTCLOSE, HTMAXBUTTON, HTMINBUTTON, IsIconic, IsZoomed, PostMessageW, SetTimer, WM_CLOSE,
};

use super::{DEVICE_READY, State, at_rest, dispatch, open_windows, state_of};
/// Draws the window, if its app is free and it shows.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn paint(state: *mut State) {
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        if BUSY.get() {
            IS_FRAME_DUE.set(true);
            return;
        }
        let window = (*state).window;
        let capture = (*state).capture.is_some() && !(*state).capture_waits;
        // A minimized window shows nothing; restoring it brings a size and
        // with it a frame.
        if !capture && IsIconic(window).as_bool() {
            return;
        }
        let Some(viewport) = viewport(state) else {
            return;
        };
        let Some(renderer) = (*state).renderer.as_mut() else {
            return;
        };
        let viewport = Viewport {
            describes: (*state).access.listens(),
            ..viewport
        };
        let mut frame = (*state).app.frame(&viewport);
        let renewed = if viewport.describes {
            (*state).access.renew(&mut frame, viewport.area())
        } else {
            (*state).access.grow_old();
            None
        };
        let cursor = frame.active_caret();
        let drawn = renderer.render(&frame, &viewport, capture);
        (*state).app.reuse(frame);
        (*state)
            .caret
            .follow(window, cursor, (*state).composed.as_ref());
        match drawn {
            Ok(drawn) => {
                if renderer.is_software() {
                    await_rest(drawn.is_new);
                }
                if let Some(pixels) = drawn.capture {
                    save_capture(state, &pixels);
                }
            }
            Err(error) => {
                bracefly_core::report!("bracefly: the frame cannot be drawn: {error}");
                leave_device(state);
            }
        }
        if let Some(renewed) = renewed {
            renewed.tell(GetFocus() == window);
        }
    }
}

/// The frame of the window with what it says of itself, and where it lies; `None` while an
/// app is busy or the window cannot draw yet.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn described_frame(state: *mut State) -> Option<(Frame, Rect)> {
    if BUSY.get() {
        return None;
    }
    // SAFETY: the caller guarantees that `state` is live, and no app is busy.
    unsafe {
        let viewport = Viewport {
            describes: true,
            ..viewport(state)?
        };
        Some(((*state).app.frame(&viewport), viewport.area()))
    }
}

/// What the window says of itself, for the first one who asks.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn described(state: *mut State) -> Option<Described> {
    // SAFETY: as the caller guarantees.
    let (mut frame, area) = unsafe { described_frame(state) }?;
    Some(Described::of(&mut frame, area, None))
}

/// Does what a program asked a part of the window to do: it presses where the mouse
/// would, or selects in a text.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn do_act(state: *mut State, act: Act) {
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        let Some(tree) = (*state).access.last() else {
            return;
        };
        if let Some(((x, y), _)) = act.place(&tree) {
            // Windows itself presses the buttons of a window.
            #[expect(clippy::cast_possible_truncation, reason = "a point of a window")]
            let at = (x as i32, y as i32);
            let button = match title_part(state, at) {
                Some(TitlePart::Minimize) => Some(HTMINBUTTON),
                Some(TitlePart::Maximize) => Some(HTMAXBUTTON),
                Some(TitlePart::Close) => Some(HTCLOSE),
                _ => None,
            };
            if let Some(button) = button {
                title_bar::press((*state).window, WPARAM(button as usize));
                return;
            }
        }
        for event in act.events(&tree) {
            dispatch(state, &event);
        }
    }
}

/// Waits until the windows are at rest, when there is something to do then: to
/// ask for the hardware device, or to change to it. With `is_new`, for a frame
/// that shows something new or for a new device, the wait for the change starts
/// anew.
pub(super) fn await_rest(is_new: bool) {
    let Some(pause) = device::pause() else {
        return;
    };
    let timer = REST_TIMER.get();
    // To ask for the device holds up nothing. It comes after the frames that
    // are due now, because a timer has its turn after them, and not after those
    // that follow.
    if timer != 0 && (pause == 0 || !is_new) {
        return;
    }
    // SAFETY: a timer of this thread, whose function lives for the whole
    // program; the number of a timer that runs replaces that one.
    REST_TIMER.set(unsafe { SetTimer(None, timer, pause, Some(at_rest)) });
}

/// Tells a window that the thread which made the hardware device is done. When
/// that window closes before it gets to know, the next frame of another one
/// finds out.
pub(super) fn tell_of_device() {
    if let Some(window) = crate::ipc::target() {
        // SAFETY: a message without content, which any thread may post.
        unsafe {
            let _ = PostMessageW(Some(window), DEVICE_READY, WPARAM(0), LPARAM(0));
        }
    }
}

/// Has every window draw with the device of the moment and shows it at once,
/// one after the other, so that each holds its last frame as shortly as it can.
pub(super) fn change_device() {
    let start = Instant::now();
    let mut changed = 0;
    for window in open_windows() {
        // Asked for each window, because one can find out that the device is of
        // no use.
        let device = match device::current() {
            Ok(device) => device,
            Err(error) => {
                bracefly_core::report!("bracefly: there is no graphics device: {error}");
                return;
            }
        };
        let Some(state) = state_of(window) else {
            continue;
        };
        // SAFETY: a window of this thread with its live state.
        unsafe {
            let Some(renderer) = (*state).renderer.as_mut() else {
                continue;
            };
            // What the system shows of a minimized window is its last frame; it
            // changes after its next one.
            let stays = !renderer.is_lost() && IsIconic(window).as_bool();
            if stays || renderer.draws_with(&device) {
                continue;
            }
            renderer.change_device(device);
            let _ = InvalidateRect(Some(window), None, false);
            let _ = UpdateWindow(window);
        }
        changed += 1;
    }
    if changed > 0 && device::is_traced() {
        let time = start.elapsed().as_micros();
        bracefly_core::report!(
            "bracefly: windows that changed the device: {changed}, in {time} µs"
        );
    }
}

/// Goes on with the software device in every window when the window with
/// `state` cannot draw with the hardware device.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn leave_device(state: *mut State) {
    // SAFETY: the caller guarantees that `state` is live.
    let renderer = unsafe { (*state).renderer.as_ref() };
    if renderer.is_some_and(Renderer::give_up) {
        change_device();
    }
}

/// Saves a captured frame as a PNG and closes its window, for checks.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
unsafe fn save_capture(state: *mut State, pixels: &device::Capture) {
    // SAFETY: the caller guarantees that `state` is live.
    let Some(path) = (unsafe { (*state).capture.take() }) else {
        return;
    };
    let png = bracefly_core::png::encode_rgba(pixels.width, pixels.height, &pixels.rgba);
    match std::fs::write(&path, png) {
        Ok(()) => bracefly_core::report!(
            "bracefly: saved a frame of {} x {} pixels to {}",
            pixels.width,
            pixels.height,
            path.display()
        ),
        Err(error) => bracefly_core::report!("bracefly: cannot save {}: {error}", path.display()),
    }
    // SAFETY: as above; closing the window of this thread.
    unsafe {
        let _ = PostMessageW(Some((*state).window), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// The viewport of a window: its size, scale and the font measures.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn viewport(state: *mut State) -> Option<Viewport> {
    // SAFETY: the caller guarantees that `state` is live; the DPI call takes
    // the window of this thread.
    unsafe {
        let window = (*state).window;
        let renderer = (*state).renderer.as_ref()?;
        #[expect(clippy::cast_precision_loss, reason = "DPI values are small")]
        let scale = GetDpiForWindow(window) as f32 / 96.0;
        let (width, height) = (*state).size;
        let style = &(*state).style;
        let [interface, text, terminal] = renderer.font_metrics(style, scale);
        let [text_font, terminal_font] = renderer.chosen_fonts();
        Some(Viewport {
            width,
            height,
            scale,
            text,
            text_font,
            terminal,
            terminal_font,
            interface,
            has_ligatures: style.has_ligatures,
            appearance: (*state).appearance(),
            chrome: Chrome::islands(scale, title_bar::HEIGHT),
            is_maximized: Some(IsZoomed(window).as_bool()),
            describes: false,
        })
    }
}
