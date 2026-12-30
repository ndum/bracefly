//! What Windows says of the computer and of this program at the moment, for the
//! section About of the settings.

use crate::size;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use bracefly_core::system_error::SystemError;
use bracefly_core::ui::Facts;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, FILETIME, HWND};
use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILCreateFromPathW, ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SHELLEXECUTEINFOW,
    ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::wide;
use crate::window::quiet;

/// How long it took from the start of this process to its first frame.
static FIRST_FRAME: OnceLock<Option<Duration>> = OnceLock::new();

/// What the card calls itself that draws now.
static CARD: Mutex<String> = Mutex::new(String::new());

/// Notes that a frame shows, of which only the first one counts.
pub(crate) fn frame_shows() {
    FIRST_FRAME.get_or_init(since_start);
}

/// Notes the card that a new device draws with, unless Windows does it itself.
pub(crate) fn draws_with(card: &DXGI_ADAPTER_DESC1, is_software: bool) {
    let name = &card.Description;
    let end = name.iter().position(|unit| *unit == 0);
    let name = String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]);
    let name = if is_software {
        "WARP".to_owned()
    } else {
        name.trim().to_owned()
    };
    *CARD.lock().unwrap_or_else(PoisonError::into_inner) = name;
}

/// How long ago this process began.
fn since_start() -> Option<Duration> {
    let [mut begun, mut ended, mut system, mut own] = [FILETIME::default(); 4];
    // SAFETY: the handle names this process, and the results outlive the calls.
    let now = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut begun,
            &raw mut ended,
            &raw mut system,
            &raw mut own,
        )
        .ok()?;
        GetSystemTimePreciseAsFileTime()
    };
    let steps =
        |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    // Both count in steps of 100 nanoseconds.
    let passed = steps(now).checked_sub(steps(begun))?;
    Some(Duration::from_nanos(passed.saturating_mul(100)))
}

/// How many bytes of memory this program has.
fn memory() -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = u32::try_from(size_of_val(&counters)).ok()?;
    // SAFETY: the handle names this process, and the counters have that size.
    let is_told =
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, size).as_bool() };
    let bytes = u64::try_from(counters.WorkingSetSize).ok();
    bytes.filter(|_| is_told)
}

/// The size of the screen that `window` is on, in its pixels.
fn screen(window: HWND) -> Option<(u32, u32)> {
    let mut information = MONITORINFO {
        cbSize: size::<MONITORINFO>(),
        ..MONITORINFO::default()
    };
    // SAFETY: a query about a window of this thread; the result outlives the call.
    let is_told = unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &raw mut information).as_bool()
    };
    let area = information.rcMonitor;
    let length = |from: i32, to: i32| u32::try_from(to - from).ok();
    let size = length(area.left, area.right).zip(length(area.top, area.bottom));
    size.filter(|_| is_told)
}

/// All of it for the program in `window`.
pub(crate) fn of(window: HWND) -> Facts {
    let card = CARD.lock().unwrap_or_else(PoisonError::into_inner);
    let card = card.clone();
    Facts {
        graphics: format!("Direct3D 11, {card}"),
        screen: screen(window),
        memory: memory(),
        first_frame: FIRST_FRAME.get().copied().flatten(),
        running: since_start(),
    }
}

/// What a path means to the Explorer.
struct Item(*mut ITEMIDLIST);

impl Item {
    fn of(path: &Path) -> Result<Self, SystemError> {
        // SAFETY: the text ends in a zero and outlives the call; what comes back belongs
        // to the one who asked.
        let item = unsafe { ILCreateFromPathW(PCWSTR(wide(path).as_ptr())) };
        if item.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self(item))
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: it came from the call above, and nobody else has it.
        unsafe { ILFree(Some(self.0)) };
    }
}

/// Shows `folder` in the Explorer, or in what the user has in its place. It goes by the
/// item and not by the name: for that of the folder `docs`, Windows would start a
/// `docs.exe` beside it.
///
/// # Errors
///
/// If Windows does not show it.
pub(crate) fn show_folder(window: HWND, folder: &Path) -> Result<(), SystemError> {
    // Nobody would see it in a check.
    if quiet() {
        bracefly_core::report!("folder: {}", folder.display());
        return Ok(());
    }
    let item = Item::of(folder)?;
    let mut order = SHELLEXECUTEINFOW {
        cbSize: size::<SHELLEXECUTEINFOW>(),
        fMask: SEE_MASK_IDLIST | SEE_MASK_FLAG_NO_UI,
        hwnd: window,
        lpVerb: w!("open"),
        lpIDList: item.0.cast(),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: the order says its size, and everything in it outlives the call.
    unsafe { ShellExecuteExW(&raw mut order) }.map_err(|error| std::io::Error::from(error).into())
}

/// Opens `address`, which the core has looked at, in the browser or in the program for
/// mails.
///
/// # Errors
///
/// If Windows does not open it.
pub(crate) fn open_address(window: HWND, address: &str) -> Result<(), SystemError> {
    if quiet() {
        bracefly_core::report!("address: {address}");
        return Ok(());
    }
    let address = wide(Path::new(address));
    // SAFETY: the texts end in zeros and outlive the call.
    let answer = unsafe {
        ShellExecuteW(
            Some(window),
            w!("open"),
            PCWSTR(address.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // A number up to 32 is that of an error.
    match answer.0 as usize {
        0 => Err(std::io::Error::last_os_error().into()),
        code @ 1..=32 => {
            let code = i32::try_from(code).unwrap_or(ERROR_FILE_NOT_FOUND.0.cast_signed());
            Err(std::io::Error::from_raw_os_error(code).into())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Item, frame_shows, memory, of, since_start};
    use std::path::PathBuf;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::SHGetPathFromIDListW;

    /// The programs beside a folder that Windows tries for its name are not meant.
    #[test]
    fn a_folder_is_meant_and_no_program_beside_it() {
        let name = format!("bracefly-item-{}", std::process::id());
        let place = std::env::temp_dir().join(name);
        std::fs::create_dir_all(place.join("docs")).expect("a folder");
        for ending in ["exe", "bat", "cmd", "lnk", "com"] {
            std::fs::write(place.join(format!("docs.{ending}")), "").expect("a file");
        }
        let item = Item::of(&place.join("docs"));
        let none = Item::of(&place.join("none"));
        let shows = place.join("docs").is_dir();
        std::fs::remove_dir_all(&place).expect("a folder of this test");
        let item = item.expect("an item");
        let mut path = [0; 260];
        // SAFETY: the item is whole, and the text has the length that the call wants.
        assert!(unsafe { SHGetPathFromIDListW(item.0, &mut path) }.as_bool());
        let end = path.iter().position(|own| *own == 0).expect("an end");
        let path = PathBuf::from(String::from_utf16_lossy(&path[..end]));
        assert_eq!(path.file_name(), Some("docs".as_ref()));
        assert!(shows && none.is_err());
    }

    #[test]
    fn windows_tells_how_the_program_does() {
        let first = since_start().expect("a time");
        assert!(first < Duration::from_secs(600), "{first:?}");
        std::thread::sleep(Duration::from_millis(2));
        assert!(since_start().expect("a time") > first);
        let bytes = memory().expect("a number");
        assert!((1 << 20..1 << 34).contains(&bytes), "{bytes}");
        // Of the frames only the first one counts.
        frame_shows();
        let shown = of(HWND::default()).first_frame.expect("a time");
        std::thread::sleep(Duration::from_millis(2));
        frame_shows();
        let facts = of(HWND::default());
        assert_eq!(facts.first_frame, Some(shown));
        assert!(facts.running.expect("a time") > shown);
        assert!(facts.graphics.starts_with("Direct3D 11, "));
    }
}
