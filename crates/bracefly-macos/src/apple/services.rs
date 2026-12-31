//! The other services of macOS: the queues of work, the changes in folders, and signatures.

use std::ffi::{CStr, c_char, c_void};
use std::ptr::null;
use std::time::Duration;

use super::*;

/// A queue, which runs one piece of work after the other.
#[repr(C)]
pub(crate) struct DispatchQueue {
    above: AnyObject,
}

// SAFETY: any thread may give a queue work.
unsafe impl Send for DispatchQueue {}
// SAFETY: the same.
unsafe impl Sync for DispatchQueue {}

// SAFETY: this is how queues are counted.
unsafe impl Counted for DispatchQueue {
    unsafe fn hold(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { dispatch_retain(this.cast()) }
    }

    unsafe fn let_go(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { dispatch_release(this.cast()) }
    }
}

/// `DISPATCH_TIME_NOW`.
const NOW: u64 = 0;

/// What a queue runs, with what it was told for that.
type Work = unsafe extern "C" fn(context: *mut c_void);

// They are in the library that every program has.
unsafe extern "C" {
    /// The queue of the main thread, which its event loop runs.
    static _dispatch_main_q: DispatchQueue;

    fn dispatch_after_f(when: u64, queue: &DispatchQueue, context: *mut c_void, work: Work);
    fn dispatch_async_f(queue: &DispatchQueue, context: *mut c_void, work: Work);
    fn dispatch_queue_create(
        label: *const c_char,
        attributes: *const c_void,
    ) -> Option<Retained<DispatchQueue>>;
    fn dispatch_release(object: *const c_void);
    fn dispatch_retain(object: *const c_void);
    safe fn dispatch_time(when: u64, nanoseconds: i64) -> u64;
}

impl DispatchQueue {
    /// The queue of the main thread.
    pub(crate) fn main() -> &'static Self {
        // SAFETY: the queue is there as long as the program.
        unsafe { &_dispatch_main_q }
    }

    /// A queue of its own, with a name for those who look for a fault.
    pub(crate) fn new(label: &CStr) -> Retained<Self> {
        // SAFETY: the name ends in a zero, and without attributes the queue is one that runs
        // one thing after the other.
        let own = unsafe { dispatch_queue_create(label.as_ptr(), null()) };
        own.expect("macOS has memory for a queue")
    }

    /// Runs `work` after what the queue has to do already.
    pub(crate) fn exec_async(&self, work: impl FnOnce() + Send + 'static) {
        let (context, work) = packed(work);
        // SAFETY: the function takes what it is given with, once.
        unsafe { dispatch_async_f(self, context, work) }
    }

    /// The same after `delay`.
    pub(crate) fn exec_after(&self, delay: Duration, work: impl FnOnce() + Send + 'static) {
        let when = dispatch_time(NOW, i64::try_from(delay.as_nanos()).unwrap_or(i64::MAX));
        let (context, work) = packed(work);
        // SAFETY: the function takes what it is given with, once.
        unsafe { dispatch_after_f(when, self, context, work) }
    }
}

/// `work` as a queue takes it: a function, and what that is told.
fn packed<F: FnOnce() + Send + 'static>(work: F) -> (*mut c_void, Work) {
    // An error of the editor ends the program here, because nothing is around it that could
    // go on. The pool is that of this work alone: the one of the event loop stays as long as
    // no event comes.
    unsafe extern "C" fn run<F: FnOnce()>(context: *mut c_void) {
        // SAFETY: the queue calls this once, with what was packed for it.
        let work = unsafe { Box::from_raw(context.cast::<F>()) };
        autoreleasepool(work);
    }

    (Box::into_raw(Box::new(work)).cast(), run::<F>)
}

/// A stream of the changes in a folder.
pub(crate) type FSEventStreamRef = *mut c_void;
pub(crate) type FSEventStreamEventFlags = u32;
pub(crate) type FSEventStreamEventId = u64;

/// What the stream calls for some changes: with the stream, what it was told, their number,
/// and a list each of their paths, their flags and their numbers.
pub(crate) type FSEventStreamCallback = unsafe extern "C-unwind" fn(
    stream: *const c_void,
    info: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    flags: *const FSEventStreamEventFlags,
    numbers: *const FSEventStreamEventId,
);

/// What a stream tells the function that it calls, and how that is counted and described,
/// which can be left out.
#[repr(C)]
pub(crate) struct FSEventStreamContext {
    pub(crate) version: CFIndex,
    pub(crate) info: *mut c_void,
    pub(crate) retain: *const c_void,
    pub(crate) release: *const c_void,
    pub(crate) copyDescription: *const c_void,
}

pub(crate) const kFSEventStreamCreateFlagFileEvents: u32 = 0x10;
pub(crate) const kFSEventStreamCreateFlagWatchRoot: u32 = 0x04;
pub(crate) const kFSEventStreamEventFlagKernelDropped: u32 = 0x04;
pub(crate) const kFSEventStreamEventFlagMustScanSubDirs: u32 = 0x01;
pub(crate) const kFSEventStreamEventFlagRootChanged: u32 = 0x20;
pub(crate) const kFSEventStreamEventFlagUserDropped: u32 = 0x02;

#[cfg_attr(target_os = "macos", link(name = "CoreServices", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) fn FSEventStreamCreate(
        memory: Option<&CFAllocator>,
        callback: FSEventStreamCallback,
        context: *const FSEventStreamContext,
        paths: &CFArray<CFString>,
        since: FSEventStreamEventId,
        latency: f64,
        flags: u32,
    ) -> FSEventStreamRef;
    pub(crate) fn FSEventStreamInvalidate(stream: FSEventStreamRef);
    pub(crate) fn FSEventStreamRelease(stream: FSEventStreamRef);
    pub(crate) fn FSEventStreamSetDispatchQueue(
        stream: FSEventStreamRef,
        queue: Option<&DispatchQueue>,
    );
    pub(crate) fn FSEventStreamStart(stream: FSEventStreamRef) -> Boolean;
    pub(crate) fn FSEventStreamStop(stream: FSEventStreamRef);
}

things! {
    SecKey;
}

#[cfg_attr(target_os = "macos", link(name = "Security", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static kSecAttrKeyClass: &'static CFString;
    pub(crate) safe static kSecAttrKeyClassPublic: &'static CFString;
    pub(crate) safe static kSecAttrKeyType: &'static CFString;
    pub(crate) safe static kSecAttrKeyTypeECSECPrimeRandom: &'static CFString;
    pub(crate) safe static kSecKeyAlgorithmECDSASignatureMessageRFC4754SHA256: &'static CFString;

    /// The attributes are ones of a key. In place of an error there can be null.
    pub(crate) fn SecKeyCreateWithData(
        data: &CFData,
        attributes: &CFDictionary<CFString, CFType>,
        error: *mut *mut CFError,
    ) -> Option<Retained<SecKey>>;
    /// In place of an error there can be null.
    pub(crate) fn SecKeyVerifySignature(
        key: &SecKey,
        algorithm: &CFString,
        data: &CFData,
        signature: &CFData,
        error: *mut *mut CFError,
    ) -> Boolean;
}
