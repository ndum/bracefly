//! The menus that the system draws: their entries with the shortcuts behind the
//! names, and the command that was chosen.

use bracefly_core::ui::{Command, Language, MenuEntry};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu,
};
use windows::core::PCWSTR;

use crate::{keyboard, wide};

/// Shows the context menu with `entries` at `at` in physical pixels of the
/// client area of `window`, with the shortcuts after the names, and returns the
/// chosen command. The names of the keys are in `language`, as those of the
/// entries are.
pub(crate) fn context_menu(
    window: HWND,
    entries: &[MenuEntry],
    (x, y): (f32, f32),
    language: Language,
) -> Option<Command> {
    // SAFETY: the menu is made, shown and destroyed on the window's thread.
    unsafe {
        let menu = popup(entries, language)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "pixel positions of a window"
        )]
        let mut point = POINT {
            x: x as i32,
            y: y as i32,
        };
        let _ = ClientToScreen(window, &raw mut point);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            None,
            window,
            None,
        );
        // The menus inside it go with it.
        let _ = DestroyMenu(menu);
        command_of(entries, chosen.0)
    }
}

/// A menu of the system with `entries`.
pub(crate) fn popup(entries: &[MenuEntry], language: Language) -> Option<HMENU> {
    // SAFETY: a new menu of this thread.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        fill_menu(menu, entries, language, &mut 0);
        Some(menu)
    }
}

/// The command of the entry with the number `number` among `entries`, as
/// [`fill_menu`] counts them; none for zero, which stands for no choice.
pub(crate) fn command_of(entries: &[MenuEntry], number: i32) -> Option<Command> {
    fn all(entries: &[MenuEntry]) -> Vec<Command> {
        let commands = entries.iter().map(|entry| match entry {
            MenuEntry::Command { command, .. } => vec![*command],
            MenuEntry::Separator => Vec::new(),
            MenuEntry::Menu(_, entries) => all(entries),
        });
        commands.flatten().collect()
    }
    let index = usize::try_from(number).ok()?.checked_sub(1)?;
    all(entries).get(index).copied()
}

/// Adds `entries` to `menu`. The commands in it are numbered from one on, those
/// of a menu inside it in its place, and `count` is the number of the last one.
///
/// # Safety
///
/// `menu` must be a menu of the calling thread.
unsafe fn fill_menu(menu: HMENU, entries: &[MenuEntry], language: Language, count: &mut usize) {
    // SAFETY: the caller guarantees that `menu` is one; the texts live through
    // the calls that copy them, and a menu that finds no place in it is
    // destroyed here.
    unsafe {
        for entry in entries {
            match entry {
                MenuEntry::Command {
                    command,
                    name,
                    is_on,
                    can_run,
                } => {
                    let text = match keyboard::label(*command, language) {
                        Some(label) => format!("{name}\t{label}"),
                        None => name.clone(),
                    };
                    let text = wide(&text);
                    *count += 1;
                    let mark = if *is_on { MF_CHECKED } else { MF_UNCHECKED };
                    let state = if *can_run { MF_ENABLED } else { MF_GRAYED };
                    let (flags, number) = (MF_STRING | mark | state, *count);
                    let _ = AppendMenuW(menu, flags, number, PCWSTR(text.as_ptr()));
                }
                MenuEntry::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                MenuEntry::Menu(name, entries) => {
                    let Ok(inner) = CreatePopupMenu() else {
                        continue;
                    };
                    fill_menu(inner, entries, language, count);
                    let text = wide(name);
                    let number = inner.0 as usize;
                    if AppendMenuW(menu, MF_POPUP, number, PCWSTR(text.as_ptr())).is_err() {
                        let _ = DestroyMenu(inner);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{command_of, popup};
    use bracefly_core::ui::{Command, Language, MenuEntry};
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyMenu, GetMenuItemCount, GetMenuItemID, GetSubMenu,
    };

    /// Menus inside of a menu count in their place, and lines do not.
    #[test]
    fn the_number_of_an_entry_leads_to_its_command() {
        let entry = |command| MenuEntry::Command {
            command,
            name: "a".to_owned(),
            is_on: false,
            can_run: true,
        };
        let entries = [
            entry(Command::Undo),
            MenuEntry::Separator,
            MenuEntry::Menu("Zoom".to_owned(), vec![entry(Command::LargerFont)]),
            entry(Command::Redo),
        ];
        for (number, expected) in [
            (0, None),
            (1, Some(Command::Undo)),
            (2, Some(Command::LargerFont)),
            (3, Some(Command::Redo)),
            (4, None),
            (-1, None),
        ] {
            assert_eq!(command_of(&entries, number), expected, "{number}");
        }
        let menu = popup(&entries, Language::English).expect("a menu");
        // SAFETY: the menu of this test.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(menu)), 4);
            assert_eq!(GetMenuItemID(menu, 0), 1);
            assert_eq!(GetMenuItemID(menu, 3), 3);
            assert_eq!(GetMenuItemID(GetSubMenu(menu, 2), 0), 2);
            DestroyMenu(menu).expect("gone");
        }
    }
}
