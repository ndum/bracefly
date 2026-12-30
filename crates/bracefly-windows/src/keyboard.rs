//! The keyboard on Windows: the shortcuts of the commands with the names that
//! the interface shows for them, and what a key means to the core and to a
//! terminal.

use bracefly_core::ui::{Command, Key, Language, Modifiers};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, GetKeyboardState, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC,
    MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F2, VK_F3, VK_F4, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F12,
    VK_HOME, VK_INSERT, VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::SC_KEYMENU;

/// The scan code of the key that has `/` on the US layout, where the shortcuts
/// with `/` are; the `/` of the number pad has it too.
const SLASH: u32 = 0x35;
/// The scan codes of the keys that have `.` and `,` on the US layout, which
/// change the size of the font.
const PERIOD: u32 = 0x34;
const COMMA: u32 = 0x33;
/// That of the key that has `\` there and stands beside Enter, which shows a
/// file on the other side of the text.
const BACKSLASH: u32 = 0x2B;
/// That of the key that has a grave accent there, left of the one, which lists the
/// branches.
const BACKQUOTE: u32 = 0x29;

/// The key of a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    /// The key with this letter or digit on the user's layout, which its
    /// virtual key code follows.
    Letter(u8),
    /// The key at a place of the keyboard, by its scan code, whatever the
    /// layout has there.
    Place(u32),
    /// A key with a name, by its virtual key code.
    Named(VIRTUAL_KEY, &'static str),
    /// A key that the core knows the command of by itself.
    Core(&'static str),
    /// A gesture of the modifier keys, as it is written.
    Gesture(&'static str),
}

use On::{Core, Gesture, Letter, Named, Place};

const UP: On = Named(VK_UP, "\u{2191}");
const DOWN: On = Named(VK_DOWN, "\u{2193}");
const LEFT: On = Named(VK_LEFT, "\u{2190}");
const RIGHT: On = Named(VK_RIGHT, "\u{2192}");

const NONE: Modifiers = held(false, false, false);
const CONTROL: Modifiers = held(true, false, false);
const CONTROL_SHIFT: Modifiers = held(true, false, true);
const CONTROL_ALT: Modifiers = held(true, true, false);
const CONTROL_ALT_SHIFT: Modifiers = held(true, true, true);
const ALT: Modifiers = held(false, true, false);
const ALT_SHIFT: Modifiers = held(false, true, true);
const SHIFT: Modifiers = held(false, false, true);

const fn held(control: bool, alt: bool, shift: bool) -> Modifiers {
    Modifiers {
        shift,
        control,
        alt,
    }
}

/// The shortcuts: the modifiers, the key and the command. Of two that a command
/// has, the first is the one that the interface shows. Quit has none; the
/// editor ends with its last window.
const SHORTCUTS: &[(Modifiers, On, Command)] = &[
    (CONTROL, Letter(b'S'), Command::Save),
    (CONTROL, Letter(b'O'), Command::Open),
    (ALT, Named(VK_INSERT, "Insert"), Command::NewFile),
    (SHIFT, Named(VK_F6, "F6"), Command::Rename),
    (NONE, Core("Delete"), Command::MoveToTrash),
    // The text.
    (CONTROL, Letter(b'Z'), Command::Undo),
    (CONTROL_SHIFT, Letter(b'Z'), Command::Redo),
    (CONTROL, Letter(b'X'), Command::Cut),
    (CONTROL, Letter(b'C'), Command::Copy),
    (CONTROL, Letter(b'V'), Command::Paste),
    (CONTROL, Letter(b'A'), Command::SelectAll),
    (CONTROL, Letter(b'D'), Command::DuplicateLine),
    (CONTROL, Letter(b'Y'), Command::DeleteLine),
    (ALT_SHIFT, UP, Command::MoveLineUp),
    (ALT_SHIFT, DOWN, Command::MoveLineDown),
    (NONE, Core("Tab"), Command::IndentLines),
    (SHIFT, Core("Tab"), Command::UnindentLines),
    (CONTROL, Named(VK_SPACE, "Space"), Command::CompleteWord),
    (CONTROL, Letter(b'P'), Command::ShowParameters),
    (CONTROL_ALT, Letter(b'L'), Command::Format),
    (CONTROL, Place(SLASH), Command::CommentLine),
    (CONTROL_SHIFT, Place(SLASH), Command::BlockComment),
    (CONTROL, Letter(b'W'), Command::ExtendSelection),
    (CONTROL_SHIFT, Letter(b'W'), Command::ShrinkSelection),
    (ALT, Letter(b'J'), Command::AddNextOccurrence),
    (ALT_SHIFT, Letter(b'J'), Command::RemoveLastOccurrence),
    (
        CONTROL_ALT_SHIFT,
        Letter(b'J'),
        Command::SelectAllOccurrences,
    ),
    (
        NONE,
        Gesture("Ctrl, Ctrl+\u{2191}"),
        Command::AddCursorAbove,
    ),
    (
        NONE,
        Gesture("Ctrl, Ctrl+\u{2193}"),
        Command::AddCursorBelow,
    ),
    // The search and its options, IntelliJ's mnemonics.
    (CONTROL, Letter(b'F'), Command::Find),
    (NONE, Named(VK_F3, "F3"), Command::FindNext),
    (SHIFT, Named(VK_F3, "F3"), Command::FindPrevious),
    (ALT, Letter(b'C'), Command::ToggleMatchCase),
    (ALT, Letter(b'W'), Command::ToggleWholeWords),
    (ALT, Letter(b'X'), Command::ToggleRegex),
    // The key that works on every layout; Ctrl+Alt+E does so too where it types
    // no character.
    (ALT, Letter(b'S'), Command::ToggleInSelection),
    (CONTROL_ALT, Letter(b'E'), Command::ToggleInSelection),
    (CONTROL, Letter(b'R'), Command::Replace),
    (ALT, Letter(b'P'), Command::ReplaceMatch),
    (ALT, Letter(b'A'), Command::ReplaceAll),
    (ALT, Letter(b'L'), Command::ExcludeMatch),
    (ALT, Letter(b'E'), Command::TogglePreserveCase),
    (CONTROL_SHIFT, Letter(b'F'), Command::FindInFolder),
    (CONTROL_SHIFT, Letter(b'R'), Command::ReplaceInFolder),
    (CONTROL_ALT, DOWN, Command::NextResult),
    (CONTROL_ALT, UP, Command::PreviousResult),
    // The boxes.
    (NONE, Gesture("Shift, Shift"), Command::SearchEverywhere),
    (CONTROL_SHIFT, Letter(b'A'), Command::CommandPalette),
    (CONTROL_SHIFT, Letter(b'N'), Command::QuickOpen),
    (CONTROL, Letter(b'E'), Command::RecentFiles),
    (CONTROL, Letter(b'G'), Command::GoToLine),
    (CONTROL, Named(VK_F12, "F12"), Command::Outline),
    (CONTROL_ALT, LEFT, Command::Back),
    (CONTROL_ALT, RIGHT, Command::Forward),
    // What runs and is debugged. The system knows Shift+F10 as the key of the
    // context menu, which has a key of its own.
    (SHIFT, Named(VK_F10, "F10"), Command::Run),
    (SHIFT, Named(VK_F9, "F9"), Command::Debug),
    (CONTROL, Named(VK_F2, "F2"), Command::Stop),
    (NONE, Named(VK_F9, "F9"), Command::Resume),
    (NONE, Named(VK_F8, "F8"), Command::StepOver),
    (NONE, Named(VK_F7, "F7"), Command::StepInto),
    (SHIFT, Named(VK_F8, "F8"), Command::StepOut),
    // The core turns F7 into this on the page where two states of a file stand
    // beside each other.
    (NONE, Named(VK_F7, "F7"), Command::NextDifference),
    (SHIFT, Named(VK_F7, "F7"), Command::PreviousDifference),
    (CONTROL, Named(VK_F8, "F8"), Command::ToggleBreakpoint),
    // What differs from the last commit.
    (CONTROL_ALT_SHIFT, DOWN, Command::NextChange),
    (CONTROL_ALT_SHIFT, UP, Command::PreviousChange),
    (CONTROL_ALT, Letter(b'Z'), Command::RevertChange),
    (CONTROL, Letter(b'K'), Command::Commit),
    (CONTROL_ALT, Letter(b'K'), Command::CommitAndPush),
    (CONTROL_SHIFT, Letter(b'K'), Command::Push),
    (CONTROL, Letter(b'T'), Command::Pull),
    (CONTROL_SHIFT, Place(BACKQUOTE), Command::Branches),
    (CONTROL_ALT, Letter(b'N'), Command::NewBranch),
    (ALT, Letter(b'0'), Command::ToggleChanges),
    // The window.
    (ALT, Letter(b'1'), Command::ToggleFileTree),
    (ALT, Letter(b'5'), Command::ToggleDebugger),
    (ALT, Named(VK_F12, "F12"), Command::ToggleTerminal),
    (CONTROL, Named(VK_F4, "F4"), Command::CloseTab),
    (CONTROL_SHIFT, Named(VK_F4, "F4"), Command::CloseAllTabs),
    (CONTROL_SHIFT, Letter(b'T'), Command::ReopenClosedTab),
    (ALT, RIGHT, Command::NextTab),
    (ALT, LEFT, Command::PreviousTab),
    (CONTROL, Named(VK_TAB, "Tab"), Command::SwitchTab),
    (CONTROL_SHIFT, Named(VK_TAB, "Tab"), Command::SwitchTabBack),
    (CONTROL, Place(BACKSLASH), Command::OpenBeside),
    // In a terminal it is the key for the clipboard, by `raw_shortcut`.
    (CONTROL_SHIFT, Letter(b'V'), Command::SwitchPreview),
    (NONE, Named(VK_F6, "F6"), Command::OtherSide),
    (ALT_SHIFT, Place(PERIOD), Command::LargerFont),
    (ALT_SHIFT, Place(COMMA), Command::SmallerFont),
    (CONTROL_ALT, Letter(b'S'), Command::Settings),
];

/// The command of the shortcut with the key `code` at the place `scan`. Control
/// with Alt is AltGr on many layouts, such as the Swiss German one, so the
/// caller makes sure that such a key types no character before it counts as a
/// shortcut.
pub(crate) fn shortcut(code: VIRTUAL_KEY, scan: u32, modifiers: Modifiers) -> Option<Command> {
    // The place of a key counts before what the layout has there.
    let of = |is_it: fn(On, VIRTUAL_KEY, u32) -> bool| {
        let mut held = SHORTCUTS.iter().filter(|(keys, ..)| *keys == modifiers);
        held.find(|(_, on, _)| is_it(*on, code, scan))
            .map(|(.., command)| *command)
    };
    of(|on, _, scan| on == Place(scan)).or_else(|| {
        of(|on, code, _| match on {
            Letter(letter) => u16::from(letter) == code.0,
            Named(key, _) => key == code,
            Place(_) | Core(_) | Gesture(_) => false,
        })
    })
}

/// The shortcut of `command` as the interface shows it in `language`: the
/// arrows as they stand on the keys, and in German the names of a German
/// keyboard. A Swiss one has the English names.
pub(crate) fn label(command: Command, language: Language) -> Option<String> {
    let (modifiers, on, _) = SHORTCUTS.iter().find(|(.., known)| *known == command)?;
    let mut label = names_of(*modifiers);
    match *on {
        Letter(letter) => label.push(char::from(letter)),
        Place(scan) => label.push(key_label(scan)),
        Named(_, name) | Core(name) | Gesture(name) => label.push_str(name),
    }
    Some(in_language(label, language))
}

/// The keys of `label` as those of a keyboard for `language` are called.
fn in_language(mut label: String, language: Language) -> String {
    if language != Language::English {
        label = label.replace("Space", "Leertaste");
    }
    if language == Language::German {
        for (english, german) in [
            ("Ctrl", "Strg"),
            ("Shift", "Umschalt"),
            ("Insert", "Einfg"),
            ("Delete", "Entf"),
            ("Backspace", "Rücktaste"),
            ("Enter", "Eingabe"),
            ("Home", "Pos1"),
            ("End", "Ende"),
            ("Page Up", "Bild auf"),
            ("Page Down", "Bild ab"),
        ] {
            label = label.replace(english, german);
        }
    }
    label
}

/// The key `code`, pressed with `modifiers`, as [`label`] writes a shortcut. `None` for
/// what is none: a modifier key, Escape alone, which ends the search for one, and what
/// closes the window or opens its menu.
pub(crate) fn pressed(
    code: VIRTUAL_KEY,
    modifiers: Modifiers,
    language: Language,
) -> Option<String> {
    let name = match code {
        VK_ESCAPE if modifiers == NONE => return None,
        VK_F4 | VK_SPACE if modifiers == ALT => return None,
        VK_ESCAPE => "Esc",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_BACK => "Backspace",
        VK_SPACE => "Space",
        VK_INSERT => "Insert",
        VK_DELETE => "Delete",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "Page Up",
        VK_NEXT => "Page Down",
        VK_UP => "\u{2191}",
        VK_DOWN => "\u{2193}",
        VK_LEFT => "\u{2190}",
        VK_RIGHT => "\u{2192}",
        _ => "",
    };
    let sign = || typed_by(u32::from(code.0));
    let key = match code.0 {
        _ if !name.is_empty() => name.to_owned(),
        // A digit is called so even where the key types another sign.
        number @ (0x30..=0x39 | 0x41..=0x5A) => char::from(u8::try_from(number).ok()?).into(),
        // From VK_NUMPAD0 to VK_DIVIDE, which are the keys of no letter.
        0x60..=0x6F => format!("Num {}", sign()?),
        number @ 0x70..=0x87 => format!("F{}", number - 0x6F),
        _ => sign()?.to_string(),
    };
    Some(in_language(names_of(modifiers) + &key, language))
}

/// The names of `modifiers`, each with the plus behind it.
fn names_of(modifiers: Modifiers) -> String {
    let all = [
        (modifiers.control, "Ctrl+"),
        (modifiers.alt, "Alt+"),
        (modifiers.shift, "Shift+"),
    ];
    let held = all.into_iter().filter(|(is_held, _)| *is_held);
    held.map(|(_, name)| name).collect()
}

/// The label of the key with the scan code `scan` on the user's layout: the
/// character it types, for [`SLASH`] `/` on the US layout and `-` on the
/// Swiss German one. A key that types none has its label on the US layout.
fn key_label(scan: u32) -> char {
    // SAFETY: reading the keyboard layout of this thread.
    let key = unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(GetKeyboardLayout(0))) };
    typed_by(key).unwrap_or(match scan {
        PERIOD => '.',
        COMMA => ',',
        BACKSLASH => '\\',
        _ => '/',
    })
}

/// What the key with the virtual key code `key` types by itself on the user's layout,
/// a letter as its capital.
fn typed_by(key: u32) -> Option<char> {
    // SAFETY: reading the keyboard layout of this thread.
    let typed = unsafe { MapVirtualKeyExW(key, MAPVK_VK_TO_CHAR, Some(GetKeyboardLayout(0))) };
    // The highest bit is set for a dead key.
    let typed = char::from_u32(typed & 0xFFFF).filter(|typed| !typed.is_control())?;
    let mut capitals = typed.to_uppercase();
    match (capitals.next(), capitals.next()) {
        (Some(capital), None) => Some(capital),
        // Its capital is written with two.
        _ => Some(typed),
    }
}

/// The modifier keys held now.
pub(crate) fn modifiers() -> Modifiers {
    held(is_down(VK_CONTROL), is_down(VK_MENU), is_down(VK_SHIFT))
}

/// Whether `key` was down when the message in hand was sent.
pub(crate) fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: reading the key state of this thread.
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

/// The scan code in the `lparam` of a key message.
pub(crate) fn scan_code(lparam: LPARAM) -> u32 {
    let [_, _, scan, ..] = lparam.0.to_le_bytes();
    u32::from(scan)
}

/// Whether the key `code` of the key message with `lparam` gives a character
/// with the modifiers held now, as a key with AltGr does on many layouts. The
/// keyboard state of the thread stays as it is.
pub(crate) fn types_character(code: VIRTUAL_KEY, lparam: LPARAM) -> bool {
    let mut keys = [0_u8; 256];
    let mut text = [0_u16; 8];
    // SAFETY: reading the keyboard state and layout of this thread; flag 4
    // keeps ToUnicodeEx from changing the state of dead keys.
    unsafe {
        if GetKeyboardState(&mut keys).is_err() {
            return false;
        }
        ToUnicodeEx(
            u32::from(code.0),
            scan_code(lparam),
            &keys,
            &mut text,
            4,
            Some(GetKeyboardLayout(0)),
        ) != 0
    }
}

/// Forgets the dead key that was pressed last, so that the next letter gets no accent.
/// Windows keeps it from the moment on when its message is translated.
pub(crate) fn forget_dead_key() {
    let mut text = [0_u16; 8];
    let space = u32::from(VK_SPACE.0);
    // SAFETY: a space behind a dead key types the accent by itself, here into `text`; the
    // rest reads the keyboard layout of this thread.
    unsafe {
        let layout = Some(GetKeyboardLayout(0));
        let scan = MapVirtualKeyExW(space, MAPVK_VK_TO_VSC, layout);
        ToUnicodeEx(space, scan, &[0; 256], &mut text, 0, layout);
    }
}

/// The key the editor handles for virtual key `code`, if any. Tab with Control
/// switches tabs.
pub(crate) fn key(code: VIRTUAL_KEY, modifiers: Modifiers) -> Option<Key> {
    Some(match code {
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_RETURN => Key::Enter,
        VK_TAB if !modifiers.control => Key::Tab,
        VK_ESCAPE => Key::Escape,
        _ => return None,
    })
}

/// A shortcut that only a terminal has: with Shift the keys for the clipboard
/// are for no program, and W closes it as in the terminal of the system.
pub(crate) fn raw_shortcut(code: VIRTUAL_KEY, modifiers: Modifiers) -> Option<Command> {
    match u8::try_from(code.0).ok()? {
        _ if modifiers != CONTROL_SHIFT => None,
        b'C' => Some(Command::Copy),
        b'V' => Some(Command::Paste),
        b'W' => Some(Command::CloseTerminal),
        _ => None,
    }
}

/// What a key means that nothing but a terminal knows; `None` for one that
/// comes as a character, and for Alt+F4, which closes the window.
pub(crate) fn raw_key(code: VIRTUAL_KEY, modifiers: Modifiers) -> Option<Key> {
    let key = match code {
        VK_INSERT => Key::Insert,
        VK_F4 if modifiers.alt => return None,
        VIRTUAL_KEY(number @ 0x70..=0x87) => Key::Function(u8::try_from(number - 0x6F).ok()?),
        _ => return None,
    };
    Some(key)
}

/// Whether something came while Alt was down. The system opens its menu when
/// Alt goes up alone, and the menu then takes the next key. A key that the
/// window took for itself, such as that of a shortcut, it knows only when that
/// key goes up before Alt, so without this the menu came whenever Alt was the
/// first to go up.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AltKey {
    is_used: bool,
}

impl AltKey {
    /// The key `code` went down while Alt was down or not, as `alt` says;
    /// `repeat` when it was down already.
    pub(crate) fn press(&mut self, code: VIRTUAL_KEY, alt: bool, repeat: bool) {
        if code != VK_MENU {
            self.is_used = alt;
        } else if !repeat {
            self.is_used = false;
        }
    }

    /// A button of the mouse went down.
    pub(crate) fn press_button(&mut self) {
        self.is_used = modifiers().alt;
    }

    /// The wheel turned.
    pub(crate) fn turn_wheel(&mut self) {
        self.is_used |= modifiers().alt;
    }

    /// Whether the system command of `wparam` and `lparam` asks for the menu
    /// though Alt was not pressed alone.
    pub(crate) fn stops(self, wparam: WPARAM, lparam: LPARAM) -> bool {
        self.is_used && asks_for_menu(wparam, lparam)
    }
}

/// Whether the system command of `wparam` and `lparam` asks for the menu
/// without a letter: Alt alone, or F10. One asked for by a letter, as with
/// Alt+Space, has the letter in `lparam`.
pub(crate) fn asks_for_menu(wparam: WPARAM, lparam: LPARAM) -> bool {
    // The system uses the lowest four bits for itself.
    wparam.0 & 0xFFF0 == SC_KEYMENU as usize && lparam.0 == 0
}

#[cfg(test)]
mod tests;
