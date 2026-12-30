//! The clipboard of Windows, for Cut, Copy and Paste.
//!
//! Text goes on the clipboard as `CF_UNICODETEXT`, whose lines end in CR LF
//! by the system's convention; the core hands and takes text with line
//! feeds.
//!
//! One program at a time has the clipboard open, and some that keep its
//! history open it after every change, so a call that finds it taken tries
//! again for a moment.

use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// How often a call tries to open the clipboard, and how long it waits
/// between two tries: a tenth of a second in all.
const TRIES: usize = 11;
const PAUSE: Duration = Duration::from_millis(10);

/// The clipboard while a window of this program has it open.
struct Clipboard;

impl Clipboard {
    /// Opens it for `window`, if no other program keeps it.
    fn open(window: HWND) -> Option<Self> {
        for attempt in 0..TRIES {
            if attempt > 0 {
                std::thread::sleep(PAUSE);
            }
            // SAFETY: a window of this thread; the value closes the clipboard.
            if unsafe { OpenClipboard(Some(window)) }.is_ok() {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this thread has it open.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The text on the clipboard, if it holds text and the clipboard can be
/// opened.
pub(crate) fn text(window: HWND) -> Option<String> {
    let format = u32::from(CF_UNICODETEXT.0);
    // SAFETY: the clipboard is open up to the end; the locked memory is read
    // within its size and unlocked before that.
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        let _open = Clipboard::open(window)?;
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(pointer, GlobalSize(memory) / 2);
        let length = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..length]);
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

/// Puts `text`, whose lines end in line feeds, on the clipboard with CR LF;
/// returns whether it is there.
pub(crate) fn set_text(window: HWND, text: &str) -> bool {
    let units: Vec<u16> = text
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: the new memory holds the units, and after a successful
    // SetClipboardData the system owns it, otherwise it is freed here. The
    // clipboard is open up to the end.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) else {
            return false;
        };
        let pointer = GlobalLock(memory).cast::<u16>();
        if !pointer.is_null() {
            std::ptr::copy_nonoverlapping(units.as_ptr(), pointer, units.len());
            let _ = GlobalUnlock(memory);
            // The text that is there stays until the new one can take its
            // place.
            if let Some(_open) = Clipboard::open(window)
                && EmptyClipboard().is_ok()
                && SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))).is_ok()
            {
                return true;
            }
        }
        let _ = GlobalFree(Some(memory));
        false
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::mpsc;

    use windows::Win32::System::StationsAndDesktops::{
        CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation,
        GetUserObjectInformationW, HDESK, SetProcessWindowStation, SetThreadDesktop, UOI_NAME,
    };
    use windows::core::{PCWSTR, w};

    use super::*;
    use crate::hidden::HiddenWindow;

    /// Set for the program that has a window station of its own.
    const INSIDE: &str = "BRACEFLY_TEST_STATION";

    /// Takes this program into the window station for what runs without a
    /// screen, which nobody sees and which has a clipboard of its own, and
    /// gives this thread a desktop there.
    fn new_station() -> HDESK {
        let all = 0x1000_0000;
        // SAFETY: the station and its desktop last as long as this program, and
        // this thread has no window yet.
        unsafe {
            let station = CreateWindowStationW(PCWSTR::null(), 0, all, None).expect("a station");
            SetProcessWindowStation(station).expect("the new station");
            // Never that of the user.
            let station = HANDLE(GetProcessWindowStation().expect("a station").0);
            let mut name = [0_u16; 64];
            let size = crate::size::<[u16; 64]>();
            let at = Some(name.as_mut_ptr().cast());
            GetUserObjectInformationW(station, UOI_NAME, at, size, None).expect("its name");
            let name = String::from_utf16_lossy(&name);
            assert!(name.starts_with("Service-"), "{name}");
            let flags = DESKTOP_CONTROL_FLAGS::default();
            let desktop = CreateDesktopW(w!("tests"), PCWSTR::null(), None, flags, all, None);
            let desktop = desktop.expect("a desktop");
            SetThreadDesktop(desktop).expect("the new desktop");
            desktop
        }
    }

    /// The clipboard belongs to the user, so this test runs once more as a
    /// program that has another one.
    #[test]
    fn a_text_comes_back_unless_another_program_keeps_the_clipboard() {
        if std::env::var_os(INSIDE).is_none() {
            let test =
                "clipboard::tests::a_text_comes_back_unless_another_program_keeps_the_clipboard";
            let program = std::env::current_exe().expect("this program");
            let run = Command::new(program)
                .args(["--exact", test, "--nocapture"])
                .env(INSIDE, "1")
                .output()
                .expect("it runs");
            let said = String::from_utf8_lossy(&run.stdout);
            let wrong = String::from_utf8_lossy(&run.stderr);
            assert!(run.status.success(), "{said}{wrong}");
            assert!(said.contains("1 passed"), "{said}");
            return;
        }
        let desktop = new_station();
        let window = HiddenWindow::new();
        for (given, back) in [
            ("one\ntwo\r\nthree", "one\r\ntwo\r\nthree"),
            ("\u{E4} \u{20AC} \u{1F600}", "\u{E4} \u{20AC} \u{1F600}"),
            ("", ""),
            ("last", "last"),
        ] {
            assert!(set_text(window.0, given));
            assert_eq!(text(window.0).as_deref(), Some(back));
        }
        // Another window has it open, for a moment and then for longer than
        // anybody waits.
        let desktop = desktop.0 as usize;
        let (say, hear) = mpsc::channel::<Option<Duration>>();
        let (opened, open) = mpsc::channel();
        let other = std::thread::spawn(move || {
            // SAFETY: this thread has no window yet, and the desktop is open.
            unsafe { SetThreadDesktop(HDESK(desktop as *mut _)) }.expect("the new desktop");
            let window = HiddenWindow::new();
            while let Ok(held) = hear.recv() {
                let clipboard = Clipboard::open(window.0).expect("the clipboard");
                opened.send(()).expect("somebody waits");
                match held {
                    Some(time) => std::thread::sleep(time),
                    None => assert_eq!(hear.recv(), Ok(None), "a word"),
                }
                drop(clipboard);
                opened.send(()).expect("somebody waits");
            }
        });
        let tell = |word| say.send(word).expect("the other thread");
        let wait = || open.recv().expect("the other thread");
        tell(Some(PAUSE * 3));
        wait();
        assert!(set_text(window.0, "a moment later"));
        wait();
        tell(None);
        wait();
        assert!(!set_text(window.0, "too late"));
        assert_eq!(text(window.0), None);
        tell(None);
        wait();
        // What was there stays.
        assert_eq!(text(window.0).as_deref(), Some("a moment later"));
        drop(say);
        other.join().expect("the other thread");
        // The station can live longer than this program.
        let _open = Clipboard::open(window.0).expect("the clipboard");
        // SAFETY: this thread has it open.
        unsafe { EmptyClipboard() }.expect("an empty one");
    }
}
