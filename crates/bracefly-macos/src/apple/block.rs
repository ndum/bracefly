//! Blocks: functions of Objective-C with what they know. One of macOS is only called here;
//! one of the editor lies in a place of its own and can be held.

use std::ffi::{c_int, c_void};
use std::mem::ManuallyDrop;

use super::system::*;
use super::*;

/// What every block begins with.
#[repr(C)]
pub(crate) struct Block {
    class: *const c_void,
    flags: c_int,
    reserved: c_int,
    entry: Entry,
    form: *const Form,
}

/// How long a block is, and how what it knows is copied and ended.
#[repr(C)]
struct Form {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C-unwind" fn(to: *mut c_void, from: *const c_void),
    end: unsafe extern "C-unwind" fn(block: *mut c_void),
}

/// A block of the editor.
#[repr(C)]
pub(crate) struct OwnBlock {
    start: Block,
}

/// The same with the function of the editor that it runs.
#[repr(C)]
struct Whole<F> {
    start: Block,
    work: ManuallyDrop<F>,
}

/// `BLOCK_HAS_COPY_DISPOSE`: the form of the block says how it is copied and ended.
const HAS_ITS_WAYS: c_int = 1 << 25;

impl std::ops::Deref for OwnBlock {
    type Target = Block;

    fn deref(&self) -> &Block {
        &self.start
    }
}

// SAFETY: this is how blocks are counted. One that lies on the stack would move away at that,
// which `block` has done with each of these.
unsafe impl Counted for OwnBlock {
    unsafe fn hold(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { _Block_copy(this.cast()) };
    }

    unsafe fn let_go(this: *const Self) {
        // SAFETY: as the caller guarantees.
        unsafe { _Block_release(this.cast()) }
    }
}

impl Address for Block {
    fn encode_address(types: &mut String) {
        types.push_str("@?");
    }
}

impl Block {
    /// Calls it with `argument`.
    ///
    /// # Safety
    ///
    /// The block takes one such argument and answers nothing.
    pub(crate) unsafe fn call<T>(&self, argument: T) {
        // SAFETY: a block takes itself first, and the rest is as the caller guarantees.
        unsafe {
            let call: unsafe extern "C-unwind" fn(&Self, T) = std::mem::transmute(self.entry);
            call(self, argument);
        }
    }
}

/// A block that runs `work`.
pub(crate) fn block<F: Fn() + 'static>(work: F) -> Retained<OwnBlock> {
    unsafe extern "C-unwind" fn run<F: Fn()>(block: *const Whole<F>) {
        // SAFETY: whoever calls a block has it.
        unsafe { (*(*block).work)() }
    }

    const unsafe extern "C-unwind" fn copy(_to: *mut c_void, _from: *const c_void) {
        // What it knows has moved with the rest, and `block` forgets it.
    }

    unsafe extern "C-unwind" fn end<F>(block: *mut c_void) {
        // SAFETY: nobody has the block any more, and this is the only place where that ends.
        unsafe { ManuallyDrop::drop(&mut (*block.cast::<Whole<F>>()).work) }
    }

    trait HasForm {
        const FORM: Form;
    }

    impl<F> HasForm for Whole<F> {
        const FORM: Form = Form {
            reserved: 0,
            size: size_of::<Self>(),
            copy,
            end: end::<F>,
        };
    }

    let own = Whole {
        start: Block {
            class: (&raw const _NSConcreteStackBlock).cast(),
            flags: HAS_ITS_WAYS,
            reserved: 0,
            // SAFETY: only a block is called with this, by those who take one without an
            // argument.
            entry: unsafe {
                std::mem::transmute::<unsafe extern "C-unwind" fn(*const Whole<F>), Entry>(run::<F>)
            },
            form: const { &Whole::<F>::FORM },
        },
        work: ManuallyDrop::new(work),
    };
    // SAFETY: a whole block, which the call moves to a place of its own; what it knows goes
    // along, and here nothing ends it.
    let moved = unsafe { Retained::given(_Block_copy((&raw const own).cast()).cast()) };
    moved.expect("memory for a block")
}
