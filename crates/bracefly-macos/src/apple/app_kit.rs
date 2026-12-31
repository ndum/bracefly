//! AppKit: the application, its windows and views, menus, panels and the pasteboard.

use super::*;

/// What a box answers, and the button that the user pressed in it.
pub(crate) type NSModalResponse = NSInteger;
pub(crate) const NSAlertFirstButtonReturn: NSModalResponse = 1000;
pub(crate) const NSAlertSecondButtonReturn: NSModalResponse = 1001;
pub(crate) const NSModalResponseOK: NSModalResponse = 1;

/// Whether an item of a menu has a check mark.
pub(crate) type NSControlStateValue = NSInteger;
pub(crate) const NSControlStateValueOff: NSControlStateValue = 0;
pub(crate) const NSControlStateValueOn: NSControlStateValue = 1;

/// What a pasteboard holds something as.
pub(crate) type NSPasteboardType = NSString;

numbers! {
    NSAlertStyle(NSUInteger) {
        Warning = 0,
        Informational = 1,
    }
    NSApplicationActivationPolicy(NSInteger) {
        Regular = 0,
    }
    NSApplicationTerminateReply(NSUInteger) {
        TerminateCancel = 0,
        TerminateNow = 1,
    }
    NSBackingStoreType(NSUInteger) {
        Buffered = 2,
    }
    NSEventType(NSUInteger) {
        KeyDown = 10,
        ApplicationDefined = 15,
    }
    NSRequestUserAttentionType(NSUInteger) {
        InformationalRequest = 10,
    }
    NSViewLayerContentsPlacement(NSInteger) {
        TopLeft = 11,
    }
    NSViewLayerContentsRedrawPolicy(NSInteger) {
        DuringViewResize = 2,
    }
}

flags! {
    NSDragOperation(NSUInteger) {
        None = 0,
        Copy = 1,
    }
    NSEventModifierFlags(NSUInteger) {
        Shift = 1 << 17,
        Control = 1 << 18,
        Option = 1 << 19,
        Command = 1 << 20,
        Function = 1 << 23,
    }
    NSTrackingAreaOptions(NSUInteger) {
        MouseEnteredAndExited = 0x01,
        MouseMoved = 0x02,
        CursorUpdate = 0x04,
        ActiveInKeyWindow = 0x20,
        InVisibleRect = 0x200,
    }
    NSWindowOcclusionState(NSUInteger) {
        Visible = 1 << 1,
    }
    NSWindowStyleMask(NSUInteger) {
        Titled = 1 << 0,
        Closable = 1 << 1,
        Miniaturizable = 1 << 2,
        Resizable = 1 << 3,
    }
}

#[cfg_attr(target_os = "macos", link(name = "AppKit", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static NSAppearanceNameAqua: &'static NSString;
    pub(crate) safe static NSAppearanceNameDarkAqua: &'static NSString;
    pub(crate) safe static NSPasteboardTypeFileURL: &'static NSPasteboardType;
    pub(crate) safe static NSPasteboardTypeString: &'static NSPasteboardType;
}

classes! {
    NSAlert: NSObject, main {
        + new() -> Retained<Self>;
        - addButtonWithTitle(title: &NSString) -> Retained<NSButton>;
        - runModal() -> NSModalResponse;
        - setAlertStyle(style: NSAlertStyle);
        - setInformativeText(text: &NSString);
        - setMessageText(text: &NSString);
    }

    NSAppearance: NSObject {
        + appearanceNamed(name: &NSString) -> Option<Retained<NSAppearance>>;
        - bestMatchFromAppearancesWithNames(names: &NSArray<NSString>)
            -> Option<Retained<NSString>>;
    }

    NSApplication: NSResponder, main {
        + sharedApplication() -> Retained<NSApplication>;
        - activate();
        - currentEvent() -> Option<Retained<NSEvent>>;
        - effectiveAppearance() -> Retained<NSAppearance>;
        - isActive() -> bool;
        - keyWindow() -> Option<Retained<NSWindow>>;
        - mainMenu() -> Option<Retained<NSMenu>>;
        - postEvent_atStart(event: &NSEvent, is_next: bool);
        - registerServicesMenuSendTypes_returnTypes(
            taken: &NSArray<NSPasteboardType>,
            given: &NSArray<NSPasteboardType>,
        );
        - requestUserAttention(kind: NSRequestUserAttentionType) -> NSInteger;
        - run();
        - setActivationPolicy(policy: NSApplicationActivationPolicy) -> bool;
        /// The application does not hold it.
        - setDelegate(delegate: Option<&NSApplicationDelegate>);
        - setHelpMenu(menu: Option<&NSMenu>);
        - setMainMenu(menu: Option<&NSMenu>);
        - setServicesMenu(menu: Option<&NSMenu>);
        - setWindowsMenu(menu: Option<&NSMenu>);
        - stop(sender: Option<&AnyObject>);
        - terminate(sender: Option<&AnyObject>);
    }

    NSButton: NSView, main {
        - setKeyEquivalent(key: &NSString);
        - setKeyEquivalentModifierMask(modifiers: NSEventModifierFlags);
    }

    NSColor: NSObject {
        + colorWithSRGBRed_green_blue_alpha(red: f64, green: f64, blue: f64, alpha: f64)
            -> Retained<NSColor>;
    }

    NSCursor: NSObject {
        + arrowCursor() -> Retained<NSCursor>;
        + columnResizeCursor() -> Retained<NSCursor>;
        + IBeamCursor() -> Retained<NSCursor>;
        + pointingHandCursor() -> Retained<NSCursor>;
        + rowResizeCursor() -> Retained<NSCursor>;
        + setHiddenUntilMouseMoves(yes: bool);
        - set();
    }

    NSEvent: NSObject {
        + otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            kind: NSEventType,
            location: NSPoint,
            modifiers: NSEventModifierFlags,
            time: f64,
            window: NSInteger,
            context: Option<&NSGraphicsContext>,
            subtype: i16,
            data1: NSInteger,
            data2: NSInteger,
        ) -> Option<Retained<NSEvent>>;
        - buttonNumber() -> NSInteger;
        - characters() -> Option<Retained<NSString>>;
        - charactersByApplyingModifiers(modifiers: NSEventModifierFlags)
            -> Option<Retained<NSString>>;
        - charactersIgnoringModifiers() -> Option<Retained<NSString>>;
        - clickCount() -> NSInteger;
        - hasPreciseScrollingDeltas() -> bool;
        - isARepeat() -> bool;
        - keyCode() -> u16;
        - locationInWindow() -> NSPoint;
        - modifierFlags() -> NSEventModifierFlags;
        - scrollingDeltaX() -> f64;
        - scrollingDeltaY() -> f64;
        - timestamp() -> f64;
        - r#type() -> NSEventType;
    }

    NSGraphicsContext: NSObject {
        + currentContext() -> Option<Retained<NSGraphicsContext>>;
        + graphicsContextWithCGContext_flipped(context: &CGContext, is_flipped: bool)
            -> Retained<NSGraphicsContext>;
        + setCurrentContext(context: Option<&NSGraphicsContext>);
    }

    NSImage: NSObject {
        new initWithData(data: &NSData) -> Option<Retained<Self>>;
        - drawInRect(place: NSRect);
    }

    NSMenu: NSObject, main {
        + new() -> Retained<Self>;
        new initWithTitle(title: &NSString) -> Retained<Self>;
        - addItem(item: &NSMenuItem);
        - itemAtIndex(index: NSInteger) -> Option<Retained<NSMenuItem>>;
        - itemWithTag(tag: NSInteger) -> Option<Retained<NSMenuItem>>;
        - performKeyEquivalent(event: &NSEvent) -> bool;
        - popUpMenuPositioningItem_atLocation_inView(
            item: Option<&NSMenuItem>,
            location: NSPoint,
            view: Option<&NSView>,
        ) -> bool;
        - setAutoenablesItems(yes: bool);
    }

    NSMenuItem: NSObject, main {
        + new() -> Retained<Self>;
        + separatorItem() -> Retained<NSMenuItem>;
        /// Whoever gets the action has a method of this name that takes the sender.
        new unsafe initWithTitle_action_keyEquivalent(
            title: &NSString,
            action: Option<Sel>,
            key: &NSString,
        ) -> Retained<Self>;
        - keyEquivalent() -> Retained<NSString>;
        - setEnabled(yes: bool);
        - setKeyEquivalent(key: &NSString);
        - setKeyEquivalentModifierMask(modifiers: NSEventModifierFlags);
        - setState(state: NSControlStateValue);
        - setSubmenu(menu: Option<&NSMenu>);
        - setTag(tag: NSInteger);
        /// The item does not hold it, and it has the method of the action.
        - unsafe setTarget(target: Option<&AnyObject>);
        - setTitle(title: &NSString);
        - submenu() -> Option<Retained<NSMenu>>;
        - tag() -> NSInteger;
    }

    NSOpenPanel: NSSavePanel, main {
        + openPanel() -> Retained<NSOpenPanel>;
        - setAllowsMultipleSelection(yes: bool);
        - setCanChooseDirectories(yes: bool);
        - setCanChooseFiles(yes: bool);
        - URLs() -> Retained<NSArray<NSURL>>;
    }

    NSPasteboard: NSObject {
        + generalPasteboard() -> Retained<NSPasteboard>;
        - clearContents() -> NSInteger;
        - pasteboardItems() -> Option<Retained<NSArray<NSPasteboardItem>>>;
        - setString_forType(text: &NSString, kind: &NSPasteboardType) -> bool;
        - stringForType(kind: &NSPasteboardType) -> Option<Retained<NSString>>;
    }

    NSPasteboardItem: NSObject {
        - stringForType(kind: &NSPasteboardType) -> Option<Retained<NSString>>;
    }

    NSResponder: NSObject, main {
        - interpretKeyEvents(events: &NSArray<NSEvent>);
    }

    NSSavePanel: NSWindow, main {
        + savePanel() -> Retained<NSSavePanel>;
        - runModal() -> NSModalResponse;
        - setDirectoryURL(folder: Option<&NSURL>);
        - setNameFieldStringValue(name: &NSString);
        - URL() -> Option<Retained<NSURL>>;
    }

    NSScreen: NSObject, main {
        - backingScaleFactor() -> f64;
        - frame() -> NSRect;
    }

    NSTextInputContext: NSObject, main {
        - discardMarkedText();
        - invalidateCharacterCoordinates();
    }

    NSTrackingArea: NSObject {
        /// The area does not hold its owner, which has the methods for the events.
        new unsafe initWithRect_options_owner_userInfo(
            place: NSRect,
            options: NSTrackingAreaOptions,
            owner: Option<&AnyObject>,
            info: Option<&NSDictionary<AnyObject, AnyObject>>,
        ) -> Retained<Self>;
    }

    NSView: NSResponder, main {
        - addTrackingArea(area: &NSTrackingArea);
        - bounds() -> NSRect;
        - convertPoint_fromView(point: NSPoint, view: Option<&NSView>) -> NSPoint;
        - convertRect_toView(rect: NSRect, view: Option<&NSView>) -> NSRect;
        - convertRectFromBacking(rect: NSRect) -> NSRect;
        - convertRectToBacking(rect: NSRect) -> NSRect;
        - inLiveResize() -> bool;
        - inputContext() -> Option<Retained<NSTextInputContext>>;
        - registerForDraggedTypes(kinds: &NSArray<NSPasteboardType>);
        - setLayerContentsPlacement(placement: NSViewLayerContentsPlacement);
        - setLayerContentsRedrawPolicy(policy: NSViewLayerContentsRedrawPolicy);
        - setNeedsDisplay(yes: bool);
        - setWantsLayer(yes: bool);
        - window() -> Option<Retained<NSWindow>>;
    }

    NSWindow: NSResponder, main {
        + setAllowsAutomaticWindowTabbing(yes: bool);
        new initWithContentRect_styleMask_backing_defer(
            content: NSRect,
            style: NSWindowStyleMask,
            backing: NSBackingStoreType,
            is_deferred: bool,
        ) -> Retained<Self>;
        - backingScaleFactor() -> f64;
        - cascadeTopLeftFromPoint(corner: NSPoint) -> NSPoint;
        - center();
        - close();
        - convertPointFromScreen(point: NSPoint) -> NSPoint;
        - convertRectToScreen(rect: NSRect) -> NSRect;
        - deminiaturize(sender: Option<&AnyObject>);
        - frame() -> NSRect;
        - isKeyWindow() -> bool;
        - isMiniaturized() -> bool;
        - isZoomed() -> bool;
        - makeFirstResponder(responder: Option<&NSResponder>) -> bool;
        - makeKeyAndOrderFront(sender: Option<&AnyObject>);
        - occlusionState() -> NSWindowOcclusionState;
        - performClose(sender: Option<&AnyObject>);
        - screen() -> Option<Retained<NSScreen>>;
        - setAppearance(appearance: Option<&NSAppearance>);
        - setBackgroundColor(color: Option<&NSColor>);
        - setContentView(view: Option<&NSView>);
        /// The window does not hold it.
        - setDelegate(delegate: Option<&NSWindowDelegate>);
        - setFrame_display(frame: NSRect, is_shown: bool);
        /// With yes, a window that closes lets go of itself, which whoever holds it has to
        /// know.
        - unsafe setReleasedWhenClosed(yes: bool);
        - setRestorable(yes: bool);
        - setTitle(title: &NSString);
        - setTitlebarAppearsTransparent(yes: bool);
        - zoom(sender: Option<&AnyObject>);
    }

    NSWorkspace: NSObject {
        + sharedWorkspace() -> Retained<NSWorkspace>;
        - activateFileViewerSelectingURLs(files: &NSArray<NSURL>);
        - isFilePackageAtPath(path: &NSString) -> bool;
        - openURL(address: &NSURL) -> bool;
    }

    NSApplicationDelegate: AnyObject, protocol {}
    /// What is dragged over a view.
    NSDraggingInfo: AnyObject, protocol {
        - draggingPasteboard() -> Retained<NSPasteboard>;
    }
    NSMenuItemValidation: AnyObject, protocol {}
    NSServicesMenuRequestor: AnyObject, protocol {}
    NSTextInputClient: AnyObject, protocol {}
    NSWindowDelegate: AnyObject, protocol {}
}

#[expect(clippy::unused_self, reason = "the object is the proof")]
impl NSResponder {
    /// A sign of the main thread, on which such an object lives.
    pub(crate) const fn mtm(&self) -> MainThreadMarker {
        // SAFETY: the object was made on that thread, and does not leave it.
        unsafe { MainThreadMarker::new_unchecked() }
    }
}
