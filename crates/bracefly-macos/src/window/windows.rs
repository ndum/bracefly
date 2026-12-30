//! The open windows: finding one by its number or its place, opening, raising and closing
//! them, and handing an event to one from anywhere.

use super::{BUSY, DELEGATE, EditorView, LAUNCHED, NEW_WINDOW, OUTSIDE, VIEWS};
use crate::Error;
use crate::ipc::Request;
use crate::owed::Owed;
use bracefly_core::access::Act;
use bracefly_core::ui::{App, Event, Placement};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSPasteboardTypeFileURL, NSRequestUserAttentionType,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotification, NSPoint, NSRect, NSSize, NSString};
use std::path::PathBuf;
use std::time::Duration;

use super::{Leave, quiet};
/// The view of the window numbered `id`.
pub(crate) fn view_with(id: u64) -> Option<Retained<EditorView>> {
    VIEWS.with(|views| {
        views
            .borrow()
            .iter()
            .find(|view| view.ivars().id.get() == id)
            .cloned()
    })
}

/// The view of `window`.
pub(super) fn view_of(window: &NSWindow) -> Option<Retained<EditorView>> {
    VIEWS.with(|views| {
        views
            .borrow()
            .iter()
            .find(|view| view.window().is_some_and(|own| std::ptr::eq(&*own, window)))
            .cloned()
    })
}

/// The view of the window that sent `notification`.
pub(super) fn view_of_notification(notification: &NSNotification) -> Option<Retained<EditorView>> {
    let object = notification.object()?;
    let window = object.downcast_ref::<NSWindow>()?;
    view_of(window)
}

/// The view of the window that has the keys, or else of the one opened last.
fn front_view(mtm: MainThreadMarker) -> Option<Retained<EditorView>> {
    let window = NSApplication::sharedApplication(mtm).keyWindow();
    window
        .and_then(|window| view_of(&window))
        .or_else(|| VIEWS.with(|views| views.borrow().last().cloned()))
}

/// Opens a window that shows `app`, at `placement` or next to the one in front;
/// its app starts once the running call has ended.
pub(crate) fn open_window(mtm: MainThreadMarker, app: Box<dyn App>, placement: Option<Placement>) {
    match new_window(mtm, app, placement, None) {
        Ok(view) => {
            if let Some(window) = view.window() {
                window.makeKeyAndOrderFront(None);
            }
            let id = view.ivars().id.get();
            DispatchQueue::main().exec_async(move || {
                if let Some(view) = view_with(id) {
                    view.call_app(|app, platform| app.started(platform));
                }
            });
        }
        Err(error) => bracefly_core::report!("bracefly: a window cannot be opened: {error}"),
    }
}

/// Opens a window without a folder, when one is asked for with none open.
pub(super) fn open_new_window(mtm: MainThreadMarker) -> Option<Retained<EditorView>> {
    let app = NEW_WINDOW.with(|make| make.borrow().as_ref().map(|make| make()))?;
    let view = new_window(mtm, app, None, None).ok()?;
    if let Some(window) = view.window() {
        window.makeKeyAndOrderFront(None);
    }
    view.call_app(|app, platform| app.started(platform));
    Some(view)
}

/// Hands folders and files from outside (a later start, Finder's Open with, a
/// drop on the Dock icon) to a window of the editor, which routes them; with no
/// window open, to a new one. What comes before launching has finished waits
/// for the windows of the session, and what comes while an app is busy, as with
/// a question, for the end of that: the window that asks can close.
pub(crate) fn open_from_outside(request: Request) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if !LAUNCHED.get() || BUSY.get() {
        OUTSIDE.with(|outside| outside.borrow_mut().push(request));
        return;
    }
    if let Some(view) = front_view(mtm).or_else(|| open_new_window(mtm)) {
        let (paths, wait) = request.taken();
        view.dispatch(&Event::OpenPaths {
            paths,
            wait,
            routed: false,
        });
        if !quiet() {
            NSApplication::sharedApplication(mtm).activate();
        }
    }
}

/// Hands on what came from outside while nobody could take it.
pub(super) fn take_from_outside() {
    for request in OUTSIDE.take() {
        open_from_outside(request);
    }
}

/// The window numbered `id`.
pub(crate) fn with(id: u64) -> Option<Retained<NSWindow>> {
    view_with(id)?.window()
}

/// Brings the window numbered `id` to the front. While another program is
/// there, which macOS does not push aside for this one, the icon in the Dock
/// asks for a look, as the button in the bar of tasks does on Windows.
pub(crate) fn raise(id: u64) {
    if let Some(window) = view_with(id).and_then(|view| view.window()) {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        }
        window.makeKeyAndOrderFront(None);
        let app = NSApplication::sharedApplication(window.mtm());
        if !app.isActive() {
            app.requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
        }
    }
}

/// Closes the window numbered `id`, as its close button does.
pub(crate) fn close(id: u64) {
    if let Some(window) = view_with(id).and_then(|view| view.window()) {
        window.performClose(None);
    }
}

/// Where the window numbered `id` stands, in points from the bottom left corner
/// of the main screen, and whether it is zoomed; in full screen, where it stood
/// before.
pub(crate) fn placement_of(id: u64) -> Option<Placement> {
    let view = view_with(id)?;
    let before = view.ivars().before_full_screen.get();
    if before.is_some() {
        return before;
    }
    let window = view.window()?;
    let frame = window.frame();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "points of a screen"
    )]
    Some(Placement {
        x: frame.origin.x.round() as i32,
        y: frame.origin.y.round() as i32,
        width: frame.size.width.round().max(0.0) as u32,
        height: frame.size.height.round().max(0.0) as u32,
        maximized: window.isZoomed(),
    })
}

/// Quit: closes every window and ends the program, unless the user cancelled a
/// question.
pub(crate) fn quit_all() {
    if let Some(mtm) = MainThreadMarker::new()
        && close_all(Leave::Window)
    {
        NSApplication::sharedApplication(mtm).terminate(None);
    }
}

/// Asks every window's app as its close button does and closes them all when
/// none was cancelled; returns whether they are closed.
pub(super) fn close_all(leave: Leave) -> bool {
    let views: Vec<Retained<EditorView>> = VIEWS.with(|views| views.borrow().clone());
    let may_close = views.iter().all(|view| view.may_close(leave));
    if may_close {
        for window in views.iter().filter_map(|view| view.window()) {
            window.close();
        }
    }
    may_close
}

/// Hands each view whose events waited while an app was busy those events,
/// after the running call, and then what came from outside meanwhile; one that
/// owes a frame draws it.
pub(super) fn wake_waiting() {
    let views: Vec<Retained<EditorView>> = VIEWS.with(|views| views.borrow().clone());
    for view in views {
        if view.ivars().owed.get() != Owed::Nothing {
            view.setNeedsDisplay(true);
        }
        if !view.ivars().deferred.borrow().is_empty() {
            // A view stays on the main thread; its number travels.
            let id = view.ivars().id.get();
            DispatchQueue::main().exec_async(move || {
                if let Some(view) = view_with(id) {
                    view.dispatch_waiting();
                }
            });
        }
    }
    if LAUNCHED.get() && OUTSIDE.with(|outside| !outside.borrow().is_empty()) {
        DispatchQueue::main().exec_async(take_from_outside);
    }
}

/// Hands `event` to the view of the window numbered `window`, if it is still
/// open.
fn deliver(window: u64, event: &Event) {
    if let Some(view) = view_with(window) {
        view.dispatch(event);
    }
}

/// Hands `event` to the view of the window numbered `window` on the main
/// thread, from any thread.
pub(crate) fn post(window: u64, event: Event) {
    DispatchQueue::main().exec_async(move || deliver(window, &event));
}

/// Has the window numbered `window` do what a program asked one of its parts to
/// do, after the call that asks: it can open a dialog, which nobody is to wait
/// for.
pub(crate) fn act_later(window: u64, act: Act) {
    DispatchQueue::main().exec_async(move || {
        let Some(view) = view_with(window) else {
            return;
        };
        let events = view.access().last().map(|tree| act.events(&tree));
        for event in events.unwrap_or_default() {
            view.dispatch(&event);
        }
    });
}

/// Wakes the app of the window numbered `window` after `delay`, and no more
/// at the time it asked for before.
pub(crate) fn wake_after(window: u64, delay: Duration) {
    let Some(view) = view_with(window) else {
        return;
    };
    let number = view.ivars().wake.get() + 1;
    view.ivars().wake.set(number);
    if let Ok(when) = DispatchTime::try_from(delay) {
        let _ = DispatchQueue::main().after(when, move || {
            let view = view_with(window).filter(|view| view.ivars().wake.get() == number);
            if let Some(view) = view {
                view.dispatch(&Event::Tick);
            }
        });
    }
}

/// Creates a window with an editor view that draws `app`, at `placement` or
/// else in the middle of the screen or one step down and to the right of the
/// window in front, with the application delegate as its delegate, and notes
/// its view among the views; with `capture`, its first frame is saved there
/// for a check. The window is not shown yet.
pub(super) fn new_window(
    mtm: MainThreadMarker,
    app: Box<dyn App>,
    placement: Option<Placement>,
    capture: Option<PathBuf>,
) -> Result<Retained<EditorView>, Error> {
    let frame = NSRect::new(NSPoint::new(200.0, 200.0), NSSize::new(1000.0, 700.0));
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // SAFETY: a window with a valid frame and style.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: its view holds the window, so it must not release itself when it
    // closes.
    unsafe { window.setReleasedWhenClosed(false) };
    // The session brings the windows back, and not the system.
    window.setRestorable(false);
    window.setTitle(&NSString::from_str(&app.title()));
    let view = EditorView::new(mtm, frame);
    // SAFETY: a constant of AppKit.
    view.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
    window.setContentView(Some(&view));
    window.makeFirstResponder(Some(&view));
    match placement {
        Some(place) => {
            let frame = NSRect::new(
                NSPoint::new(f64::from(place.x), f64::from(place.y)),
                NSSize::new(f64::from(place.width), f64::from(place.height)),
            );
            // AppKit keeps a window's title bar on a screen.
            window.setFrame_display(frame, false);
            if place.maximized && !window.isZoomed() {
                window.zoom(None);
            }
        }
        None => {
            window.center();
            if let Some(front) = front_view(mtm).and_then(|view| view.window()) {
                let frame = front.frame();
                let corner = NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height);
                // The first call puts it over that window and tells the next
                // place, the second one keeps it on the screen there.
                let next = window.cascadeTopLeftFromPoint(corner);
                window.cascadeTopLeftFromPoint(next);
            }
        }
    }
    DELEGATE.with(|delegate| {
        if let Some(delegate) = delegate.get() {
            window.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));
        }
    });
    view.start(app, capture)?;
    *view.ivars().window.borrow_mut() = Some(window);
    VIEWS.with(|views| views.borrow_mut().push(view.clone()));
    Ok(view)
}
