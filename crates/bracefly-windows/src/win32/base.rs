//! What everything of Windows has in common: how a value goes there and comes back, what an
//! answer means, texts, handles, and a few structures.

use std::io::Error;
use std::string::FromUtf16Error;

use super::*;

/// A value that can be all zeros, by which Windows knows that something is left out.
pub(crate) trait Nothing: Sized {
    const NOTHING: Self;
}

/// A value that Windows takes and gives as it is: a number, an address, or a structure of
/// both.
pub(crate) trait Plain: Nothing + Copy {}

/// What the editor can hand over in an argument, and what of it Windows gets.
pub(crate) trait Passed {
    type Raw;

    fn pass(self) -> Self::Raw;
}

/// What Windows hands to a function of the editor, taken for the call.
pub(crate) trait Taken<'a>: Passed {
    /// # Safety
    ///
    /// What `raw` names is there as long as `raw` is.
    unsafe fn take(raw: &'a Self::Raw) -> Self;
}

/// What a function gives in a place that its last argument names.
pub(crate) trait Given: Sized {
    type Place;
    /// The place before the function fills it.
    const EMPTY: Self::Place;

    fn given(place: Self::Place) -> Result<Self>;
}

/// The answer of a function as something else than what comes from Windows.
pub(crate) trait Answer<T> {
    fn answer(self) -> T;
}

/// Numbers, for which nothing is a zero.
macro_rules! plain {
    ($($kind:ty)*) => {$(
        impl Nothing for $kind {
            // SAFETY: all bits of a zero are zeros.
            const NOTHING: Self = unsafe { std::mem::zeroed() };
        }

        impl Plain for $kind {}
    )*};
}

plain! { u8 u16 u32 u64 usize i8 i16 i32 i64 isize f32 f64 }

impl<T> Nothing for *const T {
    const NOTHING: Self = null();
}

impl<T> Plain for *const T {}

impl<T> Nothing for *mut T {
    const NOTHING: Self = null_mut();
}

impl<T> Plain for *mut T {}

impl<T: Nothing, const COUNT: usize> Nothing for [T; COUNT] {
    const NOTHING: Self = [T::NOTHING; COUNT];
}

impl<T: Plain> Passed for T {
    type Raw = Self;

    fn pass(self) -> Self {
        self
    }
}

impl<T: Plain> Taken<'_> for T {
    unsafe fn take(raw: &Self) -> Self {
        *raw
    }
}

impl<T: Plain> Given for T {
    type Place = Self;
    const EMPTY: Self = T::NOTHING;

    fn given(place: Self) -> Result<Self> {
        Ok(place)
    }
}

impl<T: Plain> Passed for Option<T> {
    type Raw = T;

    fn pass(self) -> T {
        self.unwrap_or(T::NOTHING)
    }
}

impl Passed for bool {
    type Raw = BOOL;

    fn pass(self) -> BOOL {
        self.into()
    }
}

impl Taken<'_> for bool {
    unsafe fn take(raw: &BOOL) -> Self {
        raw.as_bool()
    }
}

/// Yes or no, where everything but a zero is a yes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct BOOL(pub(crate) i32);

impl BOOL {
    pub(crate) const fn as_bool(self) -> bool {
        self.0 != 0
    }
}

impl Nothing for BOOL {
    const NOTHING: Self = Self(0);
}

impl Plain for BOOL {}

impl From<bool> for BOOL {
    fn from(yes: bool) -> Self {
        Self(yes.into())
    }
}

impl Answer<Result<()>> for BOOL {
    /// Behind a no, Windows keeps the reason for the thread.
    fn answer(self) -> Result<()> {
        if self.as_bool() {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }
}

/// The answer of a function of COM: an error where it is negative.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct HRESULT(pub(crate) i32);

pub(crate) const S_OK: HRESULT = HRESULT(0);
pub(crate) const E_FAIL: HRESULT = HRESULT(0x8000_4005_u32.cast_signed());
pub(crate) const E_INVALIDARG: HRESULT = HRESULT(0x8007_0057_u32.cast_signed());
pub(crate) const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32.cast_signed());
pub(crate) const E_OUTOFMEMORY: HRESULT = HRESULT(0x8007_000E_u32.cast_signed());
pub(crate) const E_POINTER: HRESULT = HRESULT(0x8000_4003_u32.cast_signed());

/// The upper half of an answer of COM whose lower half is an error of Windows.
const OF_WINDOWS: i32 = 0x8007_0000_u32.cast_signed();

impl Answer<Result<()>> for HRESULT {
    fn answer(self) -> Result<()> {
        if self.0 < 0 { Err(self.into()) } else { Ok(()) }
    }
}

impl From<HRESULT> for Error {
    /// The number of Windows where there is one, because the library of Rust knows those.
    fn from(answer: HRESULT) -> Self {
        let is_of_windows = answer.0 & !0xFFFF == OF_WINDOWS;
        Self::from_raw_os_error(if is_of_windows {
            answer.0 & 0xFFFF
        } else {
            answer.0
        })
    }
}

impl From<Error> for HRESULT {
    fn from(error: Error) -> Self {
        match error.raw_os_error() {
            Some(code @ 1..=0xFFFF) => Self(OF_WINDOWS | code),
            Some(code) if code < 0 => Self(code),
            _ => E_FAIL,
        }
    }
}

impl From<Result<()>> for HRESULT {
    fn from(done: Result<()>) -> Self {
        done.map_or_else(Into::into, |()| S_OK)
    }
}

/// The number by which COM knows an interface or a class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct GUID(u32, u16, u16, [u8; 8]);

impl GUID {
    /// From the way in which it is written down, read as one number.
    #[expect(clippy::cast_possible_truncation, reason = "each part takes its bits")]
    pub(crate) const fn from_u128(number: u128) -> Self {
        Self(
            (number >> 96) as u32,
            (number >> 80) as u16,
            (number >> 64) as u16,
            (number as u64).to_be_bytes(),
        )
    }
}

/// A text in UTF-16 that a zero closes, or null for none.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct PCWSTR(pub(crate) *const u16);

/// Such a text that may be written.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct PWSTR(pub(crate) *mut u16);

impl PCWSTR {
    pub(crate) const fn null() -> Self {
        Self(std::ptr::null())
    }

    /// The text without its zero.
    ///
    /// # Safety
    ///
    /// The text is there, closed by a zero, as long as the answer is used.
    pub(crate) const unsafe fn as_wide<'a>(self) -> &'a [u16] {
        if self.0.is_null() {
            return &[];
        }
        // SAFETY: as the caller guarantees.
        unsafe {
            let mut length = 0;
            while *self.0.add(length) != 0 {
                length += 1;
            }
            std::slice::from_raw_parts(self.0, length)
        }
    }

    /// # Safety
    ///
    /// The text is there, closed by a zero.
    pub(crate) unsafe fn to_string(self) -> std::result::Result<String, FromUtf16Error> {
        // SAFETY: as the caller guarantees.
        String::from_utf16(unsafe { self.as_wide() })
    }
}

impl PWSTR {
    pub(crate) const fn null() -> Self {
        Self(std::ptr::null_mut())
    }

    /// # Safety
    ///
    /// The text is there, closed by a zero.
    pub(crate) unsafe fn to_string(self) -> std::result::Result<String, FromUtf16Error> {
        // SAFETY: as the caller guarantees.
        unsafe { PCWSTR(self.0).to_string() }
    }
}

impl Nothing for PCWSTR {
    const NOTHING: Self = Self::null();
}

impl Plain for PCWSTR {}

impl Nothing for PWSTR {
    const NOTHING: Self = Self::null();
}

impl Plain for PWSTR {}

/// `text` in UTF-16, closed by a zero, for the macro `w`. It takes plain ASCII, where each
/// sign is one unit.
pub(crate) const fn units<const COUNT: usize>(text: &str) -> [u16; COUNT] {
    let (bytes, mut units, mut at) = (text.as_bytes(), [0; COUNT], 0);
    while at < bytes.len() {
        assert!(bytes[at].is_ascii(), "a text of the editor's own");
        units[at] = bytes[at] as u16;
        at += 1;
    }
    units
}

/// How many `items` there are, as Windows counts them.
pub(crate) fn count<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

handles! { HANDLE HINSTANCE HMODULE HWND }

impl From<HMODULE> for HINSTANCE {
    fn from(library: HMODULE) -> Self {
        Self(library.0)
    }
}

numbers! {
    COLORREF(u32) {}
    HANDLE_FLAGS(u32) {
        HANDLE_FLAG_INHERIT = 1,
    }
    LPARAM(isize) {}
    LRESULT(isize) {}
    NTSTATUS(i32) {}
    WAIT_EVENT(u32) {
        WAIT_OBJECT_0 = 0,
        WAIT_TIMEOUT = 258,
    }
    WIN32_ERROR(u32) {
        ERROR_ACCESS_DENIED = 5,
        ERROR_BROKEN_PIPE = 109,
        ERROR_FILE_NOT_FOUND = 2,
        ERROR_INSUFFICIENT_BUFFER = 122,
        ERROR_IO_PENDING = 997,
        ERROR_NOTIFY_ENUM_DIR = 1022,
        ERROR_PIPE_BUSY = 231,
        ERROR_PIPE_CONNECTED = 535,
        ERROR_SUCCESS = 0,
        NO_ERROR = 0,
    }
    WPARAM(usize) {}
}

flags! {
    GENERIC_ACCESS_RIGHTS(u32) {
        GENERIC_READ = 0x8000_0000,
        GENERIC_WRITE = 0x4000_0000,
    }
}

impl NTSTATUS {
    pub(crate) const fn is_ok(self) -> bool {
        self.0 >= 0
    }
}

impl WIN32_ERROR {
    /// Whether `error` is this one.
    pub(crate) fn is(self, error: &Error) -> bool {
        error.raw_os_error() == Some(self.0.cast_signed())
    }
}

structures! {
    FILETIME {
        dwLowDateTime: u32,
        dwHighDateTime: u32,
    }
    #[derive(Eq, PartialEq)]
    POINT {
        x: i32,
        y: i32,
    }
    #[derive(Eq, PartialEq)]
    RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    SYSTEMTIME {
        wYear: u16,
        wMonth: u16,
        wDayOfWeek: u16,
        wDay: u16,
        wHour: u16,
        wMinute: u16,
        wSecond: u16,
        wMilliseconds: u16,
    }
}
