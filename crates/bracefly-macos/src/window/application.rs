//! The application: how it starts, its delegate, which is the one of every window as well, and
//! how it ends.

use super::{AT_END, BUSY, CHANNEL, DELEGATE, EditorView, LAUNCHED, NEW_WINDOW, OUTSIDE, VIEWS};
use crate::ipc::Request;
use crate::platform::system_language;
use crate::{menu, menu_bar};
use bracefly_core::ui::{Command, Event};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
    NSApplicationTerminateReply, NSEvent, NSEventModifierFlags, NSEventType, NSMenuItem,
    NSMenuItemValidation, NSPasteboardTypeString, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSArray, NSDictionary, NSNotification, NSNumber,
    NSObject, NSObjectProtocol, NSPoint, NSURL, NSUserDefaults, ns_string,
};
use objc2_quartz_core::CATransaction;
use std::path::PathBuf;

use super::{
    Leave, NewWindow, Opening, close_all, new_window, open_from_outside, open_new_window,
    placement_of, post, quiet, take_from_outside, view_of, view_of_notification,
};

/// Whether the system ends the program because the session of the user ends.
/// Its event names the reason then, which that of the Dock does not.
fn is_end_of_session() -> bool {
    // kAEQuitReason of the Apple events.
    const REASON: u32 = u32::from_be_bytes(*b"why?");
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent();
    event.is_some_and(|event| {
        // SAFETY: the signature of the method, which wants an AEKeyword and may
        // find nothing.
        let reason: Option<Retained<NSAppleEventDescriptor>> =
            unsafe { msg_send![&*event, attributeDescriptorForKeyword: REASON] };
        reason.is_some()
    })
}

/// Says how the system treats this program, where the user has not said
/// otherwise. AppKit reads some of this when its application is made.
fn choose_defaults() {
    let names = [
        // A held key repeats, as code wants it, instead of offering accents.
        ns_string!("ApplePressAndHoldEnabled"),
        // The words of the command line are the editor's own; AppKit would open
        // them once more as files.
        ns_string!("NSTreatUnknownArgumentsAsOpen"),
        // The session brings the windows back, and after an error of the editor
        // no box of the system asks whether it should.
        ns_string!("ApplePersistence"),
        ns_string!("ApplePersistenceIgnoreState"),
    ];
    let (no, yes) = (NSNumber::new_bool(false), NSNumber::new_bool(true));
    let (no, yes): (&AnyObject, &AnyObject) = (&no, &yes);
    // AppKit wants a word for the second one.
    let defaults = NSDictionary::from_slices(&names, &[no, ns_string!("NO"), no, yes]);
    // SAFETY: the values are numbers and a string, which a default may be.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}

/// Opens the windows of `windows`, the last in front, and runs the application
/// until it is quit; `new_window` makes the app of a window asked for with none
/// open, `channel` takes the paths of later starts once the windows stand, and
/// `at_end` is the last thing that happens.
///
/// # Panics
///
/// If it is not called on the main thread.
pub fn run(
    windows: Vec<Opening>,
    new_window: NewWindow,
    channel: Option<crate::ipc::Channel>,
    at_end: Box<dyn Fn()>,
) {
    let mtm = MainThreadMarker::new().expect("AppKit runs on the main thread");
    crate::render::prepare();
    choose_defaults();
    let application = NSApplication::sharedApplication(mtm);
    // A program without an Info.plist starts with the prohibited activation
    // policy and needs the regular one for its window and menu bar.
    application.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // The windows have tabs of their own; the system adds none, nor its items
    // for them.
    NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    // The menu bar takes the language of the settings when the first window
    // starts.
    menu_bar::show(mtm, system_language(None));
    // SAFETY: a constant of AppKit.
    let text = NSArray::from_slice(&[unsafe { NSPasteboardTypeString }]);
    application.registerServicesMenuSendTypes_returnTypes(&text, &text);
    NEW_WINDOW.with(|make| *make.borrow_mut() = Some(new_window));
    CHANNEL.with(|slot| *slot.borrow_mut() = channel);
    AT_END.with(|slot| *slot.borrow_mut() = Some(at_end));
    let delegate = Delegate::new(mtm);
    application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|slot| {
        let _ = slot.set(delegate);
    });
    open_first(mtm, windows);
    application.run();
}

/// Opens the windows of a start, the last in front, or one without a folder.
/// They show with all they have before the application runs, because AppKit
/// takes as long again to finish launching.
fn open_first(mtm: MainThreadMarker, windows: Vec<Opening>) {
    let count = windows.len();
    let mut capture = std::env::var_os("BRACEFLY_CAPTURE").map(PathBuf::from);
    let mut opened = Vec::new();
    for (index, (app, placement)) in windows.into_iter().enumerate() {
        // A check captures the window in front, which opens last.
        let capture = capture.take_if(|_| index + 1 == count);
        match new_window(mtm, app, placement, capture) {
            Ok(view) => opened.push(view),
            Err(error) => bracefly_core::report!("bracefly: a window cannot be opened: {error}"),
        }
    }
    if opened.is_empty() && open_new_window(mtm).is_none() {
        // As on Windows, the exit code says that the start failed.
        std::process::exit(1);
    }
    for view in opened {
        // It gives the texts of the interface their language.
        view.call_app(|app, platform| app.started(platform));
        view.draw();
        if let Some(window) = view.window() {
            window.makeKeyAndOrderFront(None);
        }
    }
    // The event loop would do this at the end of its first turn.
    CATransaction::flush();
}

/// The folders and files for which the system started this program, as with
/// Finder's Open with: for a start that finds an editor running. The
/// application launches for them, because they come in an event before that is
/// done.
pub(crate) fn paths_of_launch() -> Vec<PathBuf> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let application = NSApplication::sharedApplication(mtm);
    let delegate = Delegate::new(mtm);
    application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    application.run();
    let requests = OUTSIDE.take().into_iter();
    requests.flat_map(|request| request.taken().0).collect()
}

/// Lets the running application return from its event loop, which it does
/// after the next event.
fn stop(mtm: MainThreadMarker) {
    let application = NSApplication::sharedApplication(mtm);
    application.stop(None);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        application.postEvent_atStart(&event, true);
    }
}

/// Whether the application runs and has finished launching.
pub(crate) fn has_launched() -> bool {
    LAUNCHED.get()
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the delegate
    // does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BraceflyDelegate"]
    pub(super) struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        /// Later starts hand their paths to this editor from now on, and what
        /// came from outside in the meantime opens.
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            if NEW_WINDOW.with(|make| make.borrow().is_none()) {
                // This is no editor, but `paths_of_launch`.
                return stop(self.mtm());
            }
            if !quiet() {
                NSApplication::sharedApplication(self.mtm()).activate();
            }
            LAUNCHED.set(true);
            if let Some(channel) = CHANNEL.with(|slot| slot.borrow_mut().take()) {
                crate::ipc::serve(channel);
            }
            take_from_outside();
        }

        /// Finder's Open with, a drop on the Dock icon and `open` hand the
        /// editor files and folders.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            let paths: Vec<PathBuf> = urls
                .iter()
                .filter(|url| url.isFileURL())
                .filter_map(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()))
                .collect();
            open_from_outside(Request::of_the_system(paths));
        }

        /// On macOS the editor keeps running without a window.
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _sender: &NSApplication) -> bool {
            false
        }

        /// A click on the Dock icon without a window opens one. Those that are in
        /// the Dock themselves count as windows; macOS brings one of them back.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _sender: &NSApplication, _visible: bool) -> bool {
            if VIEWS.with(|views| views.borrow().is_empty()) {
                let _ = open_new_window(self.mtm());
            }
            true
        }

        /// The program ends: the user signs out or turns the computer off. Each
        /// window is asked as when it closes, and one that stays holds the end
        /// up; they all stay in the session. The answer comes at once, because
        /// a sign-out that is told no is over. Ended from the Dock or by
        /// another program, the editor does what its own Quit does, after which
        /// no window is left.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _sender: &NSApplication) -> NSApplicationTerminateReply {
            if !is_end_of_session() {
                return if close_all(Leave::Program) {
                    NSApplicationTerminateReply::TerminateNow
                } else {
                    NSApplicationTerminateReply::TerminateCancel
                };
            }
            let views: Vec<Retained<EditorView>> = VIEWS.with(|views| views.borrow().clone());
            if !views.iter().all(|view| view.may_close(Leave::Session)) {
                return NSApplicationTerminateReply::TerminateCancel;
            }
            for view in &views {
                view.call_app(|app, platform| {
                    app.session_ends(platform);
                    false
                });
            }
            NSApplicationTerminateReply::TerminateNow
        }

        /// The process ends when this returns; `run` never does then.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            if let Some(at_end) = AT_END.with(|slot| slot.borrow_mut().take()) {
                at_end();
            }
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, sender: &NSWindow) -> bool {
            // While a dialog of an app is open, the window stays.
            view_of(sender).is_none_or(|view| view.may_close(Leave::Window))
        }

        /// The window is gone: its app learns it, and its watches end.
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, notification: &NSNotification) {
            let Some(view) = view_of_notification(notification) else {
                return;
            };
            view.call_app(|app, platform| {
                app.closed(platform);
                false
            });
            let id = view.ivars().id.get();
            crate::watch::set(id, &[]);
            VIEWS.with(|views| views.borrow_mut().retain(|known| known.ivars().id.get() != id));
            view.access().close();
            // The call that closes the window still works with it, so it goes
            // with the autorelease pool, after this event.
            if let Some(window) = view.ivars().window.take() {
                let _ = Retained::autorelease_ptr(window);
            }
        }

        /// The window lost the focus: its files are saved, and the pointer
        /// moves over it unseen.
        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, notification: &NSNotification) {
            if let Some(view) = view_of_notification(notification) {
                view.end_gestures();
                view.leave_pointer();
                view.finish_composition();
                view.dispatch(&Event::Focus(false));
            }
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, notification: &NSNotification) {
            if let Some(view) = view_of_notification(notification) {
                view.draw_again();
                view.dispatch(&Event::Focus(true));
            }
        }

        /// macOS shows the window again or does not any more. A frame that
        /// was presented just before it was covered may never have shown.
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn window_did_change_occlusion_state(&self, notification: &NSNotification) {
            let view = view_of_notification(notification);
            if let Some(view) = view.filter(|view| view.is_seen()) {
                if let Ok(mut state) = view.ivars().state.try_borrow_mut()
                    && let Some(state) = state.as_mut()
                {
                    state.renderer.forget_presented();
                }
                view.draw_again();
            }
        }

        /// The session keeps the place that the window has now, not that of the
        /// full screen.
        #[unsafe(method(windowWillEnterFullScreen:))]
        fn window_will_enter_full_screen(&self, notification: &NSNotification) {
            if let Some(view) = view_of_notification(notification) {
                let ivars = view.ivars();
                ivars.before_full_screen.set(placement_of(ivars.id.get()));
            }
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn window_did_exit_full_screen(&self, notification: &NSNotification) {
            if let Some(view) = view_of_notification(notification) {
                view.ivars().before_full_screen.set(None);
            }
        }

        #[unsafe(method(windowDidFailToEnterFullScreen:))]
        fn window_did_fail_to_enter_full_screen(&self, window: &NSWindow) {
            if let Some(view) = view_of(window) {
                view.ivars().before_full_screen.set(None);
            }
        }
    }

    unsafe impl NSMenuItemValidation for Delegate {
        /// The items of the menu bar come here while no window has the keys:
        /// those go that need none, but not while an app shows a dialog.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            !BUSY.get() && menu_bar::command_of(Some(item)).is_some_and(menu::goes_without_window)
        }
    }

    impl Delegate {
        /// A command of the menu bar while no window has the keys: Quit is
        /// that of the Dock, the others open a window for themselves.
        #[unsafe(method(runCommand:))]
        fn run_command(&self, sender: Option<&AnyObject>) {
            match menu_bar::command_of(sender) {
                Some(Command::Quit) => {
                    NSApplication::sharedApplication(self.mtm()).terminate(None);
                }
                Some(command) if !BUSY.get() && menu::goes_without_window(command) => {
                    self.in_new_window(command);
                }
                _ => {}
            }
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: the signature of NSObject's init.
        unsafe { msg_send![super(this), init] }
    }

    /// Opens a window without a folder and hands it `command` once its app
    /// has started.
    fn in_new_window(&self, command: Command) {
        if let Some(view) = open_new_window(self.mtm()) {
            let id = view.ivars().id.get();
            post(id, Event::Command(command));
        }
    }
}
