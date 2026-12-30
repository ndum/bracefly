//! What a window shows: its frames, their size, and what screen readers get to know of them.

use super::{BUSY, EditorView};
use crate::access::{self};
use crate::owed::{Owed, Window};
use crate::render::{Capture, Drawn};
use bracefly_core::frame::Viewport;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSWindowOcclusionState};
use std::time::Duration;

use super::{ViewState, view_with};
/// Saves a captured frame as a PNG, for checks.
fn save_capture(path: &std::path::Path, pixels: &Capture) {
    let png = bracefly_core::png::encode_rgba(pixels.width, pixels.height, &pixels.rgba);
    match std::fs::write(path, png) {
        Ok(()) => bracefly_core::report!(
            "bracefly: saved a frame of {} x {} pixels to {}",
            pixels.width,
            pixels.height,
            path.display()
        ),
        Err(error) => bracefly_core::report!("bracefly: cannot save {}: {error}", path.display()),
    }
}

impl EditorView {
    /// Fits the renderer to the size and scale of the view in pixels.
    pub(super) fn fit(&self, state: &mut ViewState) {
        let backing = self.convertRectToBacking(self.bounds());
        let scale = self
            .window()
            .map_or(1.0, |window| window.backingScaleFactor());
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the size of a view in pixels, rounded and clamped"
        )]
        let size = (
            backing.size.width.round().max(0.0) as u32,
            backing.size.height.round().max(0.0) as u32,
        );
        state.size = size;
        state.scale = scale;
        state.renderer.resize(size.0, size.1, scale);
    }

    /// The size or the scale of the view changed: it asks for a new frame.
    pub(super) fn fit_to_backing(&self) {
        if let Ok(mut state) = self.ivars().state.try_borrow_mut()
            && let Some(state) = state.as_mut()
        {
            self.fit(state);
        }
        self.setNeedsDisplay(true);
    }

    /// Whether macOS shows any of the window.
    pub(super) fn is_seen(&self) -> bool {
        self.window().is_none_or(|window| {
            window
                .occlusionState()
                .contains(NSWindowOcclusionState::Visible)
        })
    }

    /// Draws the app's frame for the view, or owes it: while an app is busy,
    /// since the windows share their documents, while it waits for the window
    /// to be seen, and when the layer had no drawable for it.
    pub(super) fn draw(&self) {
        let owed = &self.ivars().owed;
        owed.set(owed.get().asked());
        if BUSY.get() {
            return;
        }
        let has_moved;
        let captured = {
            let Ok(mut state) = self.ivars().state.try_borrow_mut() else {
                return;
            };
            let Some(state) = state.as_mut() else {
                return;
            };
            let window = Window {
                has_shown: state.renderer.has_presented(),
                has_keys: self.window().is_some_and(|window| window.isKeyWindow()),
                is_seen: self.is_seen(),
            };
            if owed.get().waits(window) {
                return;
            }
            // The size can have changed while nobody could take it.
            self.fit(state);
            let viewport = Viewport {
                describes: self.access().listens(),
                ..state.viewport()
            };
            let mut frame = state.app.frame(&viewport);
            if viewport.describes {
                self.access().renew(&mut frame, viewport.area());
            }
            let caret = frame.active_caret();
            has_moved = self.ivars().caret.replace(caret) != caret;
            let capture = state.capture.is_some();
            let drawn = state
                .renderer
                .render(&frame, &viewport, capture, self.inLiveResize());
            state.app.reuse(frame);
            match drawn {
                Ok(Drawn::Owed) => {
                    owed.set(Owed::Drawable);
                    if self.is_seen() {
                        self.draw_later();
                    }
                    return;
                }
                Ok(Drawn::Shown) => None,
                Ok(Drawn::Captured(pixels)) => state.capture.take().map(|path| (path, pixels)),
                Err(error) => {
                    bracefly_core::report!("bracefly: the frame cannot be drawn: {error}");
                    None
                }
            }
        };
        owed.set(Owed::Nothing);
        if self.access().listens() {
            self.tell_later();
        }
        // The proposals of an input method go along with what they are for.
        if has_moved
            && self.is_composing()
            && let Some(context) = self.inputContext()
        {
            context.invalidateCharacterCoordinates();
        }
        if let Some((path, pixels)) = captured {
            save_capture(&path, &pixels);
            // After this display, which the system is in the middle of.
            DispatchQueue::main().exec_async(|| {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).terminate(None);
                }
            });
        }
    }

    /// Tells screen readers what is new, after this display, which the system is
    /// in the middle of.
    fn tell_later(&self) {
        let id = self.number();
        DispatchQueue::main().exec_async(move || {
            if let Some(view) = view_with(id) {
                access::tell(&view);
            }
        });
    }

    /// Asks for a frame, also after there was no drawable for the last one.
    pub(super) fn draw_again(&self) {
        let owed = &self.ivars().owed;
        owed.set(owed.get().again());
        self.setNeedsDisplay(true);
    }

    /// Asks for the frame that is owed once more, after a pause.
    fn draw_later(&self) {
        let id = self.ivars().id.get();
        if let Ok(when) = DispatchTime::try_from(Duration::from_millis(200)) {
            let _ = DispatchQueue::main().after(when, move || {
                if let Some(view) = view_with(id) {
                    view.draw_again();
                }
            });
        }
    }
}
