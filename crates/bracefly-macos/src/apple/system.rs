//! The runtime of Objective-C, of which the rest of this module makes something that is
//! easier to use, and that of the blocks. `stand_in.rs` has the same functions for the tests
//! on other systems.

use std::ffi::{c_char, c_int, c_void};

use super::{AnyClass, AnyObject, AnyProtocol, Entry, Sel};

/// A variable of the objects of a class.
#[repr(C)]
pub(super) struct Ivar {
    _inside: [u8; 0],
}

#[link(name = "objc")]
unsafe extern "C-unwind" {
    /// What every message goes through. It takes and answers what the method does.
    pub(super) fn objc_msgSend();

    pub(super) fn objc_getClass(name: *const c_char) -> Option<&'static AnyClass>;
    pub(super) fn objc_getProtocol(name: *const c_char) -> Option<&'static AnyProtocol>;
    pub(super) fn sel_registerName(name: *const c_char) -> Option<Sel>;
    pub(super) safe fn sel_getName(selector: Sel) -> *const c_char;
    pub(super) safe fn class_getMethodImplementation(
        class: &AnyClass,
        selector: Sel,
    ) -> Option<Entry>;

    pub(super) fn objc_alloc(class: &AnyClass) -> *mut AnyObject;
    pub(super) fn objc_retain(object: *mut AnyObject) -> *mut AnyObject;
    pub(super) fn objc_release(object: *mut AnyObject);
    pub(super) fn objc_autorelease(object: *mut AnyObject) -> *mut AnyObject;
    pub(super) safe fn objc_autoreleasePoolPush() -> *mut c_void;
    pub(super) fn objc_autoreleasePoolPop(pool: *mut c_void);

    pub(super) fn objc_allocateClassPair(
        above: &AnyClass,
        name: *const c_char,
        extra: usize,
    ) -> *mut AnyClass;
    pub(super) fn class_addIvar(
        class: *mut AnyClass,
        name: *const c_char,
        size: usize,
        alignment: u8,
        types: *const c_char,
    ) -> bool;
    pub(super) fn class_addMethod(
        class: *mut AnyClass,
        name: Sel,
        entry: Entry,
        types: *const c_char,
    ) -> bool;
    pub(super) fn class_addProtocol(class: *mut AnyClass, protocol: &AnyProtocol) -> bool;
    pub(super) fn objc_registerClassPair(class: *mut AnyClass);
    pub(super) fn class_getInstanceVariable(class: &AnyClass, name: *const c_char) -> *const Ivar;
    pub(super) fn ivar_getOffset(variable: *const Ivar) -> isize;
}

// The blocks and the main thread are in the library that every program has.
unsafe extern "C-unwind" {
    /// The class of a block that lies on the stack.
    pub(super) static _NSConcreteStackBlock: [*const c_void; 32];

    pub(super) fn _Block_copy(block: *const c_void) -> *mut c_void;
    pub(super) fn _Block_release(block: *const c_void);
    pub(super) safe fn pthread_main_np() -> c_int;
}
