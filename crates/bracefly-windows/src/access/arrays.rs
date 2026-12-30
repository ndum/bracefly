//! The arrays in which UI Automation wants its answers.

use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARENUM, VT_I4, VT_R8, VT_UNKNOWN};
use windows::core::{Interface, Result};

/// An array of `count` things of the kind `kind`, of which `put` gives the address of each.
fn array_of(
    kind: VARENUM,
    count: usize,
    put: impl Fn(usize) -> *const core::ffi::c_void,
) -> Result<*mut SAFEARRAY> {
    let length = u32::try_from(count).unwrap_or(0);
    // SAFETY: an array of this kind, which is filled with as many things of it.
    unsafe {
        let array = SafeArrayCreateVector(kind, 0, length);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for index in 0..length {
            let place = i32::try_from(index).unwrap_or(0);
            if let Err(error) = SafeArrayPutElement(array, &raw const place, put(index as usize)) {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}

/// An array that holds `objects`, each of which is counted once more.
pub(super) fn of_objects<T: Interface>(objects: &[T]) -> Result<*mut SAFEARRAY> {
    array_of(VT_UNKNOWN, objects.len(), |index| objects[index].as_raw())
}

pub(super) fn of_numbers(numbers: &[i32]) -> Result<*mut SAFEARRAY> {
    array_of(VT_I4, numbers.len(), |index| {
        (&raw const numbers[index]).cast()
    })
}

pub(super) fn of_places(numbers: &[f64]) -> Result<*mut SAFEARRAY> {
    array_of(VT_R8, numbers.len(), |index| {
        (&raw const numbers[index]).cast()
    })
}
