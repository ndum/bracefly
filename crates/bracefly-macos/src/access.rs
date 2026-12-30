//! What VoiceOver and other programs learn of a window through NSAccessibility.
//!
//! The core describes a window in the same go as it draws it ([`bracefly_core::access`]).
//! AppKit asks the view for the parts of its window, and each part is an [`Element`], which
//! answers from the last description. All of these calls come on the main thread, some of
//! them in the middle of others, so that nothing is borrowed while AppKit is called. As
//! long as nobody asks, nothing is described.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use bracefly_core::access::{Act, News, Node, Part, Role, Span, Text, Unit, Window as Described};
use bracefly_core::frame::{Frame, Rect};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityButtonRole, NSAccessibilityCheckBoxRole, NSAccessibilityElement,
    NSAccessibilityFocusedUIElementChangedNotification, NSAccessibilityGroupRole,
    NSAccessibilityHeadingRole, NSAccessibilityImageRole, NSAccessibilityIncrementorRole,
    NSAccessibilityLayoutChangedNotification, NSAccessibilityLinkRole, NSAccessibilityListRole,
    NSAccessibilityMenuButtonRole, NSAccessibilityNotificationName, NSAccessibilityOutlineRole,
    NSAccessibilityOutlineRowSubrole, NSAccessibilityPopUpButtonRole,
    NSAccessibilityPostNotification, NSAccessibilityPostNotificationWithUserInfo,
    NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel, NSAccessibilityRadioButtonRole,
    NSAccessibilityRadioGroupRole, NSAccessibilityRole, NSAccessibilityRowCollapsedNotification,
    NSAccessibilityRowCountChangedNotification, NSAccessibilityRowExpandedNotification,
    NSAccessibilityRowRole, NSAccessibilitySecureTextFieldSubrole,
    NSAccessibilitySelectedChildrenChangedNotification,
    NSAccessibilitySelectedRowsChangedNotification, NSAccessibilitySelectedTextChangedNotification,
    NSAccessibilityStaticTextRole, NSAccessibilitySubrole, NSAccessibilitySwitchSubrole,
    NSAccessibilityTabButtonSubrole, NSAccessibilityTabGroupRole, NSAccessibilityTextAreaRole,
    NSAccessibilityTextFieldRole, NSAccessibilityTitleChangedNotification,
    NSAccessibilityToggleSubrole, NSAccessibilityToolbarRole,
    NSAccessibilityUIElementDestroyedNotification, NSAccessibilityUnignoredAncestor,
    NSAccessibilityUnknownRole, NSAccessibilityValueChangedNotification,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSDictionary, NSInteger, NSNumber, NSObjectProtocol, NSPoint,
    NSRange, NSRect, NSString, NSValue,
};

use crate::units::Units;
use crate::window::{EditorView, view_with};

/// The longest text that is told as the value of its part, in bytes, because macOS can ask
/// for it after every key. Of a longer one that is what shows; the rest is read piece by
/// piece.
const LONGEST_VALUE: usize = 1 << 20;

/// What a window has for the programs that read it.
#[derive(Default)]
pub(crate) struct Access {
    /// What the window is for whoever asks; none as long as nobody did.
    now: RefCell<Option<Rc<Described>>>,
    /// What it was when the news were told last.
    told: RefCell<Option<Rc<Described>>>,
    /// Whether the window shows something else since `now` was made.
    is_old: Cell<bool>,
    is_closed: Cell<bool>,
    /// The elements that somebody knows, by the numbers of their parts.
    elements: RefCell<HashMap<u64, Retained<Element>>>,
}

/// What is new in a window, for whoever listens.
struct Renewed {
    before: Rc<Described>,
    tree: Rc<Described>,
    news: Vec<News>,
    /// The elements of the parts that are gone.
    gone: Vec<Retained<Element>>,
}

impl Access {
    /// Whether the next frame is to be described: somebody asked for the window before.
    pub(crate) fn listens(&self) -> bool {
        self.now.borrow().is_some()
    }

    /// The window shows something else than what was described.
    pub(crate) fn grow_old(&self) {
        self.is_old.set(true);
    }

    /// What was described last.
    pub(crate) fn last(&self) -> Option<Rc<Described>> {
        self.now.borrow().clone()
    }

    /// The same, unless the window shows something else since.
    pub(crate) fn fresh(&self) -> Option<Rc<Described>> {
        self.last().filter(|_| !self.is_old.get())
    }

    /// The parts of `frame`, which shows in `area`, are what the window shows now.
    pub(crate) fn renew(&self, frame: &mut Frame, area: Rect) -> Rc<Described> {
        let before = self.last();
        let own = Rc::new(Described::of(frame, area, before.as_deref()));
        if before.is_none() {
            self.told.replace(Some(Rc::clone(&own)));
        }
        self.now.replace(Some(Rc::clone(&own)));
        self.is_old.set(false);
        own
    }

    /// The element of the part `id` of the window numbered `window`, always the same one.
    fn element(&self, mtm: MainThreadMarker, window: u64, id: u64) -> Retained<Element> {
        let known = self.elements.borrow().get(&id).cloned();
        known.unwrap_or_else(|| {
            let own = Element::new(mtm, window, id);
            self.elements.borrow_mut().insert(id, own.clone());
            own
        })
    }

    /// What is new since this was asked last.
    fn renewed(&self) -> Option<Renewed> {
        let tree = self.last()?;
        let before = self.told.replace(Some(Rc::clone(&tree)))?;
        if Rc::ptr_eq(&before, &tree) {
            return None;
        }
        let mut gone = Vec::new();
        self.elements.borrow_mut().retain(|id, element| {
            let is_there = tree.node(*id).is_some();
            if !is_there {
                gone.push(element.clone());
            }
            is_there
        });
        let mut news = tree.since(&before);
        // VoiceOver says what became of a switch with the keys when that comes last.
        let keys = tree.focus().id;
        news.sort_by_key(|news| *news == News::On(keys));
        Some(Renewed {
            before,
            tree,
            news,
            gone,
        })
    }

    /// Whether the window is gone, of which nobody learns anything any more.
    pub(crate) fn is_closed(&self) -> bool {
        self.is_closed.get()
    }

    /// The window is gone, and whoever knows its elements lets go of them.
    pub(crate) fn close(&self) {
        self.is_closed.set(true);
        self.now.replace(None);
        self.told.replace(None);
        for element in self.elements.take().into_values() {
            // SAFETY: a constant of AppKit.
            post(&element, unsafe {
                NSAccessibilityUIElementDestroyedNotification
            });
        }
    }
}

/// Tells whoever listens that `name` happened to `object`.
fn post(object: &AnyObject, name: &NSAccessibilityNotificationName) {
    // SAFETY: an element of a window, or a window.
    unsafe { NSAccessibilityPostNotification(object, name) };
}

/// Has whoever listens say `text` at once.
fn announce(window: &AnyObject, text: &str) {
    let text = NSString::from_str(text);
    // It waits for what is being said, such as the name of the box that just opened.
    let level = NSNumber::new_isize(NSAccessibilityPriorityLevel::Medium.0);
    // SAFETY: constants of AppKit, a window, and the two values that belong to the keys.
    unsafe {
        let keys = [NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey];
        let own: [&AnyObject; 2] = [&text, &level];
        let info = NSDictionary::from_slices(&keys, &own);
        let name = NSAccessibilityAnnouncementRequestedNotification;
        NSAccessibilityPostNotificationWithUserInfo(window, name, Some(&info));
    }
}

/// Tells whoever listens what is new in `view` since the last time.
pub(crate) fn tell(view: &EditorView) {
    let Some(renewed) = view.access().renewed() else {
        return;
    };
    let Some(window) = view.window() else {
        return;
    };
    for news in &renewed.news {
        tell_one(view, &window, &renewed, news);
    }
    // First what has the keys now, then that the part that had them is gone.
    for element in &renewed.gone {
        // SAFETY: a constant of AppKit.
        post(element, unsafe {
            NSAccessibilityUIElementDestroyedNotification
        });
    }
}

/// Tells whoever listens of `news` in what `view` in `window` shows.
fn tell_one(view: &EditorView, window: &AnyObject, renewed: &Renewed, news: &News) {
    let tree = &renewed.tree;
    let tell = |id: u64, name: &NSAccessibilityNotificationName| {
        if id == 0 {
            post(window, name);
        } else {
            post(&view.element(id), name);
        }
    };
    let role_of = |id: u64| tree.node(id).map(|node| node.part.role);
    let count_of = |tree: &Described, id: u64| tree.node(id).map(|node| node.children.len());
    // SAFETY: constants of AppKit.
    unsafe {
        match *news {
            // What happens in a window without the keys does not interrupt the user.
            News::Focus(_) | News::Said(_) if !view.has_keys() => {}
            News::Focus(id) => tell(id, NSAccessibilityFocusedUIElementChangedNotification),
            News::Text(id) | News::Value(id) | News::On(id) => {
                tell(id, NSAccessibilityValueChangedNotification);
            }
            News::Cursor(id) => tell(id, NSAccessibilitySelectedTextChangedNotification),
            News::Name(id) => {
                let is_value = tree.node(id).is_some_and(is_words);
                tell(
                    id,
                    if is_value {
                        NSAccessibilityValueChangedNotification
                    } else {
                        NSAccessibilityTitleChangedNotification
                    },
                );
            }
            News::Chosen(id) => {
                let parent = tree.node(id).and_then(|node| tree.parent_of(node));
                if let Some(parent) = parent.filter(|parent| parent.id != 0) {
                    tell(
                        parent.id,
                        if parent.part.role == Role::Tree {
                            NSAccessibilitySelectedRowsChangedNotification
                        } else {
                            NSAccessibilitySelectedChildrenChangedNotification
                        },
                    );
                }
                if matches!(role_of(id), Some(Role::Tab | Role::Option)) {
                    tell(id, NSAccessibilityValueChangedNotification);
                }
            }
            News::Open(id) => {
                let is_open = tree.node(id).and_then(|node| node.part.state.is_open);
                let name = match (role_of(id), is_open) {
                    (Some(Role::TreeItem), Some(true)) => NSAccessibilityRowExpandedNotification,
                    (Some(Role::TreeItem), _) => NSAccessibilityRowCollapsedNotification,
                    _ => NSAccessibilityValueChangedNotification,
                };
                tell(id, name);
            }
            News::Parts(id) => {
                // A tree that only scrolls has no other rows than before.
                let has_more = count_of(&renewed.before, id) != count_of(tree, id);
                tell(
                    id,
                    if has_more && role_of(id) == Some(Role::Tree) {
                        NSAccessibilityRowCountChangedNotification
                    } else {
                        NSAccessibilityLayoutChangedNotification
                    },
                );
            }
            News::Said(ref text) => announce(window, text),
        }
    }
}

/// Whether `node` is nothing but words, which macOS has as the value of a text. Nobody
/// reaches what lies in such a text, so one with links or buttons in it is a group.
fn is_words(node: &Node) -> bool {
    let is_row = matches!(node.part.role, Role::Label | Role::ListItem);
    is_row && node.part.state.is_on.is_none() && node.children.is_empty()
}

/// What a control of macOS would be in the place of `node`, and what kind of it.
fn role_of(
    node: &Node,
) -> (
    &'static NSAccessibilityRole,
    Option<&'static NSAccessibilitySubrole>,
) {
    let part = &node.part;
    // SAFETY: constants of AppKit.
    unsafe {
        match part.role {
            Role::Window | Role::Group | Role::StatusBar => (NSAccessibilityGroupRole, None),
            Role::Toolbar | Role::MenuBar => (NSAccessibilityToolbarRole, None),
            Role::Menu => (NSAccessibilityMenuButtonRole, None),
            Role::TabList => (NSAccessibilityTabGroupRole, None),
            Role::Tab => (
                NSAccessibilityRadioButtonRole,
                Some(NSAccessibilityTabButtonSubrole),
            ),
            Role::Tree => (NSAccessibilityOutlineRole, None),
            Role::TreeItem => (
                NSAccessibilityRowRole,
                Some(NSAccessibilityOutlineRowSubrole),
            ),
            Role::List => (NSAccessibilityListRole, None),
            Role::ListItem | Role::Label if is_words(node) => (NSAccessibilityStaticTextRole, None),
            Role::ListItem | Role::Label if part.state.is_on.is_none() => {
                (NSAccessibilityGroupRole, None)
            }
            Role::ListItem | Role::Label | Role::CheckBox => (NSAccessibilityCheckBoxRole, None),
            Role::Button => (NSAccessibilityButtonRole, None),
            Role::Toggle => (
                NSAccessibilityCheckBoxRole,
                Some(NSAccessibilityToggleSubrole),
            ),
            Role::Switch => (
                NSAccessibilityCheckBoxRole,
                Some(NSAccessibilitySwitchSubrole),
            ),
            Role::Choice => (NSAccessibilityRadioGroupRole, None),
            Role::Option => (NSAccessibilityRadioButtonRole, None),
            Role::Number => (NSAccessibilityIncrementorRole, None),
            Role::Picker => (NSAccessibilityPopUpButtonRole, None),
            Role::Field if part.state.is_secret => (
                NSAccessibilityTextFieldRole,
                Some(NSAccessibilitySecureTextFieldSubrole),
            ),
            Role::Field if part.text.as_ref().is_some_and(|text| text.has_lines) => {
                (NSAccessibilityTextAreaRole, None)
            }
            Role::Field => (NSAccessibilityTextFieldRole, None),
            Role::Heading => (NSAccessibilityHeadingRole, None),
            Role::Link => (NSAccessibilityLinkRole, None),
            Role::Picture => (NSAccessibilityImageRole, None),
        }
    }
}

/// The value of `node` in `tree`, which `view` shows: words, a number, or whether it is on.
fn value_of(view: &EditorView, tree: &Described, node: &Node) -> Option<Retained<AnyObject>> {
    let part = &node.part;
    let words = |text: &str| Some(NSString::from_str(text).into());
    let truth = |is_it: bool| Some(NSNumber::new_bool(is_it).into());
    if let Some(is_on) = part.state.is_on {
        return truth(is_on);
    }
    match part.role {
        Role::Label | Role::ListItem if is_words(node) => words(&part.spoken()),
        Role::Tab | Role::Option => truth(part.state.is_selected == Some(true)),
        Role::TabList => {
            let mut tabs = tree.parts_of(node);
            let own = tabs.find(|tab| tab.part.state.is_selected == Some(true))?;
            Some(view.element(own.id).into())
        }
        Role::Heading => Some(NSNumber::new_usize(part.level.unwrap_or(1)).into()),
        Role::Number | Role::Choice | Role::Picker => words(&part.value),
        Role::Field => {
            let text = part.text.as_deref()?;
            let span = if text.content.len_bytes() > LONGEST_VALUE {
                Units::shown(text).span(text)
            } else {
                Span {
                    start: 0,
                    end: text.content.len_bytes(),
                }
            };
            words(&text.read(span, None))
        }
        _ => None,
    }
}

/// Which part of which window an element is.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    window: u64,
    id: u64,
}

define_class!(
    /// A part of a window as AppKit knows it. It stays as long as the part is there, and
    /// answers nothing once that is gone.
    // SAFETY: NSAccessibilityElement has no requirements for its subclasses, and this one
    // does not implement Drop.
    #[unsafe(super(NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[name = "BraceflyElement"]
    #[ivars = Place]
    pub(crate) struct Element;

    // SAFETY: the protocol has no requirements.
    unsafe impl NSObjectProtocol for Element {}

    // What it is.
    impl Element {
        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Option<Retained<NSString>> {
            let own = self.with(|_, _, node| role_of(node).0);
            // SAFETY: a constant of AppKit, for a part that is gone.
            Some(own.unwrap_or(unsafe { NSAccessibilityUnknownRole }).into())
        }

        #[unsafe(method_id(accessibilitySubrole))]
        fn subrole(&self) -> Option<Retained<NSString>> {
            let own = self.with(|_, _, node| role_of(node).1.map(Into::into));
            own.flatten()
        }

        #[unsafe(method_id(accessibilityTitle))]
        fn title(&self) -> Option<Retained<NSString>> {
            let own = self.with(|_, _, node| {
                let is_named = !is_words(node);
                is_named.then(|| NSString::from_str(&node.part.spoken()))
            });
            own.flatten()
        }

        #[unsafe(method_id(accessibilityHelp))]
        fn help(&self) -> Option<Retained<NSString>> {
            let own = self.with(|_, _, node| {
                // The system has no place of its own for the keys of a button.
                let words = [node.part.help(), node.part.keys.as_str()];
                let words: Vec<&str> = { words.into_iter() }
                    .filter(|word| !word.is_empty())
                    .collect();
                (!words.is_empty()).then(|| NSString::from_str(&words.join(", ")))
            });
            own.flatten()
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<AnyObject>> {
            self.with(value_of).flatten()
        }

        /// Only what is short can be written as a whole. Of a longer text VoiceOver wants
        /// to hear all the same that its value can be set, or it takes it for one that
        /// nobody types into.
        #[unsafe(method(setAccessibilityValue:))]
        fn set_value(&self, value: Option<&AnyObject>) {
            let text = value.and_then(|own| own.downcast_ref::<NSString>());
            let is_written = self.is(Part::is_written);
            if let Some(text) = text.filter(|_| is_written) {
                self.ask(|id| Act::Write(id, crate::plain(text)));
            }
        }

        #[unsafe(method(isAccessibilityEnabled))]
        fn is_enabled(&self) -> bool {
            self.is(|part| !part.state.is_disabled)
        }

        #[unsafe(method(accessibilityNotifiesWhenDestroyed))]
        fn notifies_when_destroyed(&self) -> bool {
            true
        }
    }

    // Where it is, and what is around it.
    impl Element {
        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            let own = self.with(|view, _, node| view.on_screen(node.part.rect));
            own.unwrap_or(NSRect::ZERO)
        }

        #[unsafe(method_id(accessibilityParent))]
        fn parent(&self) -> Option<Retained<AnyObject>> {
            let own = self.with(|view, tree, node| {
                let parent = tree.parent_of(node).filter(|parent| parent.id != 0);
                match parent {
                    Some(parent) => Some(view.element(parent.id).into()),
                    // SAFETY: a view, which macOS leaves out for the window around it.
                    None => unsafe { NSAccessibilityUnignoredAncestor(view) },
                }
            });
            own.flatten()
        }

        #[unsafe(method_id(accessibilityWindow))]
        fn window(&self) -> Option<Retained<AnyObject>> {
            self.window_around()
        }

        #[unsafe(method_id(accessibilityTopLevelUIElement))]
        fn top_level(&self) -> Option<Retained<AnyObject>> {
            self.window_around()
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|_| true)
        }

        /// The order in which the core tells them, whatever lies higher.
        #[unsafe(method_id(accessibilityChildrenInNavigationOrder))]
        fn children_in_order(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|_| true)
        }

        #[unsafe(method_id(accessibilityVisibleChildren))]
        fn visible_children(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|_| true)
        }

        #[unsafe(method_id(accessibilitySelectedChildren))]
        fn selected_children(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(is_chosen)
        }

        #[unsafe(method_id(accessibilityTabs))]
        fn tabs(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|part| part.role == Role::Tab)
        }

        #[unsafe(method_id(accessibilityRows))]
        fn rows(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|part| part.role == Role::TreeItem)
        }

        #[unsafe(method_id(accessibilityVisibleRows))]
        fn visible_rows(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(|part| part.role == Role::TreeItem)
        }

        #[unsafe(method_id(accessibilitySelectedRows))]
        fn selected_rows(&self) -> Option<Retained<NSArray<Element>>> {
            self.parts(is_chosen)
        }

        /// The place of a row among those that show.
        #[unsafe(method(accessibilityIndex))]
        fn index(&self) -> NSInteger {
            let own = self.with(|_, tree, node| {
                let parent = tree.parent_of(node)?;
                let place = tree.parts_of(parent).position(|part| part.id == node.id);
                NSInteger::try_from(place?).ok()
            });
            own.flatten().unwrap_or(0)
        }

        #[unsafe(method(accessibilityDisclosureLevel))]
        fn level(&self) -> NSInteger {
            let level = self.with(|_, _, node| node.part.level.unwrap_or(1) - 1);
            level.and_then(|own| NSInteger::try_from(own).ok()).unwrap_or(0)
        }
    }

    // How it is, and what one can do with it.
    impl Element {
        #[unsafe(method(isAccessibilityFocused))]
        fn is_focused(&self) -> bool {
            self.with(|_, tree, node| tree.focus().id == node.id) == Some(true)
        }

        #[unsafe(method(setAccessibilityFocused:))]
        fn set_focused(&self, wanted: bool) {
            if wanted {
                self.ask(Act::Focus);
            }
        }

        #[unsafe(method(isAccessibilitySelected))]
        fn is_selected(&self) -> bool {
            self.is(is_chosen)
        }

        #[unsafe(method(setAccessibilitySelected:))]
        fn set_selected(&self, wanted: bool) {
            if wanted && !self.is(is_chosen) {
                self.ask(Act::Choose);
            }
        }

        #[unsafe(method(isAccessibilityDisclosed))]
        fn is_disclosed(&self) -> bool {
            self.is(|part| part.state.is_open == Some(true))
        }

        #[unsafe(method(setAccessibilityDisclosed:))]
        fn set_disclosed(&self, wanted: bool) {
            self.open(wanted);
        }

        #[unsafe(method(isAccessibilityExpanded))]
        fn is_expanded(&self) -> bool {
            self.is(|part| part.state.is_open == Some(true))
        }

        #[unsafe(method(setAccessibilityExpanded:))]
        fn set_expanded(&self, wanted: bool) {
            self.open(wanted);
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            // What has a tick or two states changes them, and a text takes the keys.
            let act = self.with(|_, _, node| match node.part.role {
                Role::Field => Act::Focus,
                _ if node.part.state.is_on.is_some() => Act::Turn,
                _ => Act::Press,
            });
            act.is_some_and(|act| self.ask(act))
        }

        #[unsafe(method(accessibilityPerformShowMenu))]
        fn show_menu(&self) -> bool {
            self.ask(Act::Menu)
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool {
            self.ask(|id| Act::Step(id, true))
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool {
            self.ask(|id| Act::Step(id, false))
        }

        /// Whether macOS can use `selector` with this part. The class has the methods for
        /// all kinds of parts.
        #[unsafe(method(isAccessibilitySelectorAllowed:))]
        fn allows(&self, selector: Sel) -> bool {
            let own = self.with(|_, _, node| allowed(&node.part, selector));
            own.flatten().unwrap_or_else(|| {
                // SAFETY: the signature of NSAccessibilityElement's method.
                unsafe { msg_send![super(self), isAccessibilitySelectorAllowed: selector] }
            })
        }
    }

    // Its text. macOS counts in units of UTF-16, and its lines from zero.
    impl Element {
        #[unsafe(method(accessibilityNumberOfCharacters))]
        fn character_count(&self) -> NSInteger {
            self.count(|text| text.content.len_utf16())
        }

        #[unsafe(method_id(accessibilitySelectedText))]
        fn selected_text(&self) -> Option<Retained<NSString>> {
            self.text(|_, text| {
                let own = Units::selected(text).span(text);
                NSString::from_str(&text.read(own, Some(LONGEST_VALUE)))
            })
        }

        #[unsafe(method(accessibilitySelectedTextRange))]
        fn selected_range(&self) -> NSRange {
            self.range(Units::selected)
        }

        #[unsafe(method(setAccessibilitySelectedTextRange:))]
        fn select(&self, range: NSRange) {
            let span = self.text(|_, text| units(range).span(text));
            if let Some(span) = span {
                self.ask(|id| Act::Select(id, span));
            }
        }

        #[unsafe(method_id(accessibilitySelectedTextRanges))]
        fn selected_ranges(&self) -> Option<Retained<NSArray<NSValue>>> {
            self.text(|_, text| {
                let all = Units::all_selected(text).into_iter();
                // SAFETY: a range of two numbers.
                let all = all.map(|own| unsafe { NSValue::valueWithRange(range(own)) });
                NSArray::from_retained_slice(&all.collect::<Vec<_>>())
            })
        }

        #[unsafe(method(accessibilityVisibleCharacterRange))]
        fn visible_range(&self) -> NSRange {
            self.range(Units::shown)
        }

        #[unsafe(method(accessibilityInsertionPointLineNumber))]
        fn line_of_the_cursor(&self) -> NSInteger {
            self.count(|text| text.content.byte_to_line(text.cursor().unwrap_or(0)))
        }

        #[unsafe(method_id(accessibilityStringForRange:))]
        fn string_for_range(&self, range: NSRange) -> Option<Retained<NSString>> {
            self.string(range)
        }

        #[unsafe(method_id(accessibilityAttributedStringForRange:))]
        fn attributed_for_range(&self, range: NSRange) -> Option<Retained<NSAttributedString>> {
            let own = self.string(range);
            own.map(|own| NSAttributedString::initWithString(NSAttributedString::alloc(), &own))
        }

        #[unsafe(method(accessibilityLineForIndex:))]
        fn line_for_index(&self, index: NSInteger) -> NSInteger {
            self.count(|text| Units::line_at(text, place(index)))
        }

        #[unsafe(method(accessibilityRangeForLine:))]
        fn range_for_line(&self, line: NSInteger) -> NSRange {
            self.range(|text| Units::line(text, place(line)).unwrap_or_default())
        }

        #[unsafe(method(accessibilityRangeForIndex:))]
        fn range_for_index(&self, index: NSInteger) -> NSRange {
            self.range(|text| Units::around(text, place(index), Unit::Character))
        }

        #[unsafe(method(accessibilityStyleRangeForIndex:))]
        fn style_range_for_index(&self, index: NSInteger) -> NSRange {
            self.range(|text| Units::around(text, place(index), Unit::Line))
        }

        #[unsafe(method(accessibilityRangeForPosition:))]
        fn range_for_position(&self, point: NSPoint) -> NSRange {
            let own = self.text(|view, text| {
                let (x, y) = view.point_in_view(point);
                let at = Units::of(text, Span::at(text.nearest(x, y))).start;
                range(Units::around(text, at, Unit::Character))
            });
            own.unwrap_or_default()
        }

        /// The place of `range` on the screen, or nothing of what does not show.
        #[unsafe(method(accessibilityFrameForRange:))]
        fn frame_for_range(&self, range: NSRange) -> NSRect {
            let own = self.text(|view, text| {
                let place = text.place(units(range).span(text));
                place.map(|own| view.on_screen(own))
            });
            own.flatten().unwrap_or(NSRect::ZERO)
        }
    }
);

/// Whether `part` is the chosen one among its like.
fn is_chosen(part: &Part) -> bool {
    part.state.is_selected == Some(true)
}

/// `units` as AppKit has them.
const fn range(units: Units) -> NSRange {
    NSRange::new(units.start, units.count)
}

const fn units(range: NSRange) -> Units {
    Units {
        start: range.location,
        count: range.length,
    }
}

/// A place in a text from AppKit, which can be below zero.
fn place(index: NSInteger) -> usize {
    usize::try_from(index).unwrap_or(0)
}

/// Whether macOS can use `selector` with `part`; `None` where that does not depend on what
/// the part is.
fn allowed(part: &Part, selector: Sel) -> Option<bool> {
    let is_one_of = |all: &[Sel]| all.contains(&selector);
    let of_texts = [
        sel!(accessibilityNumberOfCharacters),
        sel!(accessibilitySelectedText),
        sel!(accessibilitySelectedTextRange),
        sel!(accessibilitySelectedTextRanges),
        sel!(accessibilityVisibleCharacterRange),
        sel!(accessibilityInsertionPointLineNumber),
        sel!(accessibilityStringForRange:),
        sel!(accessibilityAttributedStringForRange:),
        sel!(accessibilityLineForIndex:),
        sel!(accessibilityRangeForLine:),
        sel!(accessibilityRangeForIndex:),
        sel!(accessibilityStyleRangeForIndex:),
        sel!(accessibilityRangeForPosition:),
        sel!(accessibilityFrameForRange:),
    ];
    let state = &part.state;
    let is_row = part.role == Role::TreeItem;
    let text = part.text.as_deref();
    if is_one_of(&of_texts) {
        return Some(text.is_some());
    }
    if selector == sel!(setAccessibilitySelectedTextRange:) {
        // In what a program wrote only the mouse selects.
        return Some(text.is_some_and(|text| text.first.is_none()));
    }
    if selector == sel!(setAccessibilitySelectedText:) {
        // Whoever wants to write at the cursor, such as a program for dictation, does it with
        // keys then.
        return Some(false);
    }
    if selector == sel!(setAccessibilityValue:) {
        let is_typed_in = part.role == Role::Field && text.is_some_and(|text| !text.is_fixed);
        return Some(is_typed_in || part.is_written());
    }
    if is_one_of(&[
        sel!(accessibilityRows),
        sel!(accessibilityVisibleRows),
        sel!(accessibilitySelectedRows),
    ]) {
        return Some(part.role == Role::Tree);
    }
    if is_one_of(&[sel!(accessibilityIndex), sel!(accessibilityDisclosureLevel)]) {
        return Some(is_row);
    }
    if is_one_of(&[
        sel!(isAccessibilityDisclosed),
        sel!(setAccessibilityDisclosed:),
    ]) {
        return Some(is_row && state.is_open.is_some());
    }
    if is_one_of(&[
        sel!(isAccessibilityExpanded),
        sel!(setAccessibilityExpanded:),
    ]) {
        return Some(!is_row && state.is_open.is_some());
    }
    if is_one_of(&[
        sel!(isAccessibilitySelected),
        sel!(setAccessibilitySelected:),
    ]) {
        return Some(state.is_selected.is_some());
    }
    if is_one_of(&[
        sel!(accessibilitySelectedChildren),
        sel!(accessibilityVisibleChildren),
    ]) {
        return Some(matches!(part.role, Role::List | Role::TabList));
    }
    if selector == sel!(accessibilityTabs) {
        return Some(part.role == Role::TabList);
    }
    if selector == sel!(setAccessibilityFocused:) {
        return Some(part.role == Role::Field);
    }
    if is_one_of(&[
        sel!(accessibilityPerformIncrement),
        sel!(accessibilityPerformDecrement),
    ]) {
        return Some(part.role == Role::Number && !state.is_disabled);
    }
    if selector == sel!(accessibilityPerformShowMenu) {
        return Some(matches!(
            part.role,
            Role::Field | Role::TreeItem | Role::Tab | Role::ListItem
        ));
    }
    if selector == sel!(accessibilityPerformPress) {
        let does_nothing = matches!(
            part.role,
            Role::Window
                | Role::Group
                | Role::Toolbar
                | Role::MenuBar
                | Role::TabList
                | Role::Tree
                | Role::List
                | Role::Choice
                | Role::Label
                | Role::Heading
                | Role::Picture
                | Role::StatusBar
        );
        return Some(!does_nothing && !state.is_disabled);
    }
    None
}

impl Element {
    fn new(mtm: MainThreadMarker, window: u64, id: u64) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Place { window, id });
        // SAFETY: the signature of NSObject's init.
        unsafe { msg_send![super(this), init] }
    }

    /// What `look` finds at the part, as long as that is there.
    fn with<T>(&self, look: impl FnOnce(&EditorView, &Described, &Node) -> T) -> Option<T> {
        let Place { window, id } = *self.ivars();
        let view = view_with(window)?;
        let tree = view.described()?;
        let node = tree.node(id)?;
        Some(look(&view, &tree, node))
    }

    /// Whether the part is there and as `look` says.
    fn is(&self, look: impl FnOnce(&Part) -> bool) -> bool {
        self.with(|_, _, node| look(&node.part)) == Some(true)
    }

    fn window_around(&self) -> Option<Retained<AnyObject>> {
        let view = view_with(self.ivars().window)?;
        Some(view.window()?.into())
    }

    /// Opens or closes the part, unless it is as `wanted` already.
    fn open(&self, wanted: bool) {
        if self.is(|part| part.state.is_open == Some(!wanted)) {
            self.ask(Act::Turn);
        }
    }

    /// Has the window do `act` with the part, once this call is over; returns whether the
    /// part is there.
    fn ask(&self, act: impl FnOnce(u64) -> Act) -> bool {
        let Place { window, id } = *self.ivars();
        let is_there = self.is(|_| true);
        if is_there {
            crate::window::act_later(window, act(id));
        }
        is_there
    }

    /// Those of the parts in it that are `wanted`.
    fn parts(&self, wanted: impl Fn(&Part) -> bool) -> Option<Retained<NSArray<Self>>> {
        self.with(|view, tree, node| {
            let own = tree.parts_of(node).filter(|node| wanted(&node.part));
            let own: Vec<Retained<Self>> = own.map(|node| view.element(node.id)).collect();
            NSArray::from_retained_slice(&own)
        })
    }

    /// What stands in `range` of the text of the part.
    fn string(&self, range: NSRange) -> Option<Retained<NSString>> {
        self.text(|_, text| {
            let own = units(range).span(text);
            NSString::from_str(&text.read(own, Some(LONGEST_VALUE)))
        })
    }

    /// What `look` finds in the text of the part.
    fn text<T>(&self, look: impl FnOnce(&EditorView, &Text) -> T) -> Option<T> {
        self.with(|view, _, node| Some(look(view, node.part.text.as_deref()?)))?
    }

    fn range(&self, look: impl FnOnce(&Text) -> Units) -> NSRange {
        let own = self.text(|_, text| range(look(text)));
        own.unwrap_or_default()
    }

    fn count(&self, look: impl FnOnce(&Text) -> usize) -> NSInteger {
        let own = self.text(|_, text| look(text));
        own.and_then(|own| NSInteger::try_from(own).ok())
            .unwrap_or(0)
    }
}

impl EditorView {
    /// The element of the part `id` of its window.
    fn element(&self, id: u64) -> Retained<Element> {
        self.access().element(self.mtm(), self.number(), id)
    }

    /// The parts right in the window, in the order in which they are read.
    pub(crate) fn top_elements(&self) -> Option<Retained<NSArray<Element>>> {
        let tree = self.described()?;
        let window = tree.nodes().first()?;
        let parts = tree.parts_of(window).map(|node| self.element(node.id));
        Some(NSArray::from_retained_slice(&parts.collect::<Vec<_>>()))
    }

    /// What has the keys in the window, for `accessibilityFocusedUIElement`.
    pub(crate) fn focused_element(&self) -> Option<Retained<Element>> {
        let id = self.described()?.focus().id;
        (id != 0).then(|| self.element(id))
    }

    /// The part at `point` of the screen, for `accessibilityHitTest:`.
    pub(crate) fn element_at(&self, point: NSPoint) -> Option<Retained<Element>> {
        let (x, y) = self.point_in_view(point);
        let id = self.described()?.at(x, y).id;
        (id != 0).then(|| self.element(id))
    }
}
