//! How much memory Windows can still give the editor.

use crate::size;
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// How exactly the limit of a job is found, in bytes.
const STEP: u64 = 1 << 20;

/// How many of `wanted` bytes this program can still commit, which is what
/// ends it when it asks for more; `None` when Windows does not say.
///
/// Whether they are there shows only when they are asked for: Windows can
/// enlarge its page file for them, and the number that it tells leaves out
/// what a job allows its programs.
#[must_use]
pub fn free_memory(wanted: u64) -> Option<u64> {
    if gives(wanted) {
        return Some(wanted);
    }
    let free = free_now()?;
    if free < wanted {
        return Some(free);
    }
    let (mut given, mut refused) = (0, wanted);
    while refused - given > STEP {
        let middle = given + (refused - given) / 2;
        if gives(middle) {
            given = middle;
        } else {
            refused = middle;
        }
    }
    Some(given)
}

/// How many bytes Windows says can be committed with its page file as it is.
fn free_now() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size::<MEMORYSTATUSEX>(),
        ..Default::default()
    };
    // SAFETY: the structure tells its length and outlives the call.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.ok()?;
    Some(status.ullAvailPageFile)
}

/// Whether Windows commits `bytes`. They are given back at once and never
/// touched, so that they take no physical memory.
fn gives(bytes: u64) -> bool {
    let Ok(size) = usize::try_from(bytes) else {
        return false;
    };
    // SAFETY: a new range of the address space, which nobody else knows; it is
    // released below and not used in between.
    let range = unsafe { VirtualAlloc(None, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
    if range.is_null() {
        return false;
    }
    // SAFETY: the range comes from the call above.
    let released = unsafe { VirtualFree(range, 0, MEM_RELEASE) };
    debug_assert!(released.is_ok(), "{released:?}");
    true
}

#[cfg(test)]
mod tests {
    use super::{free_memory, free_now, gives};

    #[test]
    fn windows_tells_how_much_it_can_still_give() {
        // A machine that builds the editor has some, and none has 2^50 bytes.
        assert_eq!(free_memory(1 << 20), Some(1 << 20));
        let free = free_now().expect("a number");
        assert!((1 << 20..1 << 50).contains(&free), "{free}");
        for wanted in [1 << 60, u64::MAX] {
            assert!(!gives(wanted));
            assert!(free_memory(wanted).is_some_and(|free| free < 1 << 50));
        }
        assert_eq!(free_memory(0), Some(0));
    }
}
