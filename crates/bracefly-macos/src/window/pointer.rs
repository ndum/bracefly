//! The mouse over a window, and how the pointer looks.

use super::{BUSY, EditorView};
use crate::input::wheel;
use bracefly_core::ui::{Event, Modifiers, MouseAction, PointerShape};
use objc2::DefinedClass;
use objc2_app_kit::{NSCursor, NSEvent, NSEventModifierFlags};
use objc2_foundation::NSPoint;

impl EditorView {
    /// The pointer moved to `at` without a button: the app learns it, unless
    /// it is busy, and the pointer takes the shape of that place.
    pub(super) fn move_pointer(&self, at: (f32, f32)) {
        if !BUSY.get() {
            self.ivars().pointer.set(Some(at));
            self.dispatch(&Event::Pointer(Some(at)));
        }
        self.shape_pointer(at);
    }

    /// The pointer left the view, or its moves do not reach it any more.
    pub(super) fn leave_pointer(&self) {
        if self.ivars().pointer.take().is_some() {
            self.dispatch(&Event::Pointer(None));
        }
    }

    /// Gives the pointer at `at` in the view the shape that the app has for
    /// that place.
    pub(super) fn shape_pointer(&self, (x, y): (f32, f32)) {
        if BUSY.get() {
            return;
        }
        let shape = {
            let Ok(state) = self.ivars().state.try_borrow() else {
                return;
            };
            let Some(state) = state.as_ref() else {
                return;
            };
            let viewport = state.viewport();
            #[expect(
                clippy::cast_precision_loss,
                reason = "window sizes are far below 2^24"
            )]
            let (width, height) = (viewport.width as f32, viewport.height as f32);
            if !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
                return;
            }
            state.app.pointer_shape(x, y, &viewport)
        };
        let cursor = match shape {
            PointerShape::Text => NSCursor::IBeamCursor(),
            PointerShape::Arrow => NSCursor::arrowCursor(),
            PointerShape::Columns => NSCursor::columnResizeCursor(),
            PointerShape::Rows => NSCursor::rowResizeCursor(),
            PointerShape::Link => NSCursor::pointingHandCursor(),
        };
        cursor.set();
    }

    /// The point of `event` in pixels from the top left corner of the view.
    pub(super) fn pixel_point(&self, event: &NSEvent) -> (f32, f32) {
        self.pixels_of(event.locationInWindow())
    }

    /// The same for a point of the window.
    pub(super) fn pixels_of(&self, point: NSPoint) -> (f32, f32) {
        let point = self.convertPoint_fromView(point, None);
        let height = self.bounds().size.height;
        let scale = self
            .window()
            .map_or(1.0, |window| window.backingScaleFactor());
        #[expect(
            clippy::cast_possible_truncation,
            reason = "pixel positions of a window"
        )]
        let pixels = (
            (point.x * scale) as f32,
            // AppKit counts from the bottom, the core from the top.
            ((height - point.y) * scale) as f32,
        );
        pixels
    }

    pub(super) fn mouse(&self, event: &NSEvent, action: MouseAction) {
        let (x, y) = self.pixel_point(event);
        let flags = event.modifierFlags();
        let event = Event::Mouse {
            action,
            x,
            y,
            modifiers: Modifiers {
                shift: flags.contains(NSEventModifierFlags::Shift),
                control: flags.contains(NSEventModifierFlags::Control),
                alt: flags.contains(NSEventModifierFlags::Option),
            },
        };
        self.dispatch(&event);
    }

    /// Scrolls by the deltas of the wheel or, `precise`, the trackpad.
    pub(super) fn scroll(&self, deltas: (f64, f64), precise: bool, (x, y): (f32, f32)) {
        let scale = self
            .window()
            .map_or(1.0, |window| window.backingScaleFactor());
        if let Some(wheel) = wheel(deltas, precise, scale) {
            self.dispatch(&Event::Scroll { wheel, x, y });
        }
    }
}
