//! Core Foundation: texts, lists and numbers for the libraries that are written in C. Most of
//! its things are at the same time the objects of Foundation with the same name.

use std::ffi::{c_int, c_void};
use std::fmt;
use std::marker::PhantomData;

use super::*;

/// The kinds of things of the libraries in C, whose holders Core Foundation counts.
macro_rules! things {
    ($($(#[$about:meta])* $name:ident $(<$($item:ident),+>)?;)*) => {$(
        $(#[$about])*
        #[repr(C)]
        pub(crate) struct $name $(<$($item),+>)? {
            above: CFType,
            $(_items: PhantomData<($($item,)+)>,)?
        }

        impl $(<$($item),+>)? std::ops::Deref for $name $(<$($item),+>)? {
            type Target = CFType;

            fn deref(&self) -> &CFType {
                &self.above
            }
        }

        // SAFETY: Core Foundation counts who holds them.
        unsafe impl $(<$($item),+>)? Counted for $name $(<$($item),+>)? {
            unsafe fn hold(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { CFRetain(this.cast()) };
            }

            unsafe fn let_go(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { CFRelease(this.cast()) }
            }
        }

        impl $(<$($item),+>)? PartialEq for $name $(<$($item),+>)? {
            fn eq(&self, other: &Self) -> bool {
                self.above == other.above
            }
        }

        impl $(<$($item),+>)? Address for $name $(<$($item),+>)? {
            fn encode_address(types: &mut String) {
                types.push_str("^{}");
            }
        }
    )*};
}

pub(super) use things;

things! {
    /// A list whose entries are all of the kind `T`.
    CFArray<T>;
    CFAttributedString;
    CFData;
    CFDictionary<K, V>;
    CFError;
    CFNumber;
    CFSet;
    CFString;
    CFURL;
    /// What gives memory. Without one it is the usual one.
    CFAllocator;
}

/// Any of these things.
#[repr(C)]
pub(crate) struct CFType {
    above: AnyObject,
}

// SAFETY: the same as for each of them.
unsafe impl Counted for CFType {
    unsafe fn hold(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { CFRetain(this.cast()) };
    }

    unsafe fn let_go(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { CFRelease(this.cast()) }
    }
}

impl PartialEq for CFType {
    fn eq(&self, other: &Self) -> bool {
        CFEqual(self, other) != 0
    }
}

/// How many or where in a list.
pub(crate) type CFIndex = isize;
/// Yes or no, where everything but a zero is a yes.
pub(crate) type Boolean = u8;

structures! {
    CFRange {
        location: CFIndex,
        length: CFIndex,
    }
    CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }
    CGPoint {
        x: f64,
        y: f64,
    }
    CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    CGSize {
        width: f64,
        height: f64,
    }
}

impl CGPoint {
    pub(crate) const ZERO: Self = Self::new(0.0, 0.0);

    pub(crate) const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl CGSize {
    pub(crate) const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

impl CGRect {
    pub(crate) const ZERO: Self = Self::new(CGPoint::ZERO, CGSize::new(0.0, 0.0));

    pub(crate) const fn new(origin: CGPoint, size: CGSize) -> Self {
        Self { origin, size }
    }
}

numbers! {
    CFNumberType(CFIndex) {
        SInt32Type = 3,
        Float64Type = 6,
    }
}

/// `kCFStringEncodingUTF8`.
const UTF_8: u32 = 0x0800_0100;
/// The box of [`CFUserNotificationDisplayAlert`] is one for an error.
pub(crate) const kCFUserNotificationStopAlertLevel: usize = 0;

/// The functions by which a list holds its entries. Only their addresses count here.
#[repr(C)]
pub(crate) struct CallBacks {
    _inside: [u8; 0],
}

#[cfg_attr(target_os = "macos", link(name = "CoreFoundation", kind = "framework"))]
unsafe extern "C-unwind" {
    /// The memory of others, which nobody frees.
    safe static kCFAllocatorNull: Option<&'static CFAllocator>;
    static kCFTypeArrayCallBacks: CallBacks;
    static kCFTypeDictionaryKeyCallBacks: CallBacks;
    static kCFTypeDictionaryValueCallBacks: CallBacks;
    static kCFTypeSetCallBacks: CallBacks;

    pub(super) fn CFRetain(thing: *const c_void) -> *const c_void;
    pub(super) fn CFRelease(thing: *const c_void);
    safe fn CFEqual(one: &CFType, other: &CFType) -> Boolean;

    fn CFArrayCreate(
        memory: Option<&CFAllocator>,
        values: *const *const c_void,
        count: CFIndex,
        by: *const CallBacks,
    ) -> Option<Retained<CFArray<CFType>>>;
    fn CFArrayGetCount(array: *const c_void) -> CFIndex;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: CFIndex) -> *const c_void;

    /// The values are of the kinds that belong to their names.
    pub(crate) fn CFAttributedStringCreate(
        memory: Option<&CFAllocator>,
        text: &CFString,
        attributes: Option<&CFDictionary<CFString, CFType>>,
    ) -> Option<Retained<CFAttributedString>>;

    fn CFDataCreate(
        memory: Option<&CFAllocator>,
        bytes: *const u8,
        length: CFIndex,
    ) -> Option<Retained<CFData>>;
    fn CFDataCreateWithBytesNoCopy(
        memory: Option<&CFAllocator>,
        bytes: *const u8,
        length: CFIndex,
        memory_of_bytes: Option<&CFAllocator>,
    ) -> Option<Retained<CFData>>;

    fn CFDictionaryCreate(
        memory: Option<&CFAllocator>,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: CFIndex,
        by_keys: *const CallBacks,
        by_values: *const CallBacks,
    ) -> Option<Retained<CFDictionary<CFType, CFType>>>;
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;

    fn CFNumberCreate(
        memory: Option<&CFAllocator>,
        kind: CFNumberType,
        value: *const c_void,
    ) -> Option<Retained<CFNumber>>;

    fn CFSetCreate(
        memory: Option<&CFAllocator>,
        values: *const *const c_void,
        count: CFIndex,
        by: *const CallBacks,
    ) -> Option<Retained<CFSet>>;

    fn CFStringCreateWithBytes(
        memory: Option<&CFAllocator>,
        bytes: *const u8,
        length: CFIndex,
        encoding: u32,
        has_mark: Boolean,
    ) -> Option<Retained<CFString>>;
    safe fn CFStringGetLength(text: &CFString) -> CFIndex;
    fn CFStringGetCharacters(text: &CFString, range: CFRange, units: *mut u16);

    pub(crate) fn CFUserNotificationDisplayAlert(
        timeout: f64,
        flags: usize,
        icon: Option<&CFURL>,
        sound: Option<&CFURL>,
        translation: Option<&CFURL>,
        header: Option<&CFString>,
        message: Option<&CFString>,
        button: Option<&CFString>,
        second_button: Option<&CFString>,
        third_button: Option<&CFString>,
        pressed: *mut usize,
    ) -> c_int;
}

/// How many `items` there are, as Core Foundation counts them.
const fn count<T>(items: &[T]) -> CFIndex {
    items.len().cast_signed()
}

/// What a function that makes something of memory alone answers.
const MEMORY: &str = "macOS has memory for this";

impl<T: Counted> CFArray<T> {
    pub(crate) fn from_slice(items: &[&T]) -> Retained<Self> {
        // SAFETY: as many things as the call is told, each of which the array holds.
        unsafe {
            let own = CFArrayCreate(
                None,
                items.as_ptr().cast(),
                count(items),
                &raw const kCFTypeArrayCallBacks,
            );
            own.expect(MEMORY).cast()
        }
    }

    /// The entries, which are there as long as the array is.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        let own = std::ptr::from_ref(self).cast();
        // SAFETY: the array is there.
        let count = unsafe { CFArrayGetCount(own) };
        // SAFETY: the place is one of the array, which holds things of this kind.
        (0..count)
            .filter_map(move |at| unsafe { CFArrayGetValueAtIndex(own, at).cast::<T>().as_ref() })
    }
}

impl CFData {
    pub(crate) fn from_slice(bytes: &[u8]) -> Retained<Self> {
        // SAFETY: as many bytes as the call is told, which it copies.
        unsafe { CFDataCreate(None, bytes.as_ptr(), count(bytes)) }.expect(MEMORY)
    }

    /// The same without a copy, for what is a part of the program.
    pub(crate) fn from_static(bytes: &'static [u8]) -> Retained<Self> {
        // SAFETY: as many bytes as the call is told, which never go away and which nobody
        // frees.
        let own = unsafe {
            CFDataCreateWithBytesNoCopy(None, bytes.as_ptr(), count(bytes), kCFAllocatorNull)
        };
        own.expect(MEMORY)
    }
}

impl<K: Counted, V: Counted> CFDictionary<K, V> {
    pub(crate) fn from_slices<const COUNT: usize>(
        keys: [&K; COUNT],
        values: [&V; COUNT],
    ) -> Retained<Self> {
        // SAFETY: as many keys and values as the call is told, each of which the dictionary
        // holds.
        unsafe {
            let own = CFDictionaryCreate(
                None,
                keys.as_ptr().cast(),
                values.as_ptr().cast(),
                count(&keys),
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            );
            own.expect(MEMORY).cast()
        }
    }

    /// The value of `key`, which is there as long as the dictionary is.
    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        let (own, key) = (std::ptr::from_ref(self), std::ptr::from_ref(key));
        // SAFETY: the dictionary holds values of this kind.
        unsafe {
            CFDictionaryGetValue(own.cast(), key.cast())
                .cast::<V>()
                .as_ref()
        }
    }

    /// The same as one of any values, for a function that takes different ones.
    pub(crate) const fn of_any_values(&self) -> &CFDictionary<K, CFType> {
        // SAFETY: each value is such a thing.
        unsafe { &*std::ptr::from_ref(self).cast() }
    }
}

impl CFNumber {
    pub(crate) fn from_i32(number: i32) -> Retained<Self> {
        let number = (&raw const number).cast();
        // SAFETY: a number of the kind that the call is told.
        unsafe { CFNumberCreate(None, CFNumberType::SInt32Type, number) }.expect(MEMORY)
    }

    pub(crate) fn from_f64(number: f64) -> Retained<Self> {
        let number = (&raw const number).cast();
        // SAFETY: a number of the kind that the call is told.
        unsafe { CFNumberCreate(None, CFNumberType::Float64Type, number) }.expect(MEMORY)
    }
}

impl CFSet {
    /// A set of `item` alone.
    pub(crate) fn of(item: &CFType) -> Retained<Self> {
        let items = [std::ptr::from_ref(item).cast()];
        // SAFETY: one thing, as the call is told, which the set holds.
        unsafe { CFSetCreate(None, items.as_ptr(), 1, &raw const kCFTypeSetCallBacks) }
            .expect(MEMORY)
    }
}

impl CFString {
    pub(crate) fn from_str(text: &str) -> Retained<Self> {
        // SAFETY: as many bytes as the call is told, which it copies.
        let own = unsafe {
            CFStringCreateWithBytes(None, text.as_ptr(), count(text.as_bytes()), UTF_8, 0)
        };
        own.expect(MEMORY)
    }

    /// How many units of UTF-16 it has.
    pub(crate) fn len(&self) -> CFIndex {
        CFStringGetLength(self)
    }
}

/// The text. One from another program can hold half of a sign that takes two units, for which
/// there is no UTF-8: it becomes the sign for what is unknown.
impl fmt::Display for CFString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let length = self.len();
        let mut units = vec![0; usize::try_from(length).unwrap_or(0)];
        let whole = CFRange {
            location: 0,
            length,
        };
        // SAFETY: there is room for all of the text.
        unsafe { CFStringGetCharacters(self, whole, units.as_mut_ptr()) };
        formatter.write_str(&String::from_utf16_lossy(&units))
    }
}
