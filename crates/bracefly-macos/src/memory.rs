//! How much memory macOS can still give the editor.

use crate::apple::{
    NSFileManager, NSFileSystemFreeSize, NSNumber, NSProcessInfo, NSString, autoreleasepool,
};
use std::ffi::c_int;
use std::sync::OnceLock;

/// `HOST_VM_INFO64`, the flavor of `host_statistics64` for the memory.
const HOST_VM_INFO64: c_int = 4;

/// `vm_statistics64`: how the pages of the memory are used. Its layout is that
/// of `mach/vm_statistics.h`, which has it at a multiple of eight.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, Default)]
struct VmStatistics {
    /// Pages that hold nothing, those read ahead of a file among them.
    free: u32,
    active: u32,
    inactive: u32,
    wired: u32,
    zero_filled: u64,
    reactivated: u64,
    paged_in: u64,
    paged_out: u64,
    faults: u64,
    copies: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    /// Pages that their programs can do without.
    purgeable: u32,
    speculative: u32,
    decompressed: u64,
    compressed: u64,
    swapped_in: u64,
    swapped_out: u64,
    compressor: u32,
    throttled: u32,
    /// Pages of files, which can be read again.
    of_files: u32,
    of_programs: u32,
    in_compressor: u64,
    swapped: u64,
}

/// How many integers of 32 bits the structure is long, by which the call
/// counts it.
const COUNT: u32 = 40;
const _: () = assert!(size_of::<VmStatistics>() == 4 * COUNT as usize);

// The kernel's own calls, which the system library always has.
unsafe extern "C" {
    fn mach_host_self() -> u32;
    fn host_page_size(host: u32, size: *mut usize) -> c_int;
    fn host_statistics64(
        host: u32,
        flavor: c_int,
        statistics: *mut VmStatistics,
        count: *mut u32,
    ) -> c_int;
}

/// How many bytes this program can still get: the memory that nobody needs
/// just now and the room on the start volume, to which macOS moves the rest
/// as long as it has some, but no more than the machine has memory, because a
/// text beyond that would live on the disk. `None` when macOS does not say.
#[must_use]
pub fn free_memory(_wanted: u64) -> Option<u64> {
    // Whoever reads a file asks this, on any thread.
    autoreleasepool(|| {
        let whole = NSProcessInfo::processInfo().physicalMemory();
        let free = unused_memory()?.saturating_add(free_on_start_volume()?);
        Some(free.min(whole))
    })
}

/// How many bytes of the memory hold nothing that could not come back from
/// its file.
fn unused_memory() -> Option<u64> {
    // Each call would count one more user of the port.
    static HOST: OnceLock<u32> = OnceLock::new();
    // SAFETY: the call has no conditions.
    let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
    let mut size = 0_usize;
    let mut count = COUNT;
    let mut pages = VmStatistics::default();
    // SAFETY: the results outlive the calls, and `count` tells the second one
    // how much room there is.
    let is_told = unsafe {
        host_page_size(host, &raw mut size) == 0
            && host_statistics64(host, HOST_VM_INFO64, &raw mut pages, &raw mut count) == 0
    };
    if !is_told {
        return None;
    }
    let unused = [pages.free, pages.of_files, pages.purgeable];
    let unused: u64 = unused.into_iter().map(u64::from).sum();
    Some(unused.saturating_mul(u64::try_from(size).ok()?))
}

/// How many bytes are free on the volume that macOS started from, which shares
/// its room with the one for the memory that is moved out.
fn free_on_start_volume() -> Option<u64> {
    let manager = NSFileManager::defaultManager();
    let volume = manager.attributesOfFileSystemForPath_error(&NSString::from_str("/"));
    let free = volume.ok()?.objectForKey(NSFileSystemFreeSize)?;
    Some(free.downcast_ref::<NSNumber>()?.unsignedLongLongValue())
}

#[cfg(test)]
mod tests {
    use super::free_memory;
    use crate::apple::NSProcessInfo;

    #[test]
    fn macos_tells_how_much_memory_the_editor_can_get() {
        let whole = NSProcessInfo::processInfo().physicalMemory();
        let free = free_memory(0).expect("a number");
        assert!((100 << 20..=whole).contains(&free), "{free} of {whole}");
    }
}
