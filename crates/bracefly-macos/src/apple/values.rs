//! How a value goes to macOS and comes from there, and what the runtime is told of its type.

use std::ffi::c_void;
use std::ptr::NonNull;

use super::*;

/// What a method or a function answers.
pub(crate) trait Answer: Sized {
    /// What macOS has for it.
    type Raw;
    /// A zero, a no, or no object.
    const NOTHING: Self::Raw;

    /// What comes from macOS, for the editor.
    ///
    /// # Safety
    ///
    /// The method `name` answered this.
    unsafe fn take(raw: Self::Raw, name: &Name) -> Self;

    /// What the editor answers, for macOS. An object is only shown.
    fn hand(self) -> Self::Raw;
}

plain! { () bool f64 i32 isize u16 u64 usize }

impl Answer for NonNull<c_void> {
    type Raw = Self;
    const NOTHING: Self = Self::dangling();

    unsafe fn take(raw: Self, _: &Name) -> Self {
        raw
    }

    fn hand(self) -> Self {
        self
    }
}

impl<T: Object> Answer for Option<Retained<T>> {
    type Raw = *mut T;
    const NOTHING: *mut T = std::ptr::null_mut();

    unsafe fn take(raw: *mut T, name: &Name) -> Self {
        // SAFETY: the address of an object or none, which the caller holds already when the
        // name of the method says so.
        unsafe {
            if name.gives() {
                Retained::given(raw)
            } else {
                Retained::shown(raw)
            }
        }
    }

    fn hand(self) -> *mut T {
        self.map_or(std::ptr::null_mut(), Retained::autorelease)
    }
}

impl<T: Object> Answer for Retained<T> {
    type Raw = *mut T;
    const NOTHING: *mut T = std::ptr::null_mut();

    unsafe fn take(raw: *mut T, name: &Name) -> Self {
        // SAFETY: the same.
        let own = unsafe { <Option<Self> as Answer>::take(raw, name) };
        own.unwrap_or_else(|| panic!("macOS gave nothing for {:?}", name.text()))
    }

    fn hand(self) -> *mut T {
        self.autorelease()
    }
}

/// What a method answers that can fail.
pub(crate) trait Given: Sized {
    type Raw;

    /// What came, or `None` when the method failed.
    ///
    /// # Safety
    ///
    /// The method `name` answered this.
    unsafe fn given(raw: Self::Raw, name: &Name) -> Option<Self>;
}

impl Given for () {
    type Raw = bool;

    unsafe fn given(raw: bool, _: &Name) -> Option<Self> {
        raw.then_some(())
    }
}

impl<T: Object> Given for Retained<T> {
    type Raw = *mut T;

    unsafe fn given(raw: *mut T, name: &Name) -> Option<Self> {
        // SAFETY: as the caller guarantees.
        unsafe { Answer::take(raw, name) }
    }
}

/// A type that the runtime can be told of: it writes down what a method takes and answers
/// with a letter or two for each.
pub(crate) trait Encoded {
    fn encode(types: &mut String);
}

/// What can stand at an address.
pub(crate) trait Address {
    /// How the address is written down.
    fn encode_address(types: &mut String);
}

macro_rules! encoded {
    ($($kind:ty = $letter:literal)*) => {$(
        impl Encoded for $kind {
            fn encode(types: &mut String) {
                types.push($letter);
            }
        }
    )*};
}

encoded! {
    () = 'v' bool = 'B' f64 = 'd' i16 = 's' i32 = 'i' isize = 'q' Sel = ':' u8 = 'C' u16 = 'S'
    u32 = 'I' u64 = 'Q' usize = 'Q'
}

impl Encoded for Option<Sel> {
    fn encode(types: &mut String) {
        Sel::encode(types);
    }
}

impl<T: Encoded> Address for T {
    fn encode_address(types: &mut String) {
        types.push('^');
        T::encode(types);
    }
}

impl Address for c_void {
    fn encode_address(types: &mut String) {
        types.push_str("^v");
    }
}

impl Address for AnyObject {
    fn encode_address(types: &mut String) {
        types.push('@');
    }
}

impl Address for AnyClass {
    fn encode_address(types: &mut String) {
        types.push('#');
    }
}

macro_rules! addresses {
    ($($kind:ty)*) => {$(
        impl<T: Address> Encoded for $kind {
            fn encode(types: &mut String) {
                T::encode_address(types);
            }
        }
    )*};
}

addresses! { &T Option<&T> *const T *mut T NonNull<T> Option<&mut T> }

/// A row of one of the lists, for the tests.
#[cfg(test)]
pub(crate) struct Described {
    /// The class or the protocol.
    pub(crate) of: &'static str,
    pub(crate) is_protocol: bool,
    /// Whether the method is one of the class itself and not of its objects.
    pub(crate) is_of_class: bool,
    pub(crate) name: &'static Name,
    pub(crate) types: String,
}
