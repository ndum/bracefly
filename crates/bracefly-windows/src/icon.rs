//! The icons that a window hands to the system: the large one for the bar of
//! tasks and the list of Alt+Tab, the small one for the places beside a title.
//!
//! Each window has its own, in the sizes of the screen that it lies on. The
//! class of the windows knows one pair for all of them, and the system scales
//! that for a screen with another scale.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON,
    SM_CXSMICON, SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

/// The number of the icon among the resources of the program, which the
/// program's `bracefly.rc` gives it.
pub(crate) const ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

/// The icons of a window, which go with the value.
pub(crate) struct Icons(Vec<HICON>);

impl Icons {
    /// Hands `window` the icons in the sizes for its screen now. Those that it
    /// had before have to live until then. A program without the resource, such
    /// as a test, has none and shows that of the system.
    pub(crate) fn of(window: HWND) -> Self {
        let mut icons = Vec::new();
        // SAFETY: a window of this thread; each icon is made for it alone and
        // lives as long as the value.
        unsafe {
            let dpi = GetDpiForWindow(window);
            let program = GetModuleHandleW(None).ok().map(Into::into);
            for (kind, side) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
                let side = GetSystemMetricsForDpi(side, dpi);
                let image = LoadImageW(program, ICON, IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
                let Ok(image) = image else {
                    continue;
                };
                let (kind, number) = (kind as usize, image.0 as isize);
                SendMessageW(window, WM_SETICON, Some(WPARAM(kind)), Some(LPARAM(number)));
                icons.push(HICON(image.0));
            }
        }
        Self(icons)
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        for icon in &self.0 {
            // SAFETY: the window has other icons now, or is gone.
            unsafe {
                let _ = DestroyIcon(*icon);
            }
        }
    }
}
