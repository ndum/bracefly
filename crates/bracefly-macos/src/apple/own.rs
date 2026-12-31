//! Classes of the editor, whose objects macOS calls: the window's view, the delegate of the
//! application, the parts that a screen reader asks, and what waits for a server. The macro
//! [`own_class`] says what such a class has, and this makes it known to the runtime when the
//! first object is made.

use std::cell::{Cell, UnsafeCell};
use std::ffi::{CStr, CString};
use std::mem::MaybeUninit;
use std::sync::OnceLock;

use super::system::*;
use super::*;

/// A class of the editor.
pub(crate) trait Own: Class {
    /// What an object holds beside what the class above its own has.
    type State: 'static;
    type Above: Class;

    const NAME: &'static CStr;
    const PROTOCOLS: &'static [&'static CStr];

    fn place_of_known() -> &'static OnceLock<Known>;
    fn methods() -> Vec<Method>;

    /// What the object holds.
    fn ivars(&self) -> &Self::State {
        // SAFETY: the object is there, and so is the place in it.
        let place = unsafe { &*place_in(self) };
        assert!(place.is_filled.get(), "the object is at its end");
        // SAFETY: it is filled as long as this says so.
        unsafe { (*place.state.get()).assume_init_ref() }
    }
}

/// A class that the runtime knows by now.
pub(crate) struct Known {
    class: &'static AnyClass,
    /// Where in an object the state stands.
    offset: isize,
}

impl Known {
    pub(crate) const fn class(&self) -> &'static AnyClass {
        self.class
    }
}

/// A method of the editor that macOS calls.
pub(crate) struct Method {
    pub(crate) name: &'static Name,
    pub(crate) entry: Entry,
    /// What it takes and answers.
    pub(crate) types: String,
}

/// The place for the state in an object. The runtime makes an object of zeros, which is an
/// empty place.
struct Place<T> {
    is_filled: Cell<bool>,
    state: UnsafeCell<MaybeUninit<T>>,
}

/// The name of the variable in which the state stands.
const STATE: &CStr = c"state";

/// Where the state of the object at `object` stands.
fn place_in<T: Own>(object: *const T) -> *const Place<T::State> {
    let offset = known::<T>().offset;
    // The runtime left room for it there.
    object.wrapping_byte_offset(offset).cast()
}

/// Whether `object` is at its end: what it held is gone already, and the classes above its own
/// do the rest. They can still call it, and then it answers nothing.
pub(crate) fn is_at_its_end<T: Own>(object: &T) -> bool {
    // SAFETY: the object is there, and so is the place in it.
    unsafe { !(*place_in(object)).is_filled.get() }
}

/// The class `T`, which the runtime gets to know at the first call.
pub(crate) fn known<T: Own>() -> &'static Known {
    T::place_of_known().get_or_init(make_known::<T>)
}

fn make_known<T: Own>() -> Known {
    let (size, alignment) = (size_of::<Place<T::State>>(), align_of::<Place<T::State>>());
    assert!(
        alignment <= 16,
        "the runtime places an object at such a number"
    );
    let kind = CString::new(format!("[{size}C]")).unwrap_or_default();
    // SAFETY: the names and types end in zeros, and the runtime copies them; each method
    // takes and answers what its types say, because one macro makes both of them; and nobody
    // uses the class before it is registered.
    unsafe {
        let class = objc_allocateClassPair(T::Above::class(), T::NAME.as_ptr(), 0);
        assert!(!class.is_null(), "{:?} is a new class", T::NAME);
        let has_room = class_addIvar(
            class,
            STATE.as_ptr(),
            size,
            u8::try_from(alignment.ilog2()).unwrap_or(0),
            kind.as_ptr(),
        );
        assert!(has_room, "a new class takes a variable");
        for name in T::PROTOCOLS {
            // The runtime knows a protocol only when a class of macOS keeps to it, and who
            // asks for one knows it then.
            if let Some(protocol) = objc_getProtocol(name.as_ptr()) {
                class_addProtocol(class, protocol);
            }
        }
        for Method { name, entry, types } in T::methods() {
            let types = CString::new(types).unwrap_or_default();
            let is_new = class_addMethod(class, name.selector(), entry, types.as_ptr());
            assert!(is_new, "{:?} stands once in the list", name.text());
        }
        let end = std::mem::transmute::<*const (), Entry>(end::<T> as *const ());
        class_addMethod(class, sel!("dealloc"), end, c"v@:".as_ptr());
        objc_registerClassPair(class);
        let variable = class_getInstanceVariable(&*class, STATE.as_ptr());
        Known {
            class: &*class,
            offset: ivar_getOffset(variable),
        }
    }
}

/// A new object that holds `state` and has not begun yet. Whoever calls holds it.
pub(crate) fn new_own<T: Own>(state: T::State) -> *mut AnyObject {
    let object = new_object(T::class());
    // SAFETY: the object is a new one that nobody else knows, with an empty place.
    unsafe { fill::<T>(object.cast(), state) };
    object
}

/// Puts `state` into the object at `object`.
///
/// # Safety
///
/// The object is a new one, whose place for this is empty.
pub(super) unsafe fn fill<T: Own>(object: *mut T, state: T::State) {
    // SAFETY: as the caller guarantees.
    unsafe {
        let place = &*place_in(object);
        (*place.state.get()).write(state);
        place.is_filled.set(true);
    }
}

/// What the runtime calls when nobody holds an object any more.
unsafe extern "C-unwind" fn end<T: Own>(object: *mut T, selector: Sel) {
    // SAFETY: the object is there until the class above ends it, and nobody else uses it.
    unsafe {
        let place = &*place_in(object);
        if place.is_filled.replace(false) {
            (*place.state.get()).assume_init_drop();
        }
        let above: unsafe extern "C-unwind" fn(*mut T, Sel) =
            std::mem::transmute(entry_of_class::<T::Above>(object.cast(), selector));
        above(object, selector);
    }
}
