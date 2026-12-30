//! What UI Automation learns of a window, and through it screen readers such as Narrator
//! and NVDA.
//!
//! The core describes a window in the same go as it draws it ([`bracefly_core::access`]).
//! Programs ask for that through UI Automation, on threads of its own and at any moment. So
//! the last description lies in a [`Shared`] that every thread can read, and only what
//! changes something goes to the thread of the window, as a message. As long as nobody asks,
//! nothing is described, and the library of UI Automation is not even loaded.

mod arrays;
mod element;
mod text;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bracefly_core::access::{Act, News, Window};
use bracefly_core::frame::{Frame, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, NotificationKind_Other, NotificationProcessing_MostRecent,
    StructureChangeType_ChildrenInvalidated, UIA_AutomationFocusChangedEventId, UIA_EVENT_ID,
    UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_NamePropertyId, UIA_PROPERTY_ID,
    UIA_SelectionItem_ElementSelectedEventId, UIA_Text_TextChangedEventId,
    UIA_Text_TextSelectionChangedEventId, UIA_ToggleToggleStatePropertyId,
    UIA_ValueValuePropertyId, UiaClientsAreListening, UiaDisconnectProvider,
    UiaRaiseAutomationEvent, UiaRaiseAutomationPropertyChangedEvent, UiaRaiseNotificationEvent,
    UiaRaiseStructureChangedEvent, UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW};
use windows::core::BSTR;

use crate::window::{ACCESS_ACT, ACCESS_REFRESH, post_box};
use element::{Element, Root, property};

/// How long another program waits for a window that is busy, in milliseconds. After that it
/// gets the last description.
const PATIENCE: u32 = 300;

/// What all threads know of a window.
#[derive(Debug)]
pub(super) struct Shared {
    /// The number of the window, which is no address and good for every thread.
    window: isize,
    tree: Mutex<Arc<Window>>,
    /// Whether the window showed something else since it was described.
    is_old: AtomicBool,
    is_closed: AtomicBool,
}

impl Shared {
    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// The description as it lies there.
    fn last(&self) -> Arc<Window> {
        let tree = self.tree.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&tree)
    }

    /// The description of what the window shows now; `None` once it is closed.
    fn tree(&self) -> Option<Arc<Window>> {
        if self.is_closed.load(Ordering::Acquire) {
            return None;
        }
        if self.is_old.load(Ordering::Acquire) {
            // SAFETY: a message without an address; a window that is gone or busy does not
            // answer.
            unsafe {
                let _ = SendMessageTimeoutW(
                    self.window(),
                    ACCESS_REFRESH,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    PATIENCE,
                    None,
                );
            }
        }
        Some(self.last())
    }

    /// Asks the window for `act`, which it does when it gets to it.
    fn ask(&self, act: Act) {
        post_box(self.window(), ACCESS_ACT, act);
    }

    /// The upper left corner of what the window shows, on the screen.
    fn corner(&self) -> (f64, f64) {
        let mut corner = POINT::default();
        // SAFETY: a place for the answer; the window can be gone.
        unsafe {
            let _ = ClientToScreen(self.window(), &raw mut corner);
        }
        (f64::from(corner.x), f64::from(corner.y))
    }
}

/// What a window has for the programs that read it.
#[derive(Debug, Default)]
pub(crate) struct Access {
    shared: Option<Arc<Shared>>,
}

impl Access {
    /// Whether the next frame is to be described: somebody asked for the window before and
    /// waits for what happens in it.
    pub(crate) fn listens(&self) -> bool {
        // SAFETY: a plain query.
        self.shared.is_some() && unsafe { UiaClientsAreListening() }.as_bool()
    }

    /// Answers a `WM_GETOBJECT` for `window`; `None` when it asks for something else. The
    /// first one gets what `describe` finds.
    pub(crate) fn answer(
        &mut self,
        window: HWND,
        (wparam, lparam): (WPARAM, LPARAM),
        describe: impl FnOnce() -> Option<Window>,
    ) -> Option<LRESULT> {
        // The number of the object comes as one of 32 bits.
        #[expect(clippy::cast_possible_truncation, reason = "a number of 32 bits")]
        let wanted = lparam.0 as i32;
        if wanted != UiaRootObjectId {
            return None;
        }
        let shared = self.shared.get_or_insert_with(|| {
            Arc::new(Shared {
                window: window.0 as isize,
                tree: Mutex::new(Arc::new(describe().unwrap_or_default())),
                is_old: AtomicBool::new(false),
                is_closed: AtomicBool::new(false),
            })
        });
        let root: IRawElementProviderSimple = Root(Arc::clone(shared)).into();
        // SAFETY: the message that is handled now, with a provider that counts who holds it.
        Some(unsafe { UiaReturnRawElementProvider(window, wparam, lparam, &root) })
    }

    /// What the window was when it was described last.
    pub(crate) fn last(&self) -> Option<Arc<Window>> {
        self.shared.as_ref().map(|shared| shared.last())
    }

    /// The window shows something else, and nobody was told what.
    pub(crate) fn grow_old(&self) {
        if let Some(shared) = &self.shared {
            shared.is_old.store(true, Ordering::Release);
        }
    }

    /// The parts of `frame`, which shows in `area`, are what the window shows now;
    /// returns what is new, for whoever listens.
    pub(crate) fn renew(&self, frame: &mut Frame, area: Rect) -> Option<Renewed> {
        let shared = Arc::clone(self.shared.as_ref()?);
        let before = shared.last();
        let tree = Arc::new(Window::of(frame, area, Some(&before)));
        *shared.tree.lock().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&tree);
        shared.is_old.store(false, Ordering::Release);
        let news = tree.since(&before);
        Some(Renewed { shared, tree, news })
    }

    /// The window got the keys: whoever listens is told what has them in it.
    pub(crate) fn got_keys(&self) {
        if let Some(shared) = self.shared.as_ref().filter(|_| self.listens()) {
            raise(
                shared,
                shared.last().focus().id,
                UIA_AutomationFocusChangedEventId,
            );
        }
    }

    /// The window is gone.
    pub(crate) fn close(&mut self, window: HWND) {
        let Some(shared) = self.shared.take() else {
            return;
        };
        shared.is_closed.store(true, Ordering::Release);
        let root: IRawElementProviderSimple = Root(Arc::clone(&shared)).into();
        // SAFETY: the window of this thread that ends; both calls let go of what others
        // still hold of it.
        unsafe {
            let _ = UiaReturnRawElementProvider(window, WPARAM(0), LPARAM(0), None);
            let _ = UiaDisconnectProvider(&root);
        }
    }
}

/// What is new in a window, for whoever listens. It holds nothing of the window, because
/// telling it can bring messages.
#[derive(Debug)]
pub(crate) struct Renewed {
    shared: Arc<Shared>,
    tree: Arc<Window>,
    news: Vec<News>,
}

impl Renewed {
    /// Tells it; `has_keys` says whether the window has the keys.
    pub(crate) fn tell(self, has_keys: bool) {
        for news in self.news {
            tell(&self.shared, &self.tree, news, has_keys);
        }
    }
}

/// The part `id` of the window as UI Automation knows it.
fn provider_of(shared: &Arc<Shared>, id: u64) -> IRawElementProviderSimple {
    if id == 0 {
        Root(Arc::clone(shared)).into()
    } else {
        Element::new(shared, id).into()
    }
}

/// Tells whoever listens that `event` happened to the part `id`.
fn raise(shared: &Arc<Shared>, id: u64, event: UIA_EVENT_ID) {
    let provider = provider_of(shared, id);
    // SAFETY: a provider that counts who holds it.
    let _ = unsafe { UiaRaiseAutomationEvent(&provider, event) };
}

/// Tells whoever listens of `news` in `tree`.
fn tell(shared: &Arc<Shared>, tree: &Window, news: News, has_keys: bool) {
    let changed = |id: u64, what: UIA_PROPERTY_ID| {
        let Some(node) = tree.node(id) else {
            return;
        };
        let provider = provider_of(shared, id);
        let (old, new) = (VARIANT::default(), property(tree, node, what));
        // SAFETY: a provider that counts who holds it, and two values that outlive the call.
        let _ = unsafe { UiaRaiseAutomationPropertyChangedEvent(&provider, what, &old, &new) };
    };
    match news {
        // What happens in a window without the keys does not interrupt the user.
        News::Focus(_) | News::Said(_) if !has_keys => {}
        News::Focus(id) => raise(shared, id, UIA_AutomationFocusChangedEventId),
        News::Text(id) => raise(shared, id, UIA_Text_TextChangedEventId),
        News::Cursor(id) => raise(shared, id, UIA_Text_TextSelectionChangedEventId),
        News::Chosen(id) => raise(shared, id, UIA_SelectionItem_ElementSelectedEventId),
        News::Name(id) => changed(id, UIA_NamePropertyId),
        News::Value(id) => changed(id, UIA_ValueValuePropertyId),
        News::On(id) => changed(id, UIA_ToggleToggleStatePropertyId),
        News::Open(id) => changed(id, UIA_ExpandCollapseExpandCollapseStatePropertyId),
        News::Parts(id) => {
            let provider = provider_of(shared, id);
            let mut own = element::number_of(id);
            let change = StructureChangeType_ChildrenInvalidated;
            // SAFETY: a provider that counts who holds it, and a number of three words that
            // outlives the call.
            let _ =
                unsafe { UiaRaiseStructureChangedEvent(&provider, change, own.as_mut_ptr(), 3) };
        }
        News::Said(text) => {
            let provider = provider_of(shared, tree.focus().id);
            let (kind, order) = (NotificationKind_Other, NotificationProcessing_MostRecent);
            let (text, topic) = (BSTR::from(text), BSTR::from("Bracefly"));
            // SAFETY: a provider that counts who holds it, and two texts that outlive the
            // call.
            let _ = unsafe { UiaRaiseNotificationEvent(&provider, kind, order, &text, &topic) };
        }
    }
}

#[cfg(test)]
mod tests;
