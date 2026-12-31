//! The application and its windows (phases 3a to 3c).
//!
//! The windows of a start show before the application runs, and the application
//! delegate is the delegate of every window. The content of a window is an
//! [`EditorView`], a layer-backed view whose `CAMetalLayer` the renderer draws
//! into: the layer asks its delegate, which is the view, whenever it needs
//! display, and the view asks the core's app for the frame of its viewport. Key
//! presses go through the system's text input, which hands the view composed
//! text and the commands of the system's key bindings; the view passes them,
//! the wheel and the commands of the menu bar to the app with the services of
//! [`MacPlatform`].

mod application;
mod drawing;
mod input;
mod keys;
mod menus;
mod pointer;
mod windows;

use crate::apple::{
    AnyObject, CALayer, CAMetalLayer, Counted, MainThreadMarker, NSAppearance,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSArray, NSColor,
    NSControlStateValueOff, NSControlStateValueOn, NSCursor, NSDragOperation, NSDraggingInfo,
    NSEvent, NSEventModifierFlags, NSMenuItem, NSPasteboard, NSPasteboardType,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSPoint, NSRect, NSSize, NSString,
    NSTrackingArea, NSTrackingAreaOptions, NSURL, NSView, NSViewLayerContentsPlacement,
    NSViewLayerContentsRedrawPolicy, NSWindow, Own, Retained, autoreleasepool, own_class,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use bracefly_core::access::Window as Described;
use bracefly_core::composition::Composition;
use bracefly_core::frame::{Caret, Chrome, Rect, Viewport};
use bracefly_core::gesture::DoublePress;
use bracefly_core::theme::Appearance;
use bracefly_core::ui::{
    App, Command, Event, Key, Language, Modifiers, MouseAction, Placement, Style,
};

use crate::Error;
use crate::access::{Access, Element};
use crate::input::milliseconds;
use crate::ipc::Request;
use crate::owed::Owed;
use crate::platform::MacPlatform;
use crate::render::Renderer;
use crate::{menu, menu_bar};
use application::Delegate;
pub use application::run;
pub(crate) use application::{has_launched, paths_of_launch};
use keys::{Lookup, command_beside_menu};
pub(crate) use menus::pop_up_menu;
pub(crate) use windows::{
    act_later, close, open_from_outside, open_window, placement_of, post, quit_all, raise,
    view_with, wake_after, with,
};
use windows::{
    close_all, new_window, open_new_window, take_from_outside, view_of, view_of_notification,
    wake_waiting,
};

/// What opens a new window, with the app of a window without a folder.
type NewWindow = Box<dyn Fn() -> Box<dyn App>>;

/// The app of a window to open, with its place.
type Opening = (Box<dyn App>, Option<Placement>);

thread_local! {
    /// The editor views of the open windows, for events that come back from
    /// other threads or from a timer, on the main thread.
    static VIEWS: RefCell<Vec<Retained<EditorView>>> = const { RefCell::new(Vec::new()) };
    /// Whether an app is busy in a call, in any window. The apps of the windows
    /// share their documents, so while one call may show a modal dialog, whose
    /// event loop reaches every window, every window's app is left alone.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// What opens a window when one is asked for with none open.
    static NEW_WINDOW: RefCell<Option<NewWindow>> = const { RefCell::new(None) };
    /// The application delegate, which is every window's delegate.
    static DELEGATE: OnceCell<Retained<Delegate>> = const { OnceCell::new() };
    /// The commands of the context menu shown last, by the tags of its
    /// items.
    static MENU: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    /// What comes after the last window, before the process ends.
    static AT_END: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    /// The socket for later starts, served once launching has finished.
    static CHANNEL: RefCell<Option<crate::ipc::Channel>> = const { RefCell::new(None) };
    /// Whether launching has finished and the windows of the session stand.
    static LAUNCHED: Cell<bool> = const { Cell::new(false) };
    /// What came from outside before launching finished or while an app was
    /// busy.
    static OUTSIDE: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) };
}

/// The paths of the files and folders that a drag carries; Finder puts
/// file reference URLs on the pasteboard, which become paths here.
fn dragged_paths(info: &NSDraggingInfo) -> Vec<PathBuf> {
    let Some(items) = info.draggingPasteboard().pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let text = item.stringForType(NSPasteboardTypeFileURL)?;
            let url = NSURL::URLWithString(&text)?;
            let path = url.filePathURL()?.path()?;
            Some(PathBuf::from(path.to_string()))
        })
        .collect()
}

/// What an app is asked about.
#[derive(Clone, Copy)]
enum Leave {
    /// The user closes its window, or all of them.
    Window,
    /// The user ends the program from the Dock or through another one.
    Program,
    /// The system ends the program.
    Session,
}

/// What the editor view draws, and with what.
struct ViewState {
    app: Box<dyn App>,
    /// The title that the window shows.
    title: String,
    /// How the app wants to look.
    style: Style,
    /// The language that the app told of last; none before the first call.
    language: Option<Language>,
    renderer: Renderer,
    /// The size of the view in pixels.
    size: (u32, u32),
    /// The pixels per point of the view's screen.
    scale: f64,
    /// Where to save the first frame as a PNG before quitting
    /// (`BRACEFLY_CAPTURE`), for checks.
    capture: Option<PathBuf>,
}

impl ViewState {
    /// The viewport of the view: its size, scale and the font measures.
    fn viewport(&self) -> Viewport {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale is a small number such as 1 or 2"
        )]
        let scale = self.scale as f32;
        let [interface, text, terminal] = self.renderer.font_metrics(&self.style, scale);
        let [text_font, terminal_font] = self.renderer.chosen_fonts();
        Viewport {
            width: self.size.0,
            height: self.size.1,
            scale,
            text,
            text_font,
            terminal,
            terminal_font,
            interface,
            has_ligatures: self.style.has_ligatures,
            appearance: self.style.appearance.unwrap_or_else(system_appearance),
            chrome: Chrome::islands(scale, 0.0),
            is_maximized: None,
            describes: false,
        }
    }
}

/// Light or dark after the system, or as a check fixes it with
/// `BRACEFLY_APPEARANCE` set to `light` or `dark`.
fn system_appearance() -> Appearance {
    match std::env::var("BRACEFLY_APPEARANCE").as_deref() {
        Ok("light") => return Appearance::Light,
        Ok("dark") => return Appearance::Dark,
        _ => {}
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return Appearance::Dark;
    };
    let appearance = NSApplication::sharedApplication(mtm).effectiveAppearance();
    let (light, dark) = (NSAppearanceNameAqua, NSAppearanceNameDarkAqua);
    let best = appearance.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]));
    if best.is_some_and(|name| name.isEqualToString(dark)) {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

/// The state of the editor view.
pub(crate) struct ViewIvars {
    /// The window of the view until it closes. This is what keeps it: AppKit
    /// lets go of a window that its program does not hold, and a view only
    /// knows its own.
    window: RefCell<Option<Retained<NSWindow>>>,
    /// The layer the view is backed by, made before AppKit asks for it.
    layer: Retained<CAMetalLayer>,
    /// The state, once the window is set up. AppKit calls the view on the
    /// main thread one call at a time; an event that arrives while another
    /// call holds the state, from the event loop of a modal dialog, waits in
    /// `deferred`.
    state: RefCell<Option<ViewState>>,
    /// What an input method composes, or a dead key whose letter is to come.
    marked: RefCell<Option<Composition>>,
    /// Option pressed twice and held, for adding cursors.
    double_option: Cell<DoublePress>,
    /// Shift pressed twice, for Search Everywhere.
    double_shift: Cell<DoublePress>,
    /// Whether the menu bar is only asked for the command of some keys.
    lookup: Cell<Lookup>,
    /// Whether the last keys were those of a shortcut that the user looks for.
    was_looked_up: Cell<bool>,
    /// The events that came while a call held the state, such as the end
    /// of a save in the background during a modal dialog, for when the
    /// state is free again.
    deferred: RefCell<Vec<Event>>,
    /// The number of the window's app among the windows.
    id: Cell<u64>,
    /// The number of the wake that the app asked for last.
    wake: Cell<u64>,
    /// Where the pointer is, in pixels from the top left corner of the view,
    /// as the app knows it; none outside of the view.
    pointer: Cell<Option<(f32, f32)>>,
    /// Where the cursor that typing goes to is, in the pixels of the last
    /// frame; none while no cursor shows.
    caret: Cell<Option<Caret>>,
    /// Where the window stood before it went to the full screen, while it is
    /// there.
    before_full_screen: Cell<Option<Placement>>,
    /// The frame that the view could not draw.
    owed: Cell<Owed>,
    /// What screen readers know of the window.
    access: Access,
}

own_class! {
    /// The content of a window. The renderer draws into its layer, and the keys and the mouse
    /// go to the app through it.
    pub(crate) struct EditorView(ViewIvars): NSView, main = "BraceflyView"
        with NSMenuItemValidation, NSServicesMenuRequestor, NSTextInputClient;

    new initWithFrame(frame: NSRect);

    super flagsChanged(event: &NSEvent) = view_changes_flags;
    super performKeyEquivalent(event: &NSEvent) -> bool = view_performs_key_equivalent;
    super setFrameSize(size: NSSize) = view_sets_frame_size;
    super validRequestorForSendType_returnType(
        taken: Option<&NSPasteboardType>,
        given: Option<&NSPasteboardType>,
    ) -> Option<Retained<AnyObject>> = view_finds_requestor;
    super viewDidChangeBackingProperties() = view_changes_backing_properties;

    - acceptsFirstResponder() -> bool = accepts_first_responder;
    - viewDidChangeEffectiveAppearance() = view_did_change_effective_appearance;
    - draggingEntered(sender: &NSDraggingInfo) -> NSDragOperation = dragging_entered;
    - performDragOperation(sender: &NSDraggingInfo) -> bool = perform_drag_operation;
    - isOpaque() -> bool = is_opaque;
    - makeBackingLayer() -> Retained<CAMetalLayer> = make_backing_layer;
    - displayLayer(layer: &CALayer) = display_layer;
    - setFrameSize(size: NSSize) = set_frame_size;
    - viewDidChangeBackingProperties() = view_did_change_backing_properties;
    - performKeyEquivalent(event: &NSEvent) -> bool = perform_key_equivalent;
    - keyDown(event: &NSEvent) = key_down;
    - flagsChanged(event: &NSEvent) = flags_changed;
    - scrollWheel(event: &NSEvent) = scroll_wheel;
    - runCommand(sender: Option<&AnyObject>) = run_command;
    - undo(sender: Option<&AnyObject>) = undo;
    - redo(sender: Option<&AnyObject>) = redo;
    - cut(sender: Option<&AnyObject>) = cut;
    - copy(sender: Option<&AnyObject>) = copy;
    - paste(sender: Option<&AnyObject>) = paste;
    - selectAll(sender: Option<&AnyObject>) = select_all;
    - contextMenuEntry(sender: Option<&AnyObject>) = context_menu_entry;
    - showContextMenuForSelection(sender: Option<&AnyObject>) = show_context_menu;
    - rightMouseDown(event: &NSEvent) = right_mouse_down;
    - otherMouseDown(event: &NSEvent) = other_mouse_down;
    - mouseDown(event: &NSEvent) = mouse_down;
    - mouseDragged(event: &NSEvent) = mouse_dragged;
    - mouseUp(event: &NSEvent) = mouse_up;
    - mouseEntered(event: &NSEvent) = mouse_entered;
    - mouseMoved(event: &NSEvent) = mouse_moved;
    - mouseExited(event: &NSEvent) = mouse_exited;
    - cursorUpdate(event: &NSEvent) = cursor_update;
    - validRequestorForSendType_returnType(
        taken: Option<&NSPasteboardType>,
        given: Option<&NSPasteboardType>,
    ) -> Option<Retained<AnyObject>> = valid_requestor;
    - validateMenuItem(item: &NSMenuItem) -> bool = validate_menu_item;
    - writeSelectionToPasteboard_types(
        pasteboard: &NSPasteboard,
        types: &NSArray<NSPasteboardType>,
    ) -> bool = write_selection;
    - readSelectionFromPasteboard(pasteboard: &NSPasteboard) -> bool = read_selection;
    - accessibilityChildren() -> Option<Retained<NSArray<Element>>> = accessibility_children;
    - accessibilityChildrenInNavigationOrder() -> Option<Retained<NSArray<Element>>>
        = accessibility_children_in_order;
    - accessibilityFocusedUIElement() -> Option<Retained<Element>> = accessibility_focused;
    - accessibilityHitTest(point: NSPoint) -> Option<Retained<AnyObject>> = accessibility_hit_test;
    - insertText_replacementRange(string: &AnyObject, replacement_range: NSRange) = insert_text;
    - doCommandBySelector(selector: Sel) = do_command_by_selector;
    - setMarkedText_selectedRange_replacementRange(
        string: &AnyObject,
        selected_range: NSRange,
        replacement_range: NSRange,
    ) = set_marked_text;
    - unmarkText() = unmark_text;
    - selectedRange() -> NSRange = selected_range;
    - markedRange() -> NSRange = marked_range;
    - hasMarkedText() -> bool = has_marked_text;
    - attributedSubstringForProposedRange_actualRange(
        range: NSRange,
        actual_range: *mut NSRange,
    ) -> Option<Retained<NSAttributedString>> = attributed_substring;
    - validAttributesForMarkedText() -> Retained<NSArray<NSAttributedStringKey>>
        = valid_attributes_for_marked_text;
    - firstRectForCharacterRange_actualRange(range: NSRange, actual_range: *mut NSRange) -> NSRect
        = first_rect_for_character_range;
    - characterIndexForPoint(point: NSPoint) -> NSUInteger = character_index_for_point;
}

// What macOS calls of a view.
#[expect(
    clippy::missing_const_for_fn,
    clippy::unused_self,
    reason = "macOS asks the object, whatever that needs"
)]
impl EditorView {
    fn accepts_first_responder(&self) -> bool {
        true
    }

    /// Light or dark changed: the next frame takes the other palette.
    fn view_did_change_effective_appearance(&self) {
        // While the app is busy, the change came from a call of its own,
        // which colours the title bar itself.
        if let Ok(state) = self.ivars().state.try_borrow() {
            let own = state.as_ref().and_then(|state| state.style.appearance);
            self.color_title_bar(own);
        }
        self.setNeedsDisplay(true);
    }

    /// Files and folders dragged over the view may be dropped.
    fn dragging_entered(&self, sender: &NSDraggingInfo) -> NSDragOperation {
        if dragged_paths(sender).is_empty() {
            NSDragOperation::None
        } else {
            NSDragOperation::Copy
        }
    }

    /// Dropped files open in this window, a dropped folder as Open opens it.
    fn perform_drag_operation(&self, sender: &NSDraggingInfo) -> bool {
        let paths = dragged_paths(sender);
        let dropped = !paths.is_empty();
        if dropped {
            self.dispatch(&Event::Dropped(paths));
        }
        dropped
    }

    fn is_opaque(&self) -> bool {
        true
    }

    fn make_backing_layer(&self) -> Retained<CAMetalLayer> {
        self.ivars().layer.clone()
    }

    /// The layer needs display. AppKit calls `updateLayer` and
    /// `drawRect:` for a layer of its own making only.
    fn display_layer(&self, _layer: &CALayer) {
        autoreleasepool(|| self.draw());
    }

    fn set_frame_size(&self, size: NSSize) {
        self.view_sets_frame_size(size);
        self.fit_to_backing();
    }

    fn view_did_change_backing_properties(&self) {
        self.view_changes_backing_properties();
        self.fit_to_backing();
    }

    /// Asked for a key with Command or Control and for a function key before
    /// the menu bar gets it: Option pressed twice and held takes Up and Down
    /// before Extend and Shrink Selection do (⌥ ↑, ⌥ ↓), and Control and Tab
    /// switch tabs, of which AppKit keeps the one with Shift for itself when no
    /// menu has it.
    fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
        self.key_is_looked_up(event)
            || self.key_for_terminal(event)
            || self.key_in_gestures(event)
            || self.key_switches_tabs(event)
            || self.key_in_no_menu(event)
            || self.view_performs_key_equivalent(event)
    }

    fn key_down(&self, event: &NSEvent) {
        // As over the system's own texts, the pointer is not in the way of
        // what is typed.
        NSCursor::setHiddenUntilMouseMoves(true);
        if self.key_is_looked_up(event)
            || self.key_for_terminal(event)
            || self.key_in_gestures(event)
        {
            return;
        }
        let flags = event.modifierFlags();
        // Return with Shift goes to the previous match of the search and with
        // Shift and Command types a new line into its query; the system's text
        // input would make both a plain new line. A composition under way, such
        // as a dead key, keeps the key. 36 is kVK_Return and 76
        // kVK_ANSI_KeypadEnter.
        if matches!(event.keyCode(), 36 | 76)
            && flags.intersects(NSEventModifierFlags::Shift | NSEventModifierFlags::Command)
            && !self.is_composing()
        {
            self.dispatch(&Event::Key {
                key: Key::Enter,
                modifiers: Modifiers {
                    shift: flags.contains(NSEventModifierFlags::Shift),
                    control: flags.contains(NSEventModifierFlags::Command),
                    alt: false,
                },
            });
            return;
        }
        if let Some(command) = command_beside_menu(event) {
            self.run_shortcut(command);
            return;
        }
        // The system's text input composes dead keys and text and calls back
        // insertText: or doCommandBySelector:.
        self.interpretKeyEvents(&NSArray::from_slice(&[event]));
    }

    /// Follows the modifier keys for the gestures of Option pressed twice and
    /// held and of Shift pressed twice; another modifier ends them, also one
    /// that is held.
    fn flags_changed(&self, event: &NSEvent) {
        let time = milliseconds(event.timestamp());
        let flags = event.modifierFlags();
        let others = NSEventModifierFlags::Control | NSEventModifierFlags::Command;
        let mut option = self.ivars().double_option.get();
        // 58 and 61 are kVK_Option and kVK_RightOption.
        if !matches!(event.keyCode(), 58 | 61)
            || flags.intersects(others | NSEventModifierFlags::Shift)
        {
            option.other_key(time);
        } else if flags.contains(NSEventModifierFlags::Option) {
            option.press(time);
        } else {
            option.release(time);
        }
        self.ivars().double_option.set(option);
        let mut shift = self.ivars().double_shift.get();
        let mut twice = false;
        // 56 and 60 are kVK_Shift and kVK_RightShift.
        if !matches!(event.keyCode(), 56 | 60)
            || flags.intersects(others | NSEventModifierFlags::Option)
        {
            shift.other_key(time);
        } else if flags.contains(NSEventModifierFlags::Shift) {
            shift.press(time);
        } else {
            twice = shift.release(time);
        }
        self.ivars().double_shift.set(shift);
        if twice {
            self.shift_pressed_twice();
        }
        self.view_changes_flags(event);
    }

    fn scroll_wheel(&self, event: &NSEvent) {
        let point = self.pixel_point(event);
        self.scroll(
            (event.scrollingDeltaX(), event.scrollingDeltaY()),
            event.hasPreciseScrollingDeltas(),
            point,
        );
    }

    /// The action of the menu bar's items, whose tags tell the commands.
    fn run_command(&self, sender: Option<&AnyObject>) {
        if let Some(command) = menu_bar::command_of(sender) {
            self.run_from_menu(command);
        }
    }

    // The six commands that the text fields of the system's panels have
    // as well come with the selectors of the system.

    /// The action of the menu item Undo (⌘ Z).
    fn undo(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::Undo);
    }

    /// The action of the menu item Redo (⌘ ⇧ Z).
    fn redo(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::Redo);
    }

    /// The action of the menu item Cut (⌘ X).
    fn cut(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::Cut);
    }

    /// The action of the menu item Copy (⌘ C).
    fn copy(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::Copy);
    }

    /// The action of the menu item Paste (⌘ V).
    fn paste(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::Paste);
    }

    /// The action of the menu item Select All (⌘ A).
    fn select_all(&self, _sender: Option<&AnyObject>) {
        self.run_from_menu(Command::SelectAll);
    }

    /// The action of the entries of the context menu: the tag is the entry's
    /// place in the menu. The command goes through the main queue, after the
    /// call that shows the menu.
    fn context_menu_entry(&self, sender: Option<&AnyObject>) {
        let item = sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>());
        let tag = item.and_then(|item| usize::try_from(item.tag()).ok());
        let command = tag.and_then(|tag| MENU.with(|menu| menu.borrow().get(tag).copied()));
        if let Some(command) = command {
            post(self.ivars().id.get(), Event::Command(command));
        }
    }

    /// The system's key for the menu of what has the keys, ⌃ ⏎ unless the user
    /// has it otherwise.
    fn show_context_menu(&self, _sender: Option<&AnyObject>) {
        self.end_gestures();
        self.dispatch(&Event::ContextMenu(None));
    }

    /// The secondary button asks for the context menu.
    fn right_mouse_down(&self, event: &NSEvent) {
        self.end_gestures();
        self.dispatch(&Event::ContextMenu(Some(self.pixel_point(event))));
    }

    /// The middle button closes a tab, and those of the thumb go back and
    /// forward. The system counts the buttons from zero on: left, right,
    /// middle, then the others.
    fn other_mouse_down(&self, event: &NSEvent) {
        self.end_gestures();
        match event.buttonNumber() {
            2 => {
                let (x, y) = self.pixel_point(event);
                self.dispatch(&Event::MiddlePress { x, y });
            }
            3 => self.dispatch(&Event::Command(Command::Back)),
            4 => self.dispatch(&Event::Command(Command::Forward)),
            _ => {}
        }
    }

    fn mouse_down(&self, event: &NSEvent) {
        self.end_gestures();
        // Control with a click is the secondary click on macOS.
        if event
            .modifierFlags()
            .contains(NSEventModifierFlags::Control)
        {
            self.dispatch(&Event::ContextMenu(Some(self.pixel_point(event))));
            return;
        }
        // The system counts the clicks in a row after its own settings.
        let clicks = u32::try_from(event.clickCount()).unwrap_or(1);
        self.mouse(event, MouseAction::Press { clicks });
    }

    fn mouse_dragged(&self, event: &NSEvent) {
        self.mouse(event, MouseAction::Drag);
    }

    fn mouse_up(&self, event: &NSEvent) {
        self.mouse(event, MouseAction::Release);
        let at = self.pixel_point(event);
        if self.ivars().pointer.get().is_some() {
            self.ivars().pointer.set(Some(at));
        }
        self.shape_pointer(at);
    }

    fn mouse_entered(&self, event: &NSEvent) {
        self.move_pointer(self.pixel_point(event));
    }

    fn mouse_moved(&self, event: &NSEvent) {
        self.move_pointer(self.pixel_point(event));
    }

    fn mouse_exited(&self, _event: &NSEvent) {
        self.leave_pointer();
    }

    /// AppKit asks for the shape of the pointer; the own answer of
    /// `NSView` is the arrow.
    fn cursor_update(&self, event: &NSEvent) {
        self.shape_pointer(self.pixel_point(event));
    }

    /// AppKit asks for each service, many times while the menu Services is
    /// open, whether this view has what the service takes and takes what it
    /// gives: text, and only a selected one goes out.
    fn valid_requestor(
        &self,
        taken: Option<&NSPasteboardType>,
        given: Option<&NSPasteboardType>,
    ) -> Option<Retained<AnyObject>> {
        let text = NSPasteboardTypeString;
        let is_text =
            |kind: Option<&NSPasteboardType>| kind.is_none_or(|kind| kind.isEqualToString(text));
        if is_text(taken) && is_text(given) && (taken.is_none() || self.has_selection()) {
            Some(self.retain().into())
        } else {
            self.view_finds_requestor(taken, given)
        }
    }
}

// For the menu bar.
impl EditorView {
    /// Before a menu of the menu bar shows: every command goes to this view,
    /// and what one of them switches has a check mark while it is on. A command
    /// without a key is dimmed while it can do nothing; the others are not,
    /// because their keys come this way.
    fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
        menu_bar::command_of(Some(item)).is_none_or(|command| {
            item.setState(if self.is_on(command) {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu::shortcut_label(command).is_some() || self.can_do(command)
        })
    }
}

// For the services of other programs.
impl EditorView {
    /// A service takes what Copy takes.
    fn write_selection(
        &self,
        pasteboard: &NSPasteboard,
        _types: &NSArray<NSPasteboardType>,
    ) -> bool {
        self.has_selection() && self.run_with(Command::Copy, pasteboard)
    }

    /// What a service gives comes as Paste brings it.
    fn read_selection(&self, pasteboard: &NSPasteboard) -> bool {
        self.run_with(Command::Paste, pasteboard)
    }
}

// What screen readers ask the window for. The view itself is no part of it, so
// that its parts lie right in the window.
impl EditorView {
    fn accessibility_children(&self) -> Option<Retained<NSArray<Element>>> {
        self.top_elements()
    }

    fn accessibility_children_in_order(&self) -> Option<Retained<NSArray<Element>>> {
        self.top_elements()
    }

    fn accessibility_focused(&self) -> Option<Retained<Element>> {
        self.focused_element()
    }

    fn accessibility_hit_test(&self, point: NSPoint) -> Option<Retained<AnyObject>> {
        let own = self.element_at(point).map(Into::into);
        // Between the parts lies the window.
        own.or_else(|| self.window().map(Into::into))
    }
}

impl EditorView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let state = ViewIvars {
            window: RefCell::new(None),
            layer: CAMetalLayer::new(),
            state: RefCell::new(None),
            marked: RefCell::new(None),
            double_option: Cell::new(DoublePress::default()),
            double_shift: Cell::new(DoublePress::default()),
            lookup: Cell::new(Lookup::Off),
            was_looked_up: Cell::new(false),
            deferred: RefCell::new(Vec::new()),
            id: Cell::new(0),
            wake: Cell::new(0),
            pointer: Cell::new(None),
            caret: Cell::new(None),
            before_full_screen: Cell::new(None),
            owed: Cell::new(Owed::Nothing),
            access: Access::default(),
        };
        let view = Self::initWithFrame(frame, state, mtm);
        view.setWantsLayer(true);
        view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::DuringViewResize);
        // A stale frame stays at the top left during a resize instead of being
        // stretched.
        view.setLayerContentsPlacement(NSViewLayerContentsPlacement::TopLeft);
        // The view learns where the pointer is without a button. The area
        // follows the size of the view, whatever its rectangle says.
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::CursorUpdate
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the owner is the view itself, which has the methods for
        // these events and which lets go of the area when it ends.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSRect::ZERO,
                options,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&area);
        view
    }

    /// Sets up the renderer on the view's layer and hands the view the app;
    /// with `capture`, its first frame is saved there for a check.
    fn start(&self, app: Box<dyn App>, capture: Option<PathBuf>) -> Result<(), Error> {
        self.ivars().id.set(app.window_id());
        let mut renderer = Renderer::new(self.ivars().layer.clone(), capture.is_some())?;
        let style = app.style();
        let appearance = style.appearance;
        renderer.choose_fonts(&style);
        *self.ivars().state.borrow_mut() = Some(ViewState {
            title: app.title(),
            style,
            language: None,
            app,
            renderer,
            size: (0, 0),
            scale: 1.0,
            capture,
        });
        self.take_appearance(appearance);
        self.fit_to_backing();
        Ok(())
    }

    /// Lets the system draw the title bar of the window light or dark as the
    /// app wants it, or else as everywhere.
    fn take_appearance(&self, appearance: Option<Appearance>) {
        let (light, dark) = (NSAppearanceNameAqua, NSAppearanceNameDarkAqua);
        let own = appearance.and_then(|appearance| {
            NSAppearance::appearanceNamed(match appearance {
                Appearance::Light => light,
                Appearance::Dark => dark,
            })
        });
        if let Some(window) = self.window() {
            window.setAppearance(own.as_deref());
        }
        self.color_title_bar(appearance);
    }

    /// Gives the title bar, which the system draws, the ground on which the
    /// islands of the window stand: light or dark as the app wants it, or else
    /// as everywhere.
    fn color_title_bar(&self, appearance: Option<Appearance>) {
        let appearance = appearance.unwrap_or_else(system_appearance);
        let ground = appearance.palette().frame.to_f32().map(f64::from);
        let [red, green, blue, alpha] = ground;
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, alpha);
        if let Some(window) = self.window() {
            window.setTitlebarAppearsTransparent(true);
            window.setBackgroundColor(Some(&color));
        }
    }

    /// Asks the app whether the window may close; no while an app is busy.
    /// One that stays is drawn again, because the question can have brought
    /// another tab to the front.
    fn may_close(&self, leave: Leave) -> bool {
        self.finish_composition();
        let mut may_close = false;
        self.call_app(|app, platform| {
            may_close = match leave {
                Leave::Window => app.close_requested(platform),
                Leave::Program => app.may_quit(platform),
                Leave::Session => app.may_session_end(platform),
            };
            !may_close
        });
        may_close
    }

    /// Whether the app has text to give to a service.
    fn has_selection(&self) -> bool {
        let state = self.ivars().state.try_borrow();
        state.is_ok_and(|state| {
            let app = state.as_ref().map(|state| &state.app);
            app.is_some_and(|app| app.has_selection())
        })
    }

    /// Whether `command` switches something that is on.
    fn is_on(&self, command: Command) -> bool {
        let state = self.ivars().state.try_borrow();
        state.is_ok_and(|state| {
            let app = state.as_ref().map(|state| &state.app);
            app.is_some_and(|app| app.is_on(command))
        })
    }

    /// Whether `command` would do something now.
    fn can_do(&self, command: Command) -> bool {
        let state = self.ivars().state.try_borrow();
        state.is_ok_and(|state| {
            let app = state.as_ref().map(|state| &state.app);
            app.is_some_and(|app| app.can_do(command))
        })
    }

    /// Whether a terminal has the keys.
    fn has_raw_keys(&self) -> bool {
        self.ask_app(|app| app.has_raw_keys()) == Some(true)
    }

    /// Whether the app waits for the keys of a shortcut.
    fn waits_for_keys(&self) -> bool {
        self.ask_app(|app| app.waits_for_keys()) == Some(true)
    }

    /// What the app answers; nothing while a call holds it.
    fn ask_app<T>(&self, question: fn(&dyn App) -> T) -> Option<T> {
        let state = self.ivars().state.try_borrow().ok()?;
        state.as_ref().map(|state| question(&*state.app))
    }

    /// Runs `command`, Copy or Paste, with `pasteboard` in the place of the
    /// clipboard; returns whether the app was free for it.
    fn run_with(&self, command: Command, pasteboard: &NSPasteboard) -> bool {
        let viewport = {
            let Ok(state) = self.ivars().state.try_borrow() else {
                return false;
            };
            state.as_ref().map(ViewState::viewport)
        };
        let Some(viewport) = viewport else {
            return false;
        };
        let ran = self.call_app(|app, platform| {
            platform.service = Some(pasteboard.retain());
            app.handle(&Event::Command(command), &viewport, platform)
        });
        ran.is_some()
    }

    /// Calls the app with the services of macOS, then shows its title, style
    /// and language and asks for a new frame if the call says so; `None`
    /// while another call holds the app, such as one that shows a modal
    /// dialog.
    fn call_app(&self, call: impl FnOnce(&mut dyn App, &mut MacPlatform) -> bool) -> Option<bool> {
        if BUSY.get() {
            return None;
        }
        let (redraw, title, appearance, language) = {
            let Ok(mut state) = self.ivars().state.try_borrow_mut() else {
                return None;
            };
            let state = state.as_mut()?;
            let mut platform = MacPlatform {
                mtm: self.mtm(),
                window: self.ivars().id.get(),
                service: None,
            };
            BUSY.set(true);
            let redraw = call(state.app.as_mut(), &mut platform);
            BUSY.set(false);
            let title = state.app.title();
            let title = (title != state.title).then(|| NSString::from_str(&title));
            if let Some(title) = &title {
                state.title = title.to_string();
            }
            let style = state.app.style();
            let is_new = style != state.style;
            if !style.has_fonts_of(&state.style) {
                state.renderer.choose_fonts(&style);
            }
            let appearance = is_new.then_some(style.appearance);
            state.style = style;
            let language = state.app.language();
            let is_other = state.language.replace(language) != Some(language);
            let language = is_other.then_some(language);
            (redraw || is_new, title, appearance, language)
        };
        wake_waiting();
        if let Some(language) = language {
            menu_bar::show(self.mtm(), language);
        }
        if let Some((window, title)) = self.window().zip(title) {
            window.setTitle(&title);
        }
        if let Some(appearance) = appearance {
            self.take_appearance(appearance);
        }
        if redraw {
            self.access().grow_old();
            self.setNeedsDisplay(true);
            // What lies under a pointer at rest may have changed.
            if let Some(at) = self.ivars().pointer.get() {
                self.shape_pointer(at);
            }
        }
        Some(redraw)
    }

    /// Hands `event` to the app, then the events that waited meanwhile, in
    /// their order.
    fn dispatch(&self, event: &Event) {
        if event.ends_composition() {
            self.finish_composition();
        }
        let mut next = Some(event.clone());
        while let Some(event) = next.take() {
            if BUSY.get() {
                // A modal dialog of an app runs the event loop: the event
                // waits for the end of that call.
                self.ivars().deferred.borrow_mut().push(event);
                return;
            }
            let viewport = match self.ivars().state.try_borrow() {
                Ok(state) => match state.as_ref() {
                    Some(state) => state.viewport(),
                    None => return,
                },
                Err(_) => {
                    // A modal dialog runs the event loop while a call holds
                    // the app: the event waits for the end of that call.
                    self.ivars().deferred.borrow_mut().push(event);
                    return;
                }
            };
            self.call_app(|app, platform| app.handle(&event, &viewport, platform));
            let mut deferred = self.ivars().deferred.borrow_mut();
            if !deferred.is_empty() {
                next = Some(deferred.remove(0));
            }
        }
    }

    /// Hands the app the events that waited while an app was busy.
    fn dispatch_waiting(&self) {
        let first = {
            let mut deferred = self.ivars().deferred.borrow_mut();
            if deferred.is_empty() {
                return;
            }
            deferred.remove(0)
        };
        self.dispatch(&first);
    }

    /// What screen readers know of the window.
    pub(crate) fn access(&self) -> &Access {
        &self.ivars().access
    }

    /// The number of the window.
    pub(crate) fn number(&self) -> u64 {
        self.ivars().id.get()
    }

    /// Whether the window has the keys.
    pub(crate) fn has_keys(&self) -> bool {
        self.window().is_some_and(|window| window.isKeyWindow())
    }

    /// What the window says of itself, for whoever asks; nothing once it is closed.
    /// While an app is busy it is what was said last.
    pub(crate) fn described(&self) -> Option<Rc<Described>> {
        if self.access().is_closed() {
            return None;
        }
        if let Some(own) = self.access().fresh() {
            return Some(own);
        }
        if !BUSY.get()
            && let Ok(mut state) = self.ivars().state.try_borrow_mut()
            && let Some(state) = state.as_mut()
        {
            let viewport = Viewport {
                describes: true,
                ..state.viewport()
            };
            let mut frame = state.app.frame(&viewport);
            let own = self.access().renew(&mut frame, viewport.area());
            state.app.reuse(frame);
            return Some(own);
        }
        self.access().last()
    }

    /// `rect` of the core, in pixels from the top left corner of the view, on
    /// the screen as AppKit counts, from the bottom.
    pub(crate) fn on_screen(&self, rect: Rect) -> NSRect {
        let height = self.convertRectToBacking(self.bounds()).size.height;
        let own = NSRect::new(
            NSPoint::new(f64::from(rect.x), height - f64::from(rect.y + rect.height)),
            NSSize::new(f64::from(rect.width), f64::from(rect.height)),
        );
        let in_window = self.convertRect_toView(self.convertRectFromBacking(own), None);
        self.window()
            .map_or(in_window, |window| window.convertRectToScreen(in_window))
    }

    /// The point `point` of the screen in pixels from the top left corner of the
    /// view.
    pub(crate) fn point_in_view(&self, point: NSPoint) -> (f32, f32) {
        let Some(window) = self.window() else {
            return (-1.0, -1.0);
        };
        self.pixels_of(window.convertPointFromScreen(point))
    }
}

/// Whether a check runs (`BRACEFLY_CAPTURE`): the editor then does not make
/// itself the active application, so that the keys of the person at the
/// computer stay with the program they type into, and nobody answers an
/// alert.
pub(crate) fn quiet() -> bool {
    std::env::var_os("BRACEFLY_CAPTURE").is_some()
}

#[cfg(test)]
mod tests {
    use super::EditorView;
    use crate::apple::tests::on_a_mac::compared_with_macos;

    #[test]
    fn macos_can_call_what_it_wants_to() {
        let compared = compared_with_macos::<EditorView>();
        assert!(compared >= 30, "{compared}");
    }
}
