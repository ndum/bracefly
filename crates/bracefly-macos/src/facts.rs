//! What macOS says of the computer and of this program at the moment, for the
//! section About of the settings.

use std::ffi::{c_int, c_void};
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bracefly_core::system_error::SystemError;
use bracefly_core::ui::Facts;
use objc2_app_kit::{NSWindow, NSWorkspace};
use objc2_foundation::{NSArray, NSString, NSURL};

use crate::window::quiet;

/// `TASK_VM_INFO` of `mach/task_info.h`.
const TASK_VM_INFO: c_int = 22;
/// `PROC_PIDTBSDINFO` of `sys/proc_info.h`.
const PROC_PIDTBSDINFO: c_int = 3;

/// `task_vm_info` of `mach/task_info.h` up to the last field that is read here. The
/// kernel fills as much as it is told that there is room for.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct VmInfo {
    virtual_size: u64,
    region_count: i32,
    page_size: i32,
    /// The resident memory, and that of devices, of the program, of files, what can
    /// be reused, purged and is compressed, most of them with their peaks.
    others: [u64; 16],
    /// What the Activity Monitor calls the memory of a program.
    footprint: u64,
    addresses: [u64; 2],
    /// The highest footprint, what can be purged, and what belongs to the network and
    /// to media.
    ledgers: [i64; 13],
    /// What of the footprint belongs to the graphics, and that of it which is
    /// compressed.
    graphics: [i64; 2],
    /// What of the graphics is not in the footprint, and the memory of neural networks.
    rest: [i64; 6],
}

/// How many integers of 32 bits that is, by which the call counts it.
const COUNT: u32 = 84;
const _: () = assert!(size_of::<VmInfo>() == 4 * COUNT as usize);

/// `proc_bsdinfo` of `sys/proc_info.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct ProcessInfo {
    /// Its flags, its state and the numbers of the process and of its users.
    numbers: [u32; 12],
    names: [u8; 48],
    others: [u32; 6],
    start_seconds: u64,
    start_microseconds: u64,
}

const _: () = assert!(size_of::<ProcessInfo>() == 136);

unsafe extern "C" {
    /// This program for the calls of the kernel.
    static mach_task_self_: u32;

    fn task_info(task: u32, flavor: c_int, info: *mut c_void, count: *mut u32) -> c_int;
    fn proc_pidinfo(
        process: c_int,
        flavor: c_int,
        argument: u64,
        info: *mut c_void,
        size: c_int,
    ) -> c_int;
}

/// How long it took from the start of this process to its first frame.
static FIRST_FRAME: OnceLock<Option<Duration>> = OnceLock::new();

/// What the graphics call themselves.
static CARD: Mutex<String> = Mutex::new(String::new());

/// Notes that a frame shows, of which only the first one counts.
pub(crate) fn frame_shows() {
    FIRST_FRAME.get_or_init(since_start);
}

/// Notes the graphics that all windows draw with.
pub(crate) fn draws_with(card: String) {
    *CARD.lock().unwrap_or_else(PoisonError::into_inner) = card;
}

/// How long ago this process began.
fn since_start() -> Option<Duration> {
    let mut info = ProcessInfo {
        numbers: [0; 12],
        names: [0; 48],
        others: [0; 6],
        start_seconds: 0,
        start_microseconds: 0,
    };
    let size = c_int::try_from(size_of::<ProcessInfo>()).ok()?;
    let own = c_int::try_from(std::process::id()).ok()?;
    // SAFETY: the structure has the size that the call is told.
    let written = unsafe { proc_pidinfo(own, PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    if written != size {
        return None;
    }
    let begun =
        Duration::from_secs(info.start_seconds) + Duration::from_micros(info.start_microseconds);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    now.checked_sub(begun)
}

impl VmInfo {
    /// What the kernel says at the moment.
    fn now() -> Option<Self> {
        let mut info = Self::default();
        let mut count = COUNT;
        // SAFETY: the structure has room for as many integers as the call is told, and
        // the number of this program never changes.
        let answer = unsafe {
            task_info(
                mach_task_self_,
                TASK_VM_INFO,
                (&raw mut info).cast(),
                &raw mut count,
            )
        };
        (answer == 0 && count >= COUNT).then_some(info)
    }

    /// How many bytes of the footprint belong to the graphics.
    fn of_graphics(&self) -> u64 {
        let parts = self.graphics.iter();
        parts.map(|part| u64::try_from(*part).unwrap_or(0)).sum()
    }
}

/// How many bytes of memory this program has without those of the graphics. Whatever a
/// program draws, the driver holds 200 MB for it until a second after the last frame, so
/// the number would tell of the driver whenever somebody looks at it.
fn memory() -> Option<u64> {
    let info = VmInfo::now()?;
    Some(info.footprint.saturating_sub(info.of_graphics()))
}

/// The size of the screen that `window` is on, in its pixels.
fn screen(window: &NSWindow) -> Option<(u32, u32)> {
    let screen = window.screen()?;
    let (size, scale) = (screen.frame().size, screen.backingScaleFactor());
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the pixels of a screen"
    )]
    let pixels = |points: f64| (points * scale).round() as u32;
    Some((pixels(size.width), pixels(size.height)))
}

/// All of it for the program in `window`.
pub(crate) fn of(window: Option<&NSWindow>) -> Facts {
    let card = CARD.lock().unwrap_or_else(PoisonError::into_inner);
    let card = card.clone();
    Facts {
        graphics: format!("Metal, {card}"),
        screen: window.and_then(screen),
        memory: memory(),
        first_frame: FIRST_FRAME.get().copied().flatten(),
        running: since_start(),
    }
}

/// Shows `folder` in the Finder. A folder can be a program, which would start; those have
/// an ending, and what has one shows among its neighbours. A link to one can be called
/// anything, so what counts is where it leads.
///
/// # Errors
///
/// If macOS does not show it.
pub(crate) fn show_folder(folder: &Path) -> Result<(), SystemError> {
    // Nobody would see it in a check.
    if quiet() {
        bracefly_core::report!("folder: {}", folder.display());
        return Ok(());
    }
    let folder = std::fs::canonicalize(folder)?;
    let path = NSString::from_str(&folder.to_string_lossy());
    let place = NSURL::fileURLWithPath(&path);
    let workspace = NSWorkspace::sharedWorkspace();
    if folder.extension().is_some() || workspace.isFilePackageAtPath(&path) {
        workspace.activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[place]));
        return Ok(());
    }
    open(&place)
}

/// Opens `address`, which the core has looked at, in the browser or in the program for
/// mails.
///
/// # Errors
///
/// If macOS does not open it.
pub(crate) fn open_address(address: &str) -> Result<(), SystemError> {
    if quiet() {
        bracefly_core::report!("address: {address}");
        return Ok(());
    }
    let address = NSURL::URLWithString(&NSString::from_str(address));
    address.map_or(Err(SystemError::Missing), |address| open(&address))
}

/// Opens what `place` names, as a double click does.
fn open(place: &NSURL) -> Result<(), SystemError> {
    if NSWorkspace::sharedWorkspace().openURL(place) {
        Ok(())
    } else {
        Err(SystemError::Missing)
    }
}

#[cfg(test)]
mod tests {
    use objc2_metal::{MTLBuffer, MTLCreateSystemDefaultDevice, MTLDevice, MTLResourceOptions};

    use super::{VmInfo, memory};

    /// The kernel tells the parts one after the other, so a wrong place in the structure
    /// would show here.
    #[test]
    fn the_memory_of_the_graphics_is_told_apart() {
        const SIZE: usize = 48 << 20;
        let device = MTLCreateSystemDefaultDevice().expect("a device");
        let buffer = device
            .newBufferWithLength_options(SIZE, MTLResourceOptions::StorageModeShared)
            .expect("a buffer");
        // SAFETY: the buffer has that many bytes, and nothing else uses it.
        unsafe { buffer.contents().cast::<u8>().write_bytes(1, SIZE) };
        let info = VmInfo::now().expect("an answer");
        assert!(info.of_graphics() >= SIZE as u64, "{info:?}");
        assert!(info.of_graphics() < info.footprint, "{info:?}");
        assert!(memory().is_some_and(|own| own > 1 << 20));
        drop(buffer);
    }
}
