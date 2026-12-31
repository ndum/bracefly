//! The objects of Objective-C: who holds them, their classes, and the messages to them.
//!
//! macOS counts who holds an object, and one that nobody holds any more is gone. A method
//! gives its object to the caller, who holds it then, when its name begins with `new`,
//! `alloc`, `init` or `copy`; any other method only shows it, and the caller has to hold it
//! for itself. [`Retained`] keeps to that, so nobody else has to think of it.

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_void};
use std::fmt;
use std::marker::{PhantomData, PhantomPinned};
use std::ops::Deref;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use super::system::*;
use super::*;

// Another processor takes some answers of methods through functions of their own.
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
compile_error!("messages are sent here as Apple silicon has it");

/// What is called for a message. The method says of what kind it is in truth.
pub(crate) type Entry = unsafe extern "C-unwind" fn();

/// Any object of Objective-C.
#[repr(C)]
pub(crate) struct AnyObject {
    /// Its contents belong to others, who change them at any time and in any thread.
    _inside: UnsafeCell<[u8; 0]>,
    /// It stays where it is, and in the thread that has it, unless its kind says otherwise.
    _here: PhantomData<(*mut c_void, PhantomPinned)>,
}

/// A class, which is an object as well.
#[repr(C)]
pub(crate) struct AnyClass {
    above: AnyObject,
}

/// A protocol, which is a list of methods.
#[repr(C)]
pub(crate) struct AnyProtocol {
    above: AnyObject,
}

// SAFETY: a class never goes away, and the runtime guards what changes in it.
unsafe impl Send for AnyClass {}
// SAFETY: the same.
unsafe impl Sync for AnyClass {}

/// What lives as long as somebody holds it, and macOS counts who does.
///
/// # Safety
///
/// The type stands for nothing but the address of such a thing, for which these are the right
/// functions.
pub(crate) unsafe trait Counted: Sized {
    /// Somebody holds it more than before.
    ///
    /// # Safety
    ///
    /// It is there.
    unsafe fn hold(this: *const Self);

    /// Somebody lets go of it.
    ///
    /// # Safety
    ///
    /// It is there, and whoever calls held it and does not touch it any more.
    unsafe fn let_go(this: *const Self);

    /// Holds it from now on.
    fn retain(&self) -> Retained<Self> {
        // SAFETY: what a reference names is there.
        unsafe { Self::hold(self) };
        Retained {
            address: NonNull::from(self),
            _own: PhantomData,
        }
    }
}

/// What a message can be sent to.
///
/// # Safety
///
/// The type stands for nothing but the address of an object of Objective-C.
pub(crate) unsafe trait Object: Counted {}

/// A kind of object that is a class.
pub(crate) trait Class: Object {
    fn class() -> &'static AnyClass;
}

// SAFETY: it stands for any object.
unsafe impl Object for AnyObject {}

// SAFETY: the runtime counts who holds an object.
unsafe impl Counted for AnyObject {
    unsafe fn hold(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { hold_object(this) }
    }

    unsafe fn let_go(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { let_go_of_object(this) }
    }
}

impl AnyObject {
    methods! {
        - isKindOfClass(class: &AnyClass) -> bool;
    }

    /// The object as one of the class `T`, if it is one.
    pub(crate) fn downcast_ref<T: Class>(&self) -> Option<&T> {
        let is_one = self.isKindOfClass(T::class());
        // SAFETY: it is an object of this class, for which the type stands.
        is_one.then(|| unsafe { &*std::ptr::from_ref(self).cast() })
    }
}

/// # Safety
///
/// The object is there.
pub(crate) unsafe fn hold_object(object: *const AnyObject) {
    // SAFETY: as the caller guarantees. The answer is the same object.
    unsafe { objc_retain(object.cast_mut()) };
}

/// # Safety
///
/// The object is there, and whoever calls held it and does not touch it any more.
pub(crate) unsafe fn let_go_of_object(object: *const AnyObject) {
    // SAFETY: as the caller guarantees.
    unsafe { objc_release(object.cast_mut()) }
}

/// The address of `object`, for a message.
pub(crate) const fn address_of<T: Object>(object: &T) -> *mut AnyObject {
    std::ptr::from_ref(object).cast_mut().cast()
}

/// The address of the class `class`, for a message to it.
pub(crate) const fn address_of_class(class: &AnyClass) -> *mut AnyObject {
    std::ptr::from_ref(class).cast_mut().cast()
}

/// A new object of `class` that has not begun yet. Whoever calls holds it.
pub(crate) fn new_object(class: &AnyClass) -> *mut AnyObject {
    // SAFETY: the class is there.
    unsafe { objc_alloc(class) }
}

/// What to call for a message to the object at `receiver`: the runtime finds the method.
#[cfg(target_os = "macos")]
pub(crate) const fn entry(_receiver: *mut AnyObject, _selector: Sel) -> Entry {
    objc_msgSend
}

/// The same on other systems, where the tests call the method itself. A function that takes
/// and answers whatever a method does can only be written for one kind of processor.
#[cfg(not(target_os = "macos"))]
pub(crate) fn entry(receiver: *mut AnyObject, selector: Sel) -> Entry {
    method_of(receiver, selector)
}

/// The method that the objects of the class `T` have for `selector`, for one of a class below
/// it that does it in another way.
pub(crate) fn entry_of_class<T: Class>(_receiver: *mut AnyObject, selector: Sel) -> Entry {
    let entry = class_getMethodImplementation(T::class(), selector);
    entry.expect("a class has what stands in the list")
}

/// Something that the editor holds, such as an object, a font or a block. It lets go of it at
/// its own end.
#[repr(transparent)]
pub(crate) struct Retained<T: Counted> {
    address: NonNull<T>,
    _own: PhantomData<T>,
}

// SAFETY: what may be used and let go of in any thread may go there.
unsafe impl<T: Counted + Send + Sync> Send for Retained<T> {}
// SAFETY: the same.
unsafe impl<T: Counted + Send + Sync> Sync for Retained<T> {}

impl<T: Counted> Retained<T> {
    /// What was given: the caller holds it already. Null is nothing.
    ///
    /// # Safety
    ///
    /// Such a thing is at the address, and nobody else lets go of it for the caller.
    pub(crate) unsafe fn given(address: *mut T) -> Option<Self> {
        NonNull::new(address).map(|address| Self {
            address,
            _own: PhantomData,
        })
    }

    /// What was only shown, and is held from now on. Null is nothing.
    ///
    /// # Safety
    ///
    /// Such a thing is at the address.
    pub(crate) unsafe fn shown(address: *mut T) -> Option<Self> {
        // SAFETY: as the caller guarantees.
        unsafe { address.as_ref() }.map(Counted::retain)
    }

    /// The address, which whoever calls has to let go of.
    pub(crate) const fn into_address(self) -> *mut T {
        let address = self.address.as_ptr();
        std::mem::forget(self);
        address
    }

    /// The same as something else that it is as well.
    ///
    /// # Safety
    ///
    /// It is an `U`, and both are counted in the same way.
    pub(crate) const unsafe fn cast<U: Counted>(self) -> Retained<U> {
        Retained {
            address: NonNull::new(self.into_address())
                .expect("it had an address")
                .cast(),
            _own: PhantomData,
        }
    }
}

impl<T: Object> Retained<T> {
    /// Holds it no longer than the pool around the caller, for one who still works with it.
    pub(crate) fn autorelease(self) -> *mut T {
        // SAFETY: the object is there, and the pool lets go of it for this one.
        unsafe { objc_autorelease(self.into_address().cast()).cast() }
    }
}

impl<T: Counted> Drop for Retained<T> {
    fn drop(&mut self) {
        // SAFETY: it was held for this one, and nobody touches it through this any more.
        unsafe { T::let_go(self.address.as_ptr()) }
    }
}

impl<T: Counted> Clone for Retained<T> {
    fn clone(&self) -> Self {
        (**self).retain()
    }
}

impl<T: Counted> Deref for Retained<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: it is there as long as it is held.
        unsafe { self.address.as_ref() }
    }
}

impl<T: Counted + PartialEq> PartialEq for Retained<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Counted + fmt::Display> fmt::Display for Retained<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(formatter)
    }
}

impl<T: Counted> fmt::Debug for Retained<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = std::any::type_name::<T>();
        write!(formatter, "{kind} at {:p}", self.address)
    }
}

/// The name of a method as the runtime knows it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(transparent)]
pub(crate) struct Sel(NonNull<c_void>);

/// For what stands for the runtime.
#[cfg(not(target_os = "macos"))]
impl Sel {
    pub(super) const fn from_address(address: NonNull<c_void>) -> Self {
        Self(address)
    }

    pub(super) const fn address(self) -> NonNull<c_void> {
        self.0
    }
}

impl Sel {
    pub(crate) fn register(name: &CStr) -> Self {
        // SAFETY: the name ends in a zero, and the runtime copies it.
        let own = unsafe { sel_registerName(name.as_ptr()) };
        own.expect("the runtime takes any name")
    }

    pub(crate) fn name(self) -> &'static CStr {
        // SAFETY: the runtime keeps the names as long as the program runs.
        unsafe { CStr::from_ptr(sel_getName(self)) }
    }
}

/// The name of a method in one of the lists. The runtime is asked for it once.
pub(crate) struct Name {
    text: &'static CStr,
    /// Whether the method gives its object to the caller.
    gives: bool,
    known: AtomicPtr<c_void>,
}

impl Name {
    pub(crate) const fn new(text: &'static CStr) -> Self {
        Self {
            text,
            gives: gives(text.to_bytes()),
            known: AtomicPtr::new(null_mut()),
        }
    }

    pub(crate) const fn text(&self) -> &'static CStr {
        self.text
    }

    pub(crate) const fn gives(&self) -> bool {
        self.gives
    }

    pub(crate) fn selector(&self) -> Sel {
        // Nothing is read behind the address, so it does not matter in which order others see
        // it.
        let known = NonNull::new(self.known.load(Ordering::Relaxed));
        known.map_or_else(
            || {
                let own = Sel::register(self.text);
                self.known.store(own.0.as_ptr(), Ordering::Relaxed);
                own
            },
            Sel,
        )
    }
}

/// Whether the method `name` gives its object to the caller, by the rule of Objective-C: the
/// name begins with one of these words, and no small letter comes behind it.
const fn gives(name: &[u8]) -> bool {
    const WORDS: [&[u8]; 5] = [b"alloc", b"copy", b"init", b"mutableCopy", b"new"];
    let mut at = 0;
    while at < WORDS.len() {
        let (word, mut same) = (WORDS[at], 0);
        while same < word.len() && same < name.len() && name[same] == word[same] {
            same += 1;
        }
        if same == word.len() && (same == name.len() || !name[same].is_ascii_lowercase()) {
            return true;
        }
        at += 1;
    }
    false
}

/// How many bytes the name `rust` of a method with `count` arguments has for the runtime,
/// with the zero at its end.
pub(crate) const fn length_of_name(rust: &str, count: usize) -> usize {
    rust.len() - start_of_name(rust) + (count > 0) as usize + 1
}

/// Where a name begins that Rust has to be told is none of its words, as `r#type`.
const fn start_of_name(rust: &str) -> usize {
    let bytes = rust.as_bytes();
    if bytes.len() > 2 && bytes[0] == b'r' && bytes[1] == b'#' {
        2
    } else {
        0
    }
}

/// The name of a method for the runtime, closed by a zero: each part of the name `rust` takes
/// one of the `count` arguments, behind a colon.
pub(crate) const fn name_of_method<const LENGTH: usize>(rust: &str, count: usize) -> [u8; LENGTH] {
    let (bytes, start) = (rust.as_bytes(), start_of_name(rust));
    let (mut name, mut at, mut parts) = ([0; LENGTH], 0, 1);
    while start + at < bytes.len() {
        name[at] = bytes[start + at];
        if count > 0 && name[at] == b'_' {
            name[at] = b':';
            parts += 1;
        }
        at += 1;
    }
    if count > 0 {
        name[at] = b':';
        assert!(
            parts == count,
            "each part of the name of a method has one argument"
        );
    }
    name
}

/// `bytes`, which a zero closes, as C has a text.
pub(crate) const fn closed(bytes: &[u8]) -> &CStr {
    match CStr::from_bytes_with_nul(bytes) {
        Ok(text) => text,
        Err(_) => panic!("a text with a zero at its end and nowhere else"),
    }
}

/// A class in one of the lists. The runtime is asked for it once.
pub(crate) struct KnownClass {
    name: &'static CStr,
    known: AtomicPtr<AnyClass>,
}

impl KnownClass {
    pub(crate) const fn new(name: &'static CStr) -> Self {
        Self {
            name,
            known: AtomicPtr::new(null_mut()),
        }
    }

    pub(crate) fn get(&self) -> &'static AnyClass {
        // SAFETY: what is noted here is a class, and those never go away.
        let known = unsafe { self.known.load(Ordering::Acquire).as_ref() };
        known.unwrap_or_else(|| {
            // SAFETY: the name ends in a zero.
            let own = unsafe { objc_getClass(self.name.as_ptr()) };
            let own = own.unwrap_or_else(|| panic!("macOS has no class {:?}", self.name));
            let address = std::ptr::from_ref(own).cast_mut();
            self.known.store(address, Ordering::Release);
            own
        })
    }
}

/// Runs `work` with a pool around it: what methods only show stays there until the end of it.
pub(crate) fn autoreleasepool<T>(work: impl FnOnce() -> T) -> T {
    struct Pool(*mut c_void);

    impl Drop for Pool {
        fn drop(&mut self) {
            // SAFETY: the pool is the last one that this thread opened, because each of them
            // ends with the call that opened it.
            unsafe { objc_autoreleasePoolPop(self.0) }
        }
    }

    let _pool = Pool(objc_autoreleasePoolPush());
    work()
}

/// A sign that this is the main thread, on which alone macOS lets a program use its windows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MainThreadMarker(PhantomData<*mut c_void>);

impl MainThreadMarker {
    /// The sign, if this is that thread.
    pub(crate) fn new() -> Option<Self> {
        (pthread_main_np() == 1).then_some(Self(PhantomData))
    }

    /// # Safety
    ///
    /// This is the main thread.
    pub(crate) const unsafe fn new_unchecked() -> Self {
        Self(PhantomData)
    }
}
