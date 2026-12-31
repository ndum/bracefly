//! What all declarations have in common. That each of them is right is no matter of a test:
//! a check beside the editor holds them against those of Microsoft.

use std::io::{Error, ErrorKind};
use std::sync::{Arc, Mutex};

use super::*;

#[test]
fn an_error_goes_to_com_and_comes_back() {
    // What COM wraps of Windows is a number that the library of Rust knows.
    let missing = Error::from(HRESULT(0x8007_0002_u32.cast_signed()));
    assert_eq!(missing.kind(), ErrorKind::NotFound);
    assert!(ERROR_FILE_NOT_FOUND.is(&missing) && !ERROR_ACCESS_DENIED.is(&missing));
    for answer in [
        E_FAIL,
        E_INVALIDARG,
        E_NOINTERFACE,
        E_OUTOFMEMORY,
        E_POINTER,
    ] {
        assert_eq!(HRESULT::from(Error::from(answer)), answer);
        assert!(answer.answer().is_err());
    }
    let words = Error::other("there is no graphics card");
    assert_eq!(HRESULT::from(words), E_FAIL);
    assert_eq!(HRESULT::from(Ok(())), S_OK);
    assert!(S_OK.answer().is_ok() && HRESULT(1).answer().is_ok());
}

#[test]
fn a_handle_that_names_nothing_is_an_error() {
    for nothing in [
        HANDLE(null_mut()),
        HANDLE(without_provenance_mut(usize::MAX)),
    ] {
        assert!(nothing.is_invalid());
        assert!(Answer::<Result<HANDLE>>::answer(nothing).is_err());
    }
    let thing = HANDLE(without_provenance_mut(8));
    assert_eq!(Answer::<Result<HANDLE>>::answer(thing).ok(), Some(thing));
}

#[test]
fn what_is_left_out_is_zero() {
    fn bytes<T: Plain + Passed<Raw = T>>(value: T) -> Vec<u8> {
        // SAFETY: a structure without gaps between its fields.
        let own = unsafe {
            std::slice::from_raw_parts(std::ptr::from_ref(&value).cast::<u8>(), size_of::<T>())
        };
        own.to_vec()
    }
    assert!(bytes(POINT::default()).iter().all(|byte| *byte == 0));
    assert!(
        bytes(TASKDIALOGCONFIG::default())
            .iter()
            .all(|byte| *byte == 0)
    );
    assert_eq!(None::<HWND>.pass(), HWND::default());
    assert_eq!((None::<u32>.pass(), Some(7_u32).pass()), (0, 7));
    assert_eq!((true.pass(), false.pass()), (BOOL(1), BOOL(0)));
    assert!(BOOL(-1).as_bool());
}

#[test]
fn texts_end_with_a_zero() {
    let own = w!("Bracefly");
    // SAFETY: a text that the program carries.
    unsafe {
        assert_eq!(own.to_string().expect("a text"), "Bracefly");
        assert_eq!(own.0.add(8).read(), 0);
        assert!(PCWSTR::null().as_wide().is_empty());
        assert_eq!(w!("").to_string().expect("a text"), "");
    }
    for text in ["", "a", "Grüsse €", "\u{1F600}\0x"] {
        let own = BSTR::from(text);
        assert_eq!(String::from_utf16_lossy(&own), text);
        assert_eq!(VARIANT::from(own).text(), text);
    }
}

#[test]
fn a_value_says_its_kind() {
    assert!(VARIANT::default().is_empty());
    assert_eq!(VARIANT::from(-3).number(), -3);
    assert!(VARIANT::from(true).truth() && !VARIANT::from(false).truth());
}

/// An object that counts by its `Arc` how many of it there are.
struct Thing(Arc<Mutex<Vec<&'static str>>>);

/// Another one, which cannot say who it is.
struct Other;

objects! {
    Thing = 0x1b9c_4f61_7a0e_4c0f_9a53_6c0c_1d4e_8a27: IInvokeProvider, IToggleProvider;
    Other: IInvokeProvider;
}

impl IInvokeProvider_Impl for Thing {
    fn Invoke(&self) -> Result<()> {
        self.0.lock().expect("it").push("invoked");
        Ok(())
    }
}

impl IToggleProvider_Impl for Thing {
    fn Toggle(&self) -> Result<()> {
        Err(E_OUTOFMEMORY.into())
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        let state = self.0.lock().expect("it").first().copied();
        state.map(|_| ToggleState_On).ok_or_else(|| E_FAIL.into())
    }
}

impl IInvokeProvider_Impl for Other {
    fn Invoke(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn an_object_lives_as_long_as_somebody_holds_it() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let first = IInvokeProvider::from(Thing(Arc::clone(&said)));
    assert_eq!((Arc::strong_count(&said), first.holders()), (2, 1));
    let second: IToggleProvider = first.cast().expect("the other interface");
    assert_eq!(first.holders(), 2);
    // One object, whichever way one holds it.
    let (one, other) = (first.cast::<IUnknown>(), second.cast::<IUnknown>());
    assert_eq!(one.expect("it"), other.expect("it"));
    let third = second.clone();
    drop((first, second));
    assert_eq!((Arc::strong_count(&said), third.holders()), (2, 1));
    // SAFETY: the object of this test, held as what it is.
    unsafe {
        assert!(third.ToggleState().is_err());
        third
            .cast::<IInvokeProvider>()
            .expect("it")
            .Invoke()
            .expect("done");
        assert_eq!(third.ToggleState().expect("a state"), ToggleState_On);
        let refused = third.Toggle().expect_err("an error");
        assert_eq!(HRESULT::from(refused), E_OUTOFMEMORY);
    }
    assert_eq!(third.holders(), 1);
    drop(third);
    assert_eq!(Arc::strong_count(&said), 1);
}

#[test]
fn an_object_says_what_it_is_and_what_not() {
    let own = IInvokeProvider::from(Thing(Arc::default()));
    let other = IInvokeProvider::from(Other);
    let error = own.cast::<IValueProvider>().expect_err("none");
    assert_eq!(HRESULT::from(error), E_NOINTERFACE);
    let count = |thing: &Thing| Arc::strong_count(&thing.0);
    assert_eq!(own_of(&own, count), Some(1));
    assert_eq!(own_of(&other, count), None);
    assert_eq!(own_of(&own, |_: &Other| ()), None);
    assert_eq!((own.holders(), other.holders()), (1, 1));
}

/// COM asks an object how it goes to another thread. Without an answer of its own it would
/// call the object only on the one that made it, which is that of a window here.
#[test]
fn every_thread_may_call_an_object() {
    type Query =
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut Option<IUnknown>) -> HRESULT;
    let own = IInvokeProvider::from(Thing(Arc::default()));
    let agile = GUID::from_u128(0x94ea_2b94_e9cc_49e0_c0ff_ee64_ca8f_5b90);
    let marshal = GUID::from_u128(0x0000_0003_0000_0000_c000_0000_0000_0046);
    for id in [agile, marshal, marshal] {
        let mut place = None;
        // SAFETY: the first function of every table, with a place for its answer.
        unsafe {
            let query = method_at::<Query>(&*own, 0);
            assert_eq!(query(own.as_raw(), &raw const id, &raw mut place), S_OK);
            assert_eq!(query(own.as_raw(), &raw const id, null_mut()), E_POINTER);
        }
        let found = place.expect("an answer");
        assert_eq!(own.holders(), 2);
        assert_eq!(found.cast::<IUnknown>().ok(), own.cast::<IUnknown>().ok());
    }
    assert_eq!(own.holders(), 1);
}

/// Whoever asks gets nothing beside an error, and no rest of what was there.
#[test]
fn a_place_is_empty_behind_an_error() {
    type State = unsafe extern "system" fn(*mut c_void, *mut ToggleState) -> HRESULT;
    let own = IToggleProvider::from(Thing(Arc::default()));
    let mut place = ToggleState(77);
    // SAFETY: the function with the number 4 of this interface.
    unsafe {
        let state = method_at::<State>(&*own, 4);
        assert_eq!(state(own.as_raw(), &raw mut place), E_FAIL);
        assert_eq!(state(own.as_raw(), null_mut()), E_POINTER);
    }
    assert_eq!(place, ToggleState(0));
}

#[test]
fn the_methods_of_an_interface_stand_in_their_order() {
    assert!(are_in_order(&[3, 4, 5]) && are_in_order(&[]));
    assert!(!are_in_order(&[3, 5]) && !are_in_order(&[4, 3]) && !are_in_order(&[0]));
}
