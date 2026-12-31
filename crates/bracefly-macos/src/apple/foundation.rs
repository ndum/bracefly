//! Foundation: texts, lists, files and requests to servers as objects.

use std::ffi::c_void;
use std::fmt;
use std::marker::PhantomData;

use super::*;

/// How many or where, and where it can be below zero.
pub(crate) type NSUInteger = usize;
pub(crate) type NSInteger = isize;

// The structures of Core Graphics have these names here.
pub(crate) type NSPoint = CGPoint;
pub(crate) type NSRect = CGRect;
pub(crate) type NSSize = CGSize;

/// The name of something that a text can have.
pub(crate) type NSAttributedStringKey = NSString;

structures! {
    NSOperatingSystemVersion = "?" {
        majorVersion: NSInteger,
        minorVersion: NSInteger,
        patchVersion: NSInteger,
    }
    /// A part of a text, in units of UTF-16.
    NSRange = "_NSRange" {
        location: NSUInteger,
        length: NSUInteger,
    }
}

impl NSRange {
    pub(crate) const fn new(location: NSUInteger, length: NSUInteger) -> Self {
        Self { location, length }
    }
}

numbers! {
    NSSearchPathDirectory(NSUInteger) {
        ApplicationSupportDirectory = 14,
    }
}

flags! {
    NSFileManagerItemReplacementOptions(NSUInteger) {}
    NSSearchPathDomainMask(NSUInteger) {
        UserDomainMask = 1,
    }
}

/// Nowhere, as an index in a text.
pub(crate) const NSNotFound: NSInteger = NSInteger::MAX;

/// The errors of [`NSCocoaErrorDomain`] for which the editor has words.
pub(crate) const NSFileLockingError: NSInteger = 255;
pub(crate) const NSFileNoSuchFileError: NSInteger = 4;
pub(crate) const NSFileReadInvalidFileNameError: NSInteger = 258;
pub(crate) const NSFileReadNoPermissionError: NSInteger = 257;
pub(crate) const NSFileReadNoSuchFileError: NSInteger = 260;
pub(crate) const NSFileWriteFileExistsError: NSInteger = 516;
pub(crate) const NSFileWriteInvalidFileNameError: NSInteger = 514;
pub(crate) const NSFileWriteNoPermissionError: NSInteger = 513;
pub(crate) const NSFileWriteOutOfSpaceError: NSInteger = 640;
pub(crate) const NSFileWriteVolumeReadOnlyError: NSInteger = 642;

#[cfg_attr(target_os = "macos", link(name = "Foundation", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static NSCocoaErrorDomain: &'static NSString;
    pub(crate) safe static NSFileSystemFreeSize: &'static NSString;
}

classes! {
    /// What most classes extend.
    NSObject: AnyObject {}

    NSAppleEventDescriptor: NSObject {
        - attributeDescriptorForKeyword(keyword: u32) -> Option<Retained<NSAppleEventDescriptor>>;
    }

    NSAppleEventManager: NSObject {
        + sharedAppleEventManager() -> Retained<NSAppleEventManager>;
        - currentAppleEvent() -> Option<Retained<NSAppleEventDescriptor>>;
    }

    NSAttributedString: NSObject {
        new initWithString(text: &NSString) -> Retained<Self>;
        - string() -> Retained<NSString>;
    }

    NSData: NSObject {
        new unsafe initWithBytes_length(bytes: *const c_void, length: NSUInteger) -> Retained<Self>;
        - unsafe getBytes_length(buffer: *mut c_void, length: NSUInteger);
        - length() -> NSUInteger;
    }

    NSDate: NSObject {
        + dateWithTimeIntervalSince1970(seconds: f64) -> Retained<Self>;
    }

    NSError: NSObject {
        new unsafe initWithDomain_code_userInfo(
            domain: &NSString,
            code: NSInteger,
            info: Option<&NSDictionary<NSString, AnyObject>>,
        ) -> Retained<Self>;
        - code() -> NSInteger;
        - domain() -> Retained<NSString>;
        - localizedDescription() -> Retained<NSString>;
    }

    NSFileManager: NSObject {
        + defaultManager() -> Retained<NSFileManager>;
        - attributesOfFileSystemForPath_error(path: &NSString)
            => Retained<NSDictionary<NSString, AnyObject>>;
        - isWritableFileAtPath(path: &NSString) -> bool;
        - replaceItemAtURL_withItemAtURL_backupItemName_options_resultingItemURL_error(
            place: &NSURL,
            item: &NSURL,
            backup: Option<&NSString>,
            options: NSFileManagerItemReplacementOptions,
            result: Option<&mut *mut NSURL>,
        ) => ();
        - trashItemAtURL_resultingItemURL_error(
            item: &NSURL,
            result: Option<&mut *mut NSURL>,
        ) => ();
        - URLsForDirectory_inDomains(
            directory: NSSearchPathDirectory,
            domains: NSSearchPathDomainMask,
        ) -> Retained<NSArray<NSURL>>;
    }

    NSHTTPURLResponse: NSURLResponse {
        - statusCode() -> NSInteger;
    }

    NSLocale: NSObject {
        + currentLocale() -> Retained<NSLocale>;
        + preferredLanguages() -> Retained<NSArray<NSString>>;
        - localeIdentifier() -> Retained<NSString>;
        - regionCode() -> Option<Retained<NSString>>;
    }

    NSMutableURLRequest: NSURLRequest {
        + requestWithURL(address: &NSURL) -> Retained<Self>;
        - setHTTPBody(body: Option<&NSData>);
        - setHTTPMethod(method: &NSString);
        - setValue_forHTTPHeaderField(value: Option<&NSString>, field: &NSString);
    }

    NSNotification: NSObject {
        - object() -> Option<Retained<AnyObject>>;
    }

    NSNumber: NSValue {
        + numberWithBool(yes: bool) -> Retained<NSNumber>;
        + numberWithInteger(number: NSInteger) -> Retained<NSNumber>;
        + numberWithUnsignedInteger(number: NSUInteger) -> Retained<NSNumber>;
        - unsignedLongLongValue() -> u64;
    }

    NSOperationQueue: NSObject {}

    NSProcessInfo: NSObject {
        + processInfo() -> Retained<NSProcessInfo>;
        - operatingSystemVersion() -> NSOperatingSystemVersion;
        - physicalMemory() -> u64;
    }

    NSRunLoop: NSObject {
        + mainRunLoop() -> Retained<NSRunLoop>;
        /// Any thread may ask for it, and the block runs on the one of the loop.
        - unsafe performBlock(block: &Block);
    }

    NSString: NSObject {
        - isEqualToString(other: &NSString) -> bool;
        - precomposedStringWithCanonicalMapping() -> Retained<NSString>;
    }

    NSTimeZone: NSObject {
        + localTimeZone() -> Retained<NSTimeZone>;
        - secondsFromGMTForDate(date: &NSDate) -> NSInteger;
    }

    NSURL: NSObject {
        + fileURLWithPath(path: &NSString) -> Retained<NSURL>;
        + URLWithString(address: &NSString) -> Option<Retained<Self>>;
        - filePathURL() -> Option<Retained<NSURL>>;
        - isFileURL() -> bool;
        - path() -> Option<Retained<NSString>>;
        - scheme() -> Option<Retained<NSString>>;
    }

    NSURLRequest: NSObject {
        - URL() -> Option<Retained<NSURL>>;
    }

    NSURLResponse: NSObject {}

    NSURLSession: NSObject {
        /// Without a queue it makes one of its own, so that any thread can call the delegate.
        + unsafe sessionWithConfiguration_delegate_delegateQueue(
            configuration: &NSURLSessionConfiguration,
            delegate: Option<&NSURLSessionDelegate>,
            queue: Option<&NSOperationQueue>,
        ) -> Retained<NSURLSession>;
        - dataTaskWithRequest(request: &NSURLRequest) -> Retained<NSURLSessionDataTask>;
        - invalidateAndCancel();
    }

    NSURLSessionConfiguration: NSObject {
        + ephemeralSessionConfiguration() -> Retained<NSURLSessionConfiguration>;
        - setHTTPShouldSetCookies(yes: bool);
        - setTimeoutIntervalForRequest(seconds: f64);
        - setTimeoutIntervalForResource(seconds: f64);
        /// The version as its number in the protocol, `tls_protocol_version_t`.
        - setTLSMinimumSupportedProtocolVersion(version: u16);
        - setWaitsForConnectivity(yes: bool);
    }

    NSURLSessionDataTask: NSURLSessionTask {}

    NSURLSessionTask: NSObject {
        - cancel();
        - response() -> Option<Retained<NSURLResponse>>;
        - resume();
    }

    NSUserDefaults: NSObject {
        + standardUserDefaults() -> Retained<NSUserDefaults>;
        /// The values are of the kinds that a list of settings can have.
        - unsafe registerDefaults(defaults: &NSDictionary<NSString, AnyObject>);
    }

    NSValue: NSObject {
        + valueWithRange(range: NSRange) -> Retained<NSValue>;
    }

    NSURLSessionDataDelegate: NSURLSessionTaskDelegate, protocol {}
    NSURLSessionDelegate: AnyObject, protocol {}
    NSURLSessionTaskDelegate: NSURLSessionDelegate, protocol {}
}

/// The kinds of lists, whose entries are all of the same kind.
macro_rules! lists {
    ($($(#[$about:meta])* $name:ident<$($item:ident),+>;)*) => {$(
        $(#[$about])*
        #[repr(C)]
        pub(crate) struct $name<$($item),+> {
            above: NSObject,
            _items: PhantomData<($($item,)+)>,
        }

        impl<$($item),+> std::ops::Deref for $name<$($item),+> {
            type Target = NSObject;

            fn deref(&self) -> &NSObject {
                &self.above
            }
        }

        // SAFETY: it stands for nothing but an object of the runtime.
        unsafe impl<$($item: Object),+> Object for $name<$($item),+> {}

        // SAFETY: the runtime counts who holds an object.
        unsafe impl<$($item),+> Counted for $name<$($item),+> {
            unsafe fn hold(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { hold_object(this.cast()) }
            }

            unsafe fn let_go(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { let_go_of_object(this.cast()) }
            }
        }

        impl<$($item),+> Address for $name<$($item),+> {
            fn encode_address(types: &mut String) {
                types.push('@');
            }
        }

        impl<$($item: Object),+> Class for $name<$($item),+> {
            fn class() -> &'static AnyClass {
                static CLASS: KnownClass =
                    KnownClass::new(closed(concat!(stringify!($name), "\0").as_bytes()));
                CLASS.get()
            }
        }
    )*};
}

lists! {
    NSArray<T>;
    NSDictionary<K, V>;
}

impl<T: Object> NSArray<T> {
    methods! {
        + new() -> Retained<Self>;
        new unsafe initWithObjects_count(objects: *const *const T, count: NSUInteger)
            -> Retained<Self>;
        - count() -> NSUInteger;
        - firstObject() -> Option<Retained<T>>;
        - objectAtIndex(index: NSUInteger) -> Retained<T>;
    }

    pub(crate) fn from_slice(objects: &[&T]) -> Retained<Self> {
        // SAFETY: as many objects as the call is told, each of which the array holds.
        unsafe { Self::initWithObjects_count(objects.as_ptr().cast(), objects.len()) }
    }

    pub(crate) fn from_retained_slice(objects: &[Retained<T>]) -> Retained<Self> {
        // SAFETY: the same, because what holds an object is its address.
        unsafe { Self::initWithObjects_count(objects.as_ptr().cast(), objects.len()) }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Retained<T>> {
        (0..self.count()).map(|index| self.objectAtIndex(index))
    }
}

impl<K: Object, V: Object> NSDictionary<K, V> {
    methods! {
        new unsafe initWithObjects_forKeys_count(
            objects: *const *const V,
            keys: *const *const K,
            count: NSUInteger,
        ) -> Retained<Self>;
        - objectForKey(key: &K) -> Option<Retained<V>>;
    }

    pub(crate) fn from_slices<const COUNT: usize>(
        keys: [&K; COUNT],
        objects: [&V; COUNT],
    ) -> Retained<Self> {
        let (objects, keys) = (objects.as_ptr().cast(), keys.as_ptr().cast());
        // SAFETY: as many keys and objects as the call is told, each of which the dictionary
        // holds.
        unsafe { Self::initWithObjects_forKeys_count(objects, keys, COUNT) }
    }
}

impl NSData {
    pub(crate) fn from_slice(bytes: &[u8]) -> Retained<Self> {
        // SAFETY: as many bytes as the call is told, which it copies.
        unsafe { Self::initWithBytes_length(bytes.as_ptr().cast(), bytes.len()) }
    }

    pub(crate) fn to_vec(&self) -> Vec<u8> {
        let mut bytes = vec![0; self.length()];
        // SAFETY: there is room for as many bytes as the call is told.
        unsafe { self.getBytes_length(bytes.as_mut_ptr().cast(), bytes.len()) };
        bytes
    }
}

impl NSError {
    /// The reason that a method left at `address` when it failed. One that left none has a
    /// reason without words.
    ///
    /// # Safety
    ///
    /// Such an object or nothing is at the address.
    pub(crate) unsafe fn behind(address: *mut Self) -> Retained<Self> {
        // SAFETY: as the caller guarantees; a domain can be any text.
        unsafe {
            Retained::shown(address).unwrap_or_else(|| {
                Self::initWithDomain_code_userInfo(&NSString::from_str("Bracefly"), 0, None)
            })
        }
    }
}

impl NSString {
    pub(crate) fn from_str(text: &str) -> Retained<Self> {
        // SAFETY: a text of Core Foundation is one of Foundation.
        unsafe { CFString::from_str(text).cast() }
    }
}

/// The text, with half a sign as Core Foundation tells it.
impl fmt::Display for NSString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: a text of Foundation is one of Core Foundation.
        let own = unsafe { &*std::ptr::from_ref(self).cast::<CFString>() };
        fmt::Display::fmt(own, formatter)
    }
}
