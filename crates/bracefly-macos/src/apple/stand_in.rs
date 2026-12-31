//! What stands for the runtime of Objective-C in the tests on other systems. It keeps to the
//! rules of the real one, and where that would let a mistake pass, it does not: whoever
//! touches an object that nobody holds any more, sends a message that a class does not have,
//! or shows an object where no pool is, ends the test.
//!
//! An object begins with the address of its class, as in the real one, and a class is an
//! object whose class has the methods of the class itself. Of the classes of macOS there is
//! only `NSObject`.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{NonNull, null, null_mut};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::{AnyClass, AnyObject, AnyProtocol, Entry, Sel};

/// A class.
#[repr(C)]
struct Kind {
    /// The class of the class.
    class: *const Self,
    above: *const Self,
    name: CString,
    inside: Mutex<Inside>,
}

/// What of a class can change.
#[derive(Default)]
struct Inside {
    methods: HashMap<Sel, Entry>,
    /// How many bytes an object has.
    size: usize,
    variables: HashMap<CString, NonNull<Ivar>>,
    is_registered: bool,
}

/// A variable of the objects of a class.
pub(super) struct Ivar {
    offset: isize,
}

/// What all threads know: the classes by their names, the names of the methods, and what is
/// alive, with the number of those who hold it and its size.
#[derive(Default)]
struct World {
    classes: HashMap<CString, NonNull<Kind>>,
    names: HashMap<CString, NonNull<c_char>>,
    alive: HashMap<usize, (usize, Layout)>,
}

// SAFETY: what stands behind the addresses never goes away or is guarded by this.
unsafe impl Send for World {}

static WORLD: LazyLock<Mutex<World>> = LazyLock::new(|| {
    let mut world = World::default();
    let root = add(&mut world, null(), c"NSObject");
    let methods = |kind: *const Kind, all: &[(&CStr, *const ())]| {
        for (name, method) in all {
            // SAFETY: the class is a new one, and the runtime calls each as its name says.
            unsafe {
                let method = std::mem::transmute::<*const (), Entry>(*method);
                let name = Sel::from_address(note(&mut world, name));
                guard(&(*kind).inside).methods.insert(name, method);
            }
        }
    };
    let mut methods = methods;
    methods(
        root.as_ptr(),
        &[
            (c"init", object::init as *const ()),
            (c"dealloc", object::end as *const ()),
            (c"isKindOfClass:", object::is_kind_of as *const ()),
        ],
    );
    // SAFETY: the class is there.
    methods(
        unsafe { (*root.as_ptr()).class },
        &[(c"new", object::new as *const ())],
    );
    // SAFETY: the same.
    unsafe {
        guard(&(*root.as_ptr()).inside).size = size_of::<*const Kind>();
        guard(&(*root.as_ptr()).inside).is_registered = true;
    }
    Mutex::new(world)
});

thread_local! {
    /// What waits in the pools of the thread, the last pool at the end.
    static POOLS: RefCell<Vec<Vec<*mut AnyObject>>> = const { RefCell::new(Vec::new()) };
}

fn guard<T>(own: &Mutex<T>) -> MutexGuard<'_, T> {
    own.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name `name`, which gets its place for ever at the first call.
fn note(world: &mut World, name: &CStr) -> NonNull<c_void> {
    let own = world.names.entry(name.to_owned());
    let own = own.or_insert_with(|| {
        NonNull::new(name.to_owned().into_raw()).expect("the address of a name")
    });
    own.cast()
}

/// A new class below `above`, and its own class.
fn add(world: &mut World, above: *const Kind, name: &CStr) -> NonNull<Kind> {
    let kind = |class: *const Kind, above: *const Kind, size: usize| {
        let inside = Inside {
            size,
            ..Inside::default()
        };
        let kind = Kind {
            class,
            above,
            name: name.to_owned(),
            inside: Mutex::new(inside),
        };
        NonNull::from(Box::leak(Box::new(kind)))
    };
    // SAFETY: a class never goes away.
    let (of_class, size) = unsafe {
        above.as_ref().map_or((null(), 0), |above| {
            (above.class, guard(&above.inside).size)
        })
    };
    let own = kind(kind(null(), of_class, 0).as_ptr(), above, size);
    world.classes.insert(name.to_owned(), own);
    own
}

/// The methods of `NSObject`.
mod object {
    use super::*;

    pub(super) const unsafe extern "C-unwind" fn init(
        own: *mut AnyObject,
        _: Sel,
    ) -> *mut AnyObject {
        own
    }

    pub(super) unsafe extern "C-unwind" fn new(class: &AnyClass, _: Sel) -> *mut AnyObject {
        // SAFETY: the class is there.
        unsafe { objc_alloc(class) }
    }

    pub(super) unsafe extern "C-unwind" fn end(own: *mut AnyObject, _: Sel) {
        let gone = guard(&WORLD).alive.remove(&own.addr());
        let (holders, layout) = gone.expect("an object ends once");
        assert_eq!(holders, 0, "only the runtime ends an object");
        // Its address can be the one of a new object of another thread from here on.
        ENDS.with_borrow_mut(|ends| ends.retain(|one| *one != own.addr()));
        // SAFETY: the memory was given with this layout, and nobody has it any more.
        unsafe { dealloc(own.cast(), layout) }
    }

    pub(super) unsafe extern "C-unwind" fn is_kind_of(
        own: *mut AnyObject,
        _: Sel,
        class: &AnyClass,
    ) -> bool {
        let wanted = std::ptr::from_ref(class).cast::<Kind>();
        let mut kind = kind_of(own);
        while !kind.is_null() && kind != wanted {
            // SAFETY: a class never goes away.
            kind = unsafe { (*kind).above };
        }
        !kind.is_null()
    }
}

/// The class of the object at `object`, which has to be there.
fn kind_of(object: *mut AnyObject) -> *const Kind {
    let is_there = {
        let world = guard(&WORLD);
        let mut classes = world.classes.values();
        let address = object.addr();
        world
            .alive
            .get(&address)
            .is_some_and(|(holders, _)| *holders > 0)
            || classes.any(|class| class.addr().get() == address)
            || ENDS.with_borrow(|ends| ends.contains(&address))
    };
    assert!(is_there, "a message to an object that is gone");
    // SAFETY: an object begins with its class.
    unsafe { *object.cast::<*const Kind>() }
}

thread_local! {
    /// The objects that end at the moment, to which messages can still go.
    static ENDS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// The method that the object at `receiver` has for `selector`.
pub(super) fn method_of(receiver: *mut AnyObject, selector: Sel) -> Entry {
    let kind = kind_of(receiver);
    // SAFETY: a class never goes away.
    let class = unsafe { &*kind.cast::<AnyClass>() };
    let method = class_getMethodImplementation(class, selector);
    method.unwrap_or_else(|| panic!("{:?} is no method of the object", selector.name()))
}

pub(super) fn class_getMethodImplementation(class: &AnyClass, selector: Sel) -> Option<Entry> {
    let mut kind = std::ptr::from_ref(class).cast::<Kind>();
    // SAFETY: a class never goes away.
    while let Some(own) = unsafe { kind.as_ref() } {
        if let Some(method) = guard(&own.inside).methods.get(&selector) {
            return Some(*method);
        }
        kind = own.above;
    }
    None
}

pub(super) unsafe fn objc_getClass(name: *const c_char) -> Option<&'static AnyClass> {
    // SAFETY: the name ends in a zero, and a class never goes away.
    unsafe {
        let own = guard(&WORLD).classes.get(CStr::from_ptr(name)).copied()?;
        Some(own.cast().as_ref())
    }
}

/// No class of macOS keeps to a protocol here, so none is known.
pub(super) const unsafe fn objc_getProtocol(_name: *const c_char) -> Option<&'static AnyProtocol> {
    None
}

pub(super) const unsafe fn class_addProtocol(
    _class: *mut AnyClass,
    _protocol: &AnyProtocol,
) -> bool {
    true
}

#[expect(clippy::unnecessary_wraps, reason = "as the real one answers")]
pub(super) unsafe fn sel_registerName(name: *const c_char) -> Option<Sel> {
    // SAFETY: the name ends in a zero.
    let name = unsafe { CStr::from_ptr(name) };
    Some(Sel::from_address(note(&mut guard(&WORLD), name)))
}

#[expect(clippy::missing_const_for_fn, reason = "the real one is none either")]
pub(super) fn sel_getName(selector: Sel) -> *const c_char {
    selector.address().as_ptr().cast()
}

pub(super) unsafe fn objc_alloc(class: &AnyClass) -> *mut AnyObject {
    let kind = std::ptr::from_ref(class).cast::<Kind>();
    // SAFETY: a class never goes away; an object begins with its class.
    unsafe {
        // Whoever has the world may ask a class, but not the other way round.
        let (size, is_registered) = {
            let inside = guard(&(*kind).inside);
            (inside.size, inside.is_registered)
        };
        assert!(is_registered, "a class is ready before its objects");
        let layout = Layout::from_size_align(size, 16).expect("a size");
        let object = alloc_zeroed(layout).cast::<AnyObject>();
        object.cast::<*const Kind>().write(kind);
        guard(&WORLD).alive.insert(object.addr(), (1, layout));
        object
    }
}

/// Changes how many hold what is at `address`, and says how many do.
fn count(address: usize, by: isize) -> usize {
    let mut world = guard(&WORLD);
    let holders = world.alive.get_mut(&address);
    let holders = holders.map(|(holders, _)| holders);
    match holders.filter(|holders| **holders > 0) {
        Some(holders) => {
            *holders = holders.checked_add_signed(by).expect("somebody holds it");
            *holders
        }
        None => {
            drop(world);
            panic!("nobody holds this any more");
        }
    }
}

pub(super) unsafe fn objc_retain(object: *mut AnyObject) -> *mut AnyObject {
    let is_class = guard(&WORLD)
        .classes
        .values()
        .any(|class| class.addr().get() == object.addr());
    if !is_class {
        count(object.addr(), 1);
    }
    object
}

pub(super) unsafe fn objc_release(object: *mut AnyObject) {
    if count(object.addr(), -1) > 0 {
        return;
    }
    ENDS.with_borrow_mut(|ends| ends.push(object.addr()));
    let selector = Sel::register(c"dealloc");
    // SAFETY: every object has this method, which takes nothing.
    unsafe {
        let end = method_of(object, selector);
        let end =
            std::mem::transmute::<Entry, unsafe extern "C-unwind" fn(*mut AnyObject, Sel)>(end);
        end(object, selector);
    }
    let is_gone = ENDS.with_borrow(|ends| !ends.contains(&object.addr()));
    assert!(is_gone, "a class has the one above it end the object");
}

pub(super) unsafe fn objc_autorelease(object: *mut AnyObject) -> *mut AnyObject {
    POOLS.with_borrow_mut(|pools| {
        let pool = pools.last_mut();
        pool.expect("an object is shown where a pool is")
            .push(object);
    });
    object
}

pub(super) fn objc_autoreleasePoolPush() -> *mut c_void {
    POOLS.with_borrow_mut(|pools| {
        pools.push(Vec::new());
        std::ptr::without_provenance_mut(pools.len())
    })
}

pub(super) unsafe fn objc_autoreleasePoolPop(pool: *mut c_void) {
    let depth = POOLS.with_borrow(Vec::len);
    assert_eq!(
        pool.addr(),
        depth,
        "the pool that was opened last ends first"
    );
    let next = || POOLS.with_borrow_mut(|pools| pools.last_mut().and_then(Vec::pop));
    while let Some(object) = next() {
        // SAFETY: the pool holds it.
        unsafe { objc_release(object) };
    }
    POOLS.with_borrow_mut(Vec::pop);
}

pub(super) unsafe fn objc_allocateClassPair(
    above: &AnyClass,
    name: *const c_char,
    _extra: usize,
) -> *mut AnyClass {
    let mut world = guard(&WORLD);
    // SAFETY: the name ends in a zero.
    let name = unsafe { CStr::from_ptr(name) };
    if world.classes.contains_key(name) {
        return null_mut();
    }
    let above = std::ptr::from_ref(above).cast();
    add(&mut world, above, name).as_ptr().cast()
}

pub(super) unsafe fn class_addIvar(
    class: *mut AnyClass,
    name: *const c_char,
    size: usize,
    alignment: u8,
    _types: *const c_char,
) -> bool {
    // SAFETY: the class is there, and the name ends in a zero.
    let (mut inside, name) = unsafe {
        let kind = &*class.cast::<Kind>();
        (guard(&kind.inside), CStr::from_ptr(name))
    };
    if inside.is_registered || inside.variables.contains_key(name) {
        return false;
    }
    let start = inside.size.next_multiple_of(1 << alignment);
    let variable = Ivar {
        offset: start.cast_signed(),
    };
    let variable = NonNull::from(Box::leak(Box::new(variable)));
    inside.variables.insert(name.to_owned(), variable);
    inside.size = start + size;
    true
}

pub(super) unsafe fn class_addMethod(
    class: *mut AnyClass,
    name: Sel,
    entry: Entry,
    types: *const c_char,
) -> bool {
    // SAFETY: the types end in a zero, and the class is there.
    unsafe {
        assert!(!CStr::from_ptr(types).is_empty(), "a method has types");
        let mut inside = guard(&(*class.cast::<Kind>()).inside);
        inside.methods.insert(name, entry).is_none()
    }
}

pub(super) unsafe fn objc_registerClassPair(class: *mut AnyClass) {
    // SAFETY: the class is there.
    unsafe { guard(&(*class.cast::<Kind>()).inside).is_registered = true };
}

pub(super) unsafe fn class_getInstanceVariable(
    class: &AnyClass,
    name: *const c_char,
) -> *const Ivar {
    let kind = std::ptr::from_ref(class).cast::<Kind>();
    // SAFETY: the class is there, and the name ends in a zero.
    unsafe {
        let inside = guard(&(*kind).inside);
        let own = inside.variables.get(CStr::from_ptr(name));
        own.map_or(null(), |own| own.as_ptr())
    }
}

pub(super) const unsafe fn ivar_getOffset(variable: *const Ivar) -> isize {
    // SAFETY: a variable stays with its class.
    unsafe { (*variable).offset }
}

pub(super) const fn pthread_main_np() -> c_int {
    1
}

/// Only its address counts.
pub(super) static _NSConcreteStackBlock: c_int = 0;

/// What the runtime of the blocks knows of one.
#[repr(C)]
struct Block {
    class: *const c_void,
    flags: c_int,
    reserved: c_int,
    entry: Entry,
    form: *const Form,
}

#[repr(C)]
struct Form {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C-unwind" fn(*mut c_void, *const c_void),
    end: unsafe extern "C-unwind" fn(*mut c_void),
}

/// A block that was moved away from the stack, and one whose form says how it is copied.
const IS_MOVED: c_int = 1 << 24;
const HAS_ITS_WAYS: c_int = 1 << 25;

pub(super) unsafe fn _Block_copy(block: *const c_void) -> *mut c_void {
    let own = block.cast::<Block>();
    // SAFETY: a block begins this way, and its form says how long it is.
    unsafe {
        if (*own).flags & IS_MOVED != 0 {
            count(block.addr(), 1);
            return block.cast_mut();
        }
        assert_eq!((*own).class, (&raw const _NSConcreteStackBlock).cast());
        assert_eq!((*own).flags, HAS_ITS_WAYS);
        let size = (*(*own).form).size;
        let layout = Layout::from_size_align(size, 16).expect("a size");
        let moved = alloc_zeroed(layout).cast::<c_void>();
        std::ptr::copy_nonoverlapping(block.cast::<u8>(), moved.cast(), size);
        (*moved.cast::<Block>()).flags |= IS_MOVED;
        ((*(*own).form).copy)(moved, block);
        guard(&WORLD).alive.insert(moved.addr(), (1, layout));
        moved
    }
}

pub(super) unsafe fn _Block_release(block: *const c_void) {
    if count(block.addr(), -1) > 0 {
        return;
    }
    // SAFETY: nobody has the block any more.
    unsafe {
        ((*(*block.cast::<Block>()).form).end)(block.cast_mut());
        let gone = guard(&WORLD).alive.remove(&block.addr());
        let (_, layout) = gone.expect("a block ends once");
        dealloc(block.cast_mut().cast(), layout);
    }
}

/// Core Foundation makes the texts, and there is none here. The messages name these functions
/// for a method that fails without a reason, which no test has.
mod texts {
    #[unsafe(no_mangle)]
    extern "C" fn CFStringCreateWithBytes() {
        unreachable!("no test makes a text")
    }

    #[unsafe(no_mangle)]
    extern "C" fn CFRelease() {
        unreachable!("no test has a text")
    }
}
