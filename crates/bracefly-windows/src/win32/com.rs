//! Objects of COM: how the editor calls those of others and hands out its own. An object is
//! the address of a place where the address of a table of functions stands. The first three
//! functions of every table are the same: one asks the object for another interface, and two
//! count who holds it.

use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering, fence};

use super::*;

/// How an object is held: which methods can be called on it.
///
/// # Safety
///
/// The type is one address and nothing else, that of an object that has this interface.
pub(crate) unsafe trait Interface: Clone + Given<Place = Option<Self>> {
    /// The number by which an object is asked for it.
    const ID: GUID;

    fn as_raw(&self) -> *mut c_void {
        // SAFETY: it is one address, as every implementation guarantees.
        unsafe { std::mem::transmute_copy(self) }
    }

    /// The same object, held as another interface.
    fn cast<T: Interface>(&self) -> Result<T> {
        asked(self, &T::ID)
    }
}

/// What `object` answers when it is asked for the interface with the number `id`, which is
/// that of a `T`.
fn asked<T: Interface>(object: &impl Interface, id: &GUID) -> Result<T> {
    // SAFETY: the first function of every table, with a place for its answer.
    given(|place: *mut Option<T>| unsafe {
        method_at::<Query>(object, 0)(object.as_raw(), id, place.cast())
    })
}

/// What `call` puts into the place that it gets, when it says that it went well. What stands
/// there otherwise belongs to nobody here: some objects leave the address of one that they
/// have let go of.
pub(crate) fn given<T: Given>(call: impl FnOnce(*mut T::Place) -> HRESULT) -> Result<T> {
    let mut place = ManuallyDrop::new(T::EMPTY);
    call((&raw mut place).cast()).answer()?;
    T::given(ManuallyDrop::into_inner(place))
}

/// The same for a call that says in another way whether it went well, or that can go well
/// without an answer.
pub(crate) fn found<T>(call: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<Option<T>> {
    let mut place = ManuallyDrop::new(None);
    call((&raw mut place).cast())?;
    Ok(ManuallyDrop::into_inner(place))
}

/// What `look` finds in the value of the editor that `object` is, if it is one of the kind
/// `T`.
pub(crate) fn own_of<T: Object, R>(object: &IUnknown, look: impl FnOnce(&T) -> R) -> Option<R> {
    let own: IUnknown = asked(object, &T::OWN?).ok()?;
    // SAFETY: only an object of this kind knows the number, and it answers with its first
    // table.
    Some(look(unsafe { Held::own::<0>(own.as_raw()) }))
}

type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;

/// The function number `slot` in the table of `object`.
///
/// # Safety
///
/// The table is so long, and the function there is of the type `F`.
pub(crate) unsafe fn method_at<F: Copy>(object: &impl Interface, slot: usize) -> F {
    const {
        assert!(
            size_of::<F>() == size_of::<*const c_void>(),
            "it is a function"
        );
    };
    // SAFETY: as the caller guarantees; an object begins with the address of its table, and
    // nothing says that it lies at an even place.
    unsafe {
        let table = object
            .as_raw()
            .cast::<*const *const c_void>()
            .read_unaligned();
        std::mem::transmute_copy(&*table.add(slot))
    }
}

/// An object of which nothing more is known.
#[derive(Debug, Eq, PartialEq)]
#[repr(transparent)]
pub(crate) struct IUnknown(NonNull<c_void>);

// SAFETY: every object has this interface.
unsafe impl Interface for IUnknown {
    const ID: GUID = GUID::from_u128(0x0000_0000_0000_0000_c000_0000_0000_0046);
}

held! { IUnknown }

#[cfg(test)]
impl IUnknown {
    /// How often the object is held.
    pub(crate) fn holders(&self) -> u32 {
        // SAFETY: the second and the third function of every table, which count one more
        // holder and one less.
        unsafe {
            method_at::<Count>(self, 1)(self.as_raw());
            method_at::<Count>(self, 2)(self.as_raw())
        }
    }
}

impl Clone for IUnknown {
    fn clone(&self) -> Self {
        // SAFETY: the second function of every table, which counts one more holder.
        unsafe { method_at::<Count>(self, 1)(self.as_raw()) };
        Self(self.0)
    }
}

impl Drop for IUnknown {
    fn drop(&mut self) {
        // SAFETY: the third function of every table, which counts one holder less.
        unsafe { method_at::<Count>(self, 2)(self.as_raw()) };
    }
}

/// A value of the editor that others can hold as an object, by the macro `objects`.
///
/// # Safety
///
/// Each table is that of an interface for this type and the place where it stands.
pub(crate) unsafe trait Object: Send + Sync + Sized + 'static {
    /// The addresses of the tables, one for each interface.
    type Tables;
    const TABLES: Self::Tables;
    /// By which numbers one gets the interface of each table.
    const IDS: &'static [&'static [GUID]];
    /// The number by which the editor knows its own objects of this kind, where it has to.
    const OWN: Option<GUID>;
}

/// The functions of `T` that make up the table of the interface `I`, which stands at the
/// place `PLACE` of the object, by the macro `offered`.
pub(crate) struct Table<I, T, const PLACE: usize>(PhantomData<(I, T)>);

/// A value of the editor as an object. Who holds it has the address of one of the tables.
#[repr(C)]
pub(crate) struct Held<T: Object> {
    tables: T::Tables,
    holders: AtomicU32,
    /// What tells COM that every thread may call the object as it is, once somebody asks.
    marshaler: OnceLock<Option<IUnknown>>,
    own: T,
}

/// By which an object is asked whether every thread may call it, and by which it is asked how
/// it goes to another thread.
const AGILE: GUID = GUID::from_u128(0x94ea_2b94_e9cc_49e0_c0ff_ee64_ca8f_5b90);
const MARSHAL: GUID = GUID::from_u128(0x0000_0003_0000_0000_c000_0000_0000_0046);

impl<T: Object> Held<T> {
    /// `own` as an object that nobody but the caller holds, by the table at `place`.
    ///
    /// # Safety
    ///
    /// That table is the one of the interface `I`.
    pub(crate) unsafe fn hand_out<I: Interface>(own: T, place: usize) -> I {
        let object = Box::into_raw(Box::new(Self {
            tables: T::TABLES,
            holders: AtomicU32::new(1),
            marshaler: OnceLock::new(),
            own,
        }));
        // SAFETY: the object begins with its tables, and the address of one is what holds an
        // object as this interface, as the caller guarantees.
        unsafe { std::mem::transmute_copy(&object.cast::<*const c_void>().add(place)) }
    }

    /// The object of which `this` is the table at `PLACE`.
    const unsafe fn of<const PLACE: usize>(this: *mut c_void) -> *mut Self {
        // SAFETY: as the caller guarantees.
        unsafe { this.cast::<*const c_void>().sub(PLACE).cast() }
    }

    /// The value of the editor in the object of which `this` is the table at `PLACE`.
    ///
    /// # Safety
    ///
    /// It is one, and somebody holds it as long as the answer is used.
    pub(crate) unsafe fn own<'a, const PLACE: usize>(this: *mut c_void) -> &'a T {
        // SAFETY: as the caller guarantees.
        unsafe { &(*Self::of::<PLACE>(this)).own }
    }

    pub(crate) unsafe extern "system" fn query<const PLACE: usize>(
        this: *mut c_void,
        id: *const GUID,
        place: *mut *mut c_void,
    ) -> HRESULT {
        // SAFETY: whoever holds the object asks, with a number and a place for the answer.
        unsafe { Self::find(Self::of::<PLACE>(this), id, place) }
    }

    /// Puts `object` into `place` as the interface that `id` names, for one more holder. It is
    /// the same for all tables.
    unsafe fn find(object: *mut Self, id: *const GUID, place: *mut *mut c_void) -> HRESULT {
        if id.is_null() || place.is_null() {
            return E_POINTER;
        }
        // SAFETY: as the caller guarantees.
        unsafe {
            let (first, id) = (object.cast::<c_void>(), &*id);
            if *id == MARSHAL {
                let make = || CoCreateFreeThreadedMarshaler(first).ok();
                if let Some(marshaler) = (*object).marshaler.get_or_init(make) {
                    return method_at::<Query>(marshaler, 0)(marshaler.as_raw(), id, place);
                }
            }
            let at = if *id == IUnknown::ID || *id == AGILE || T::OWN == Some(*id) {
                Some(0)
            } else {
                T::IDS.iter().position(|own| own.contains(id))
            };
            let Some(at) = at else {
                place.write(null_mut());
                return E_NOINTERFACE;
            };
            (*object).holders.fetch_add(1, Ordering::Relaxed);
            place.write(first.cast::<*const c_void>().add(at).cast());
        }
        S_OK
    }

    pub(crate) unsafe extern "system" fn hold<const PLACE: usize>(this: *mut c_void) -> u32 {
        // SAFETY: whoever holds the object calls it.
        let holders = unsafe { &(*Self::of::<PLACE>(this)).holders };
        holders.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) unsafe extern "system" fn release<const PLACE: usize>(this: *mut c_void) -> u32 {
        // SAFETY: whoever holds the object calls it, and the last one ends it.
        unsafe {
            let object = Self::of::<PLACE>(this);
            let holders = (*object).holders.fetch_sub(1, Ordering::Release);
            assert_ne!(holders, 0, "somebody lets go of it who does not hold it");
            if holders == 1 {
                // What other threads did with it comes before its end.
                fence(Ordering::Acquire);
                drop(Box::from_raw(object));
            }
            holders - 1
        }
    }
}

/// Writes what `make` gives to `place`, or nothing beside the reason why it gives nothing.
///
/// # Safety
///
/// `place` is null or takes such a thing.
pub(crate) unsafe fn give<T: Given>(
    place: *mut T::Place,
    make: impl FnOnce() -> Result<T::Place>,
) -> HRESULT {
    if place.is_null() {
        return E_POINTER;
    }
    let (thing, answer) = match make() {
        Ok(thing) => (thing, S_OK),
        Err(error) => (T::EMPTY, error.into()),
    };
    // SAFETY: as the caller guarantees.
    unsafe { place.write(thing) };
    answer
}

/// Whether `slots` count up from the three functions that every table has.
pub(crate) const fn are_in_order(slots: &[usize]) -> bool {
    let mut at = 0;
    while at < slots.len() {
        if slots[at] != at + 3 {
            return false;
        }
        at += 1;
    }
    true
}

/// Makes the object of the class `class` that has the interface `T`.
///
/// # Safety
///
/// COM is set up on this thread.
pub(crate) unsafe fn CoCreateInstance<T: Interface>(class: &GUID, context: CLSCTX) -> Result<T> {
    #[link(name = "ole32.dll", kind = "raw-dylib", modifiers = "+verbatim")]
    unsafe extern "system" {
        fn CoCreateInstance(
            _: *const GUID,
            _: *mut c_void,
            _: CLSCTX,
            _: *const GUID,
            _: *mut *mut c_void,
        ) -> HRESULT;
    }
    // SAFETY: as the caller guarantees, with a place for an object with this interface.
    given(|place: *mut Option<T>| unsafe {
        CoCreateInstance(class, null_mut(), context, &T::ID, place.cast())
    })
}

numbers! {
    CLSCTX(u32) {
        CLSCTX_INPROC_SERVER = 1,
    }
}

flags! {
    COINIT(i32) {
        COINIT_APARTMENTTHREADED = 2,
        COINIT_DISABLE_OLE1DDE = 4,
        COINIT_MULTITHREADED = 0,
    }
}

functions! {
    "combase.dll" {
        fn CoCreateFreeThreadedMarshaler(object: *mut c_void) => IUnknown;
        fn CoTaskMemFree(memory: Option<*const c_void>);
    }
    "ole32.dll" {
        fn CoInitializeEx(
            reserved: Option<*const c_void>, kind: COINIT,
        ) -> HRESULT as Result<()>;
        fn CoUninitialize();
    }
}
