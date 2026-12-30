//! Light or dark after the system: Windows keeps the choice of the user for
//! apps in the value `AppsUseLightTheme` under the user's personalisation key,
//! and tells the windows of a change with `WM_SETTINGCHANGE` and the text
//! "ImmersiveColorSet". What the system draws follows: the edge of a window
//! through its attribute for dark mode, and the menus through a function of the
//! themes.
//!
//! For checks, `BRACEFLY_APPEARANCE` set to `light` or `dark` fixes the
//! scheme, so that both can be seen without touching the user's settings.

use crate::size;
use std::cell::Cell;
use std::{mem, ptr};

use bracefly_core::theme::Appearance;
use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    DC_BRUSH, FillRect, GetStockObject, HBRUSH, HDC, SetDCBrushColor,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW, HIGHCONTRASTW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, PCSTR, w};

thread_local! {
    /// The appearance read last, if any.
    static CURRENT: Cell<Option<Appearance>> = const { Cell::new(None) };
    /// Whether the system draws the menus dark.
    static HAS_DARK_MENUS: Cell<bool> = const { Cell::new(false) };
}

/// The appearance that the user chose for apps, or the one a check fixes.
fn read() -> Appearance {
    match std::env::var("BRACEFLY_APPEARANCE").as_deref() {
        Ok("light") => return Appearance::Light,
        Ok("dark") => return Appearance::Dark,
        _ => {}
    }
    let mut value = 1_u32;
    let mut size = size::<u32>();
    // SAFETY: a read of a DWORD into a buffer of its size.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    // Without the value Windows shows light apps.
    if error == ERROR_SUCCESS && value == 0 {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

/// The appearance the windows show.
pub(crate) fn current() -> Appearance {
    CURRENT.with(|current| {
        current.get().unwrap_or_else(|| {
            let appearance = read();
            current.set(Some(appearance));
            appearance
        })
    })
}

/// Reads the appearance again; whether it changed.
pub(crate) fn refresh() -> bool {
    let appearance = read();
    CURRENT.with(|current| current.replace(Some(appearance)) != Some(appearance))
}

/// Lets the system draw the edge of `window` and the menus in the colours of
/// `appearance`.
pub(crate) fn style_frame_and_menus(window: HWND, appearance: Appearance) {
    // The menus are those of the whole program, and so is the scheme.
    let has_dark_menus = appearance == Appearance::Dark && !is_high_contrast();
    if HAS_DARK_MENUS.get() != has_dark_menus && prefer_dark_menus(has_dark_menus).is_some() {
        HAS_DARK_MENUS.set(has_dark_menus);
    }
    let dark = BOOL::from(appearance == Appearance::Dark);
    // SAFETY: an attribute of a window of this thread with a BOOL of its
    // size.
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size::<BOOL>(),
        );
    }
}

/// Whether Windows shows a scheme of high contrast, which has menus of its
/// own.
fn is_high_contrast() -> bool {
    let size = size::<HIGHCONTRASTW>();
    let mut scheme = HIGHCONTRASTW {
        cbSize: size,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: the structure for the answer, with its size.
    let answered = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&raw mut scheme).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    answered.is_ok() && scheme.dwFlags & HCF_HIGHCONTRASTON != HIGHCONTRASTW_FLAGS(0)
}

/// Asks Windows to draw the menus of the program dark, or as it does for a
/// program that never asked, which is light. Returns the mode that Windows had
/// for the program before, and `None` where it cannot be asked.
///
/// Microsoft does not document how to ask. `uxtheme.dll` has two functions
/// for it without a name, `SetPreferredAppMode` with the number 135 and
/// `FlushMenuThemes` with 136; Chromium calls the first and Notepad++ both. A
/// light editor does not call them unless it was dark before. With the menus
/// the file dialogs become dark where Windows itself is.
fn prefer_dark_menus(dark: bool) -> Option<i32> {
    /// The mode for dark whatever the setting of Windows says, and that of a
    /// program that did not ask.
    const FORCE_DARK: i32 = 2;
    const DEFAULT: i32 = 0;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    // SAFETY: a library of the system's own folder, which stays loaded. The
    // numbers have had these types since Windows 10 1903, and the editor is for
    // Windows 11; a test asks whether the first one still answers with the
    // mode.
    unsafe {
        let themes = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let numbered = |number| GetProcAddress(themes, PCSTR(ptr::without_provenance(number)));
        let set_mode: SetPreferredAppMode = mem::transmute(numbered(135)?);
        let flush: FlushMenuThemes = mem::transmute(numbered(136)?);
        let before = set_mode(if dark { FORCE_DARK } else { DEFAULT });
        flush();
        Some(before)
    }
}

/// Fills `window` with the background of `appearance` through `context`, for the
/// moment before its first frame, in which the system would show it white.
pub(crate) fn fill(window: HWND, context: HDC, appearance: Appearance) {
    let color = appearance.palette().frame;
    let mut client = RECT::default();
    // SAFETY: a window of this thread with a context for it, and a brush of the
    // system's, which takes the colour that the context has for it.
    unsafe {
        if GetClientRect(window, &raw mut client).is_ok() {
            let color = u32::from_le_bytes([color.r, color.g, color.b, 0]);
            SetDCBrushColor(context, COLORREF(color));
            let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
            FillRect(context, &raw const client, brush);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_high_contrast, prefer_dark_menus, style_frame_and_menus};
    use bracefly_core::theme::Appearance;
    use windows::Win32::Foundation::HWND;

    /// Nothing promises that the numbers keep their meaning, so this asks the
    /// Windows it runs on, whose first function answers with the mode that it
    /// had.
    #[test]
    fn the_menus_take_the_scheme_of_the_editor() {
        // Without a window only the menus are styled.
        let style = |appearance| style_frame_and_menus(HWND::default(), appearance);
        let dark = if is_high_contrast() { 0 } else { 2 };
        style(Appearance::Dark);
        assert_eq!(prefer_dark_menus(dark != 0), Some(dark));
        style(Appearance::Light);
        assert_eq!(prefer_dark_menus(false), Some(0));
    }
}
