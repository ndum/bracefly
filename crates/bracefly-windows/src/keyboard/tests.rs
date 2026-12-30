use super::{
    ALT, ALT_SHIFT, AltKey, CONTROL, CONTROL_ALT, CONTROL_ALT_SHIFT, CONTROL_SHIFT, NONE, SHIFT,
    SHORTCUTS, forget_dead_key, key, key_label, label, pressed, raw_key, raw_shortcut, shortcut,
};
use bracefly_core::commands::PALETTE;
use bracefly_core::ui::{Command, Key, Language, Modifiers};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW,
    ToUnicodeEx, VIRTUAL_KEY, VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F2, VK_F3, VK_F4, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F12, VK_F24, VK_HOME,
    VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_NUMPAD7, VK_OEM_1, VK_OEM_2, VK_OEM_COMMA,
    VK_OEM_MINUS, VK_OEM_PERIOD, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_KEYMENU};

/// The shortcuts as the interface shows them in English, for the commands whose keys
/// do not depend on the layout.
const DECIDED: &[(Command, &str)] = &[
    (Command::Save, "Ctrl+S"),
    (Command::SelectAll, "Ctrl+A"),
    (Command::Undo, "Ctrl+Z"),
    (Command::Redo, "Ctrl+Shift+Z"),
    (Command::Cut, "Ctrl+X"),
    (Command::Copy, "Ctrl+C"),
    (Command::Paste, "Ctrl+V"),
    (Command::DuplicateLine, "Ctrl+D"),
    (Command::DeleteLine, "Ctrl+Y"),
    (Command::MoveLineUp, "Alt+Shift+↑"),
    (Command::MoveLineDown, "Alt+Shift+↓"),
    (Command::IndentLines, "Tab"),
    (Command::UnindentLines, "Shift+Tab"),
    (Command::AddNextOccurrence, "Alt+J"),
    (Command::RemoveLastOccurrence, "Alt+Shift+J"),
    (Command::SelectAllOccurrences, "Ctrl+Alt+Shift+J"),
    (Command::AddCursorAbove, "Ctrl, Ctrl+↑"),
    (Command::AddCursorBelow, "Ctrl, Ctrl+↓"),
    (Command::CommandPalette, "Ctrl+Shift+A"),
    (Command::Open, "Ctrl+O"),
    (Command::ToggleFileTree, "Alt+1"),
    (Command::QuickOpen, "Ctrl+Shift+N"),
    (Command::RecentFiles, "Ctrl+E"),
    (Command::SearchEverywhere, "Shift, Shift"),
    (Command::GoToLine, "Ctrl+G"),
    (Command::Outline, "Ctrl+F12"),
    (Command::CompleteWord, "Ctrl+Space"),
    (Command::ShowParameters, "Ctrl+P"),
    (Command::Format, "Ctrl+Alt+L"),
    (Command::Back, "Ctrl+Alt+←"),
    (Command::Forward, "Ctrl+Alt+→"),
    (Command::NewFile, "Alt+Insert"),
    (Command::Rename, "Shift+F6"),
    (Command::MoveToTrash, "Delete"),
    (Command::CloseTab, "Ctrl+F4"),
    (Command::CloseAllTabs, "Ctrl+Shift+F4"),
    (Command::ReopenClosedTab, "Ctrl+Shift+T"),
    (Command::NextTab, "Alt+→"),
    (Command::PreviousTab, "Alt+←"),
    (Command::SwitchTab, "Ctrl+Tab"),
    (Command::SwitchTabBack, "Ctrl+Shift+Tab"),
    (Command::OtherSide, "F6"),
    (Command::ExtendSelection, "Ctrl+W"),
    (Command::ShrinkSelection, "Ctrl+Shift+W"),
    (Command::Find, "Ctrl+F"),
    (Command::FindNext, "F3"),
    (Command::FindPrevious, "Shift+F3"),
    (Command::ToggleMatchCase, "Alt+C"),
    (Command::ToggleWholeWords, "Alt+W"),
    (Command::ToggleRegex, "Alt+X"),
    (Command::ToggleInSelection, "Alt+S"),
    (Command::Replace, "Ctrl+R"),
    (Command::ReplaceMatch, "Alt+P"),
    (Command::ReplaceAll, "Alt+A"),
    (Command::ExcludeMatch, "Alt+L"),
    (Command::TogglePreserveCase, "Alt+E"),
    (Command::FindInFolder, "Ctrl+Shift+F"),
    (Command::ReplaceInFolder, "Ctrl+Shift+R"),
    (Command::SwitchPreview, "Ctrl+Shift+V"),
    (Command::NextResult, "Ctrl+Alt+↓"),
    (Command::PreviousResult, "Ctrl+Alt+↑"),
    (Command::Settings, "Ctrl+Alt+S"),
    (Command::ToggleTerminal, "Alt+F12"),
    (Command::Run, "Shift+F10"),
    (Command::Debug, "Shift+F9"),
    (Command::Stop, "Ctrl+F2"),
    (Command::Resume, "F9"),
    (Command::StepOver, "F8"),
    (Command::StepInto, "F7"),
    (Command::NextDifference, "F7"),
    (Command::PreviousDifference, "Shift+F7"),
    (Command::StepOut, "Shift+F8"),
    (Command::ToggleBreakpoint, "Ctrl+F8"),
    (Command::ToggleDebugger, "Alt+5"),
    (Command::ToggleChanges, "Alt+0"),
    (Command::Commit, "Ctrl+K"),
    (Command::CommitAndPush, "Ctrl+Alt+K"),
    (Command::Push, "Ctrl+Shift+K"),
    (Command::Pull, "Ctrl+T"),
    (Command::NewBranch, "Ctrl+Alt+N"),
    (Command::NextChange, "Ctrl+Alt+Shift+↓"),
    (Command::PreviousChange, "Ctrl+Alt+Shift+↑"),
    (Command::RevertChange, "Ctrl+Alt+Z"),
];

/// The commands on the keys with `/`, `.`, `,`, `\` and the backquote on the US layout.
const BY_PLACE: [(Command, &str, Modifiers, u32); 6] = [
    (Command::CommentLine, "Ctrl+", CONTROL, 0x35),
    (Command::BlockComment, "Ctrl+Shift+", CONTROL_SHIFT, 0x35),
    (Command::LargerFont, "Alt+Shift+", ALT_SHIFT, 0x34),
    (Command::SmallerFont, "Alt+Shift+", ALT_SHIFT, 0x33),
    (Command::OpenBeside, "Ctrl+", CONTROL, 0x2B),
    (Command::Branches, "Ctrl+Shift+", CONTROL_SHIFT, 0x29),
];

const fn letter(letter: u8) -> VIRTUAL_KEY {
    VIRTUAL_KEY(letter as u16)
}

/// The key and the modifiers that `label` names.
fn read(label: &str) -> (VIRTUAL_KEY, Modifiers) {
    let mut modifiers = NONE;
    let mut parts: Vec<&str> = label.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        match part {
            "Ctrl" => modifiers.control = true,
            "Alt" => modifiers.alt = true,
            "Shift" => modifiers.shift = true,
            _ => panic!("{label}: the modifier {part}"),
        }
    }
    let code = match last {
        "↑" => VK_UP,
        "↓" => VK_DOWN,
        "←" => VK_LEFT,
        "→" => VK_RIGHT,
        "Insert" => VK_INSERT,
        "Delete" => VK_DELETE,
        "Tab" => VK_TAB,
        "Space" => VK_SPACE,
        "F2" => VK_F2,
        "F3" => VK_F3,
        "F4" => VK_F4,
        "F6" => VK_F6,
        "F7" => VK_F7,
        "F8" => VK_F8,
        "F9" => VK_F9,
        "F10" => VK_F10,
        "F12" => VK_F12,
        _ => {
            assert_eq!(last.len(), 1, "{label}: the key {last}");
            letter(last.as_bytes()[0])
        }
    };
    (code, modifiers)
}

#[test]
fn every_command_has_the_shortcut_that_was_decided_and_shows_it() {
    for &(command, shown) in DECIDED {
        assert_eq!(label(command, Language::English).as_deref(), Some(shown));
        // A key pressed twice is a gesture, which the window counts.
        if shown.contains(", ") {
            continue;
        }
        let (code, modifiers) = read(shown);
        match shortcut(code, 0, modifiers) {
            // The core tells these two apart by the tab that has the keys.
            Some(Command::StepInto) if command == Command::NextDifference => {}
            Some(found) => assert_eq!(found, command, "{shown}"),
            // The core runs these from the key itself.
            None => assert!(
                matches!(
                    (command, key(code, modifiers)),
                    (
                        Command::IndentLines | Command::UnindentLines,
                        Some(Key::Tab)
                    ) | (Command::MoveToTrash, Some(Key::Delete))
                ),
                "{shown} runs nothing"
            ),
        }
    }
    // The other commands have none.
    for entry in PALETTE {
        let has_one = DECIDED.iter().any(|(command, _)| *command == entry.command)
            || BY_PLACE
                .iter()
                .any(|(command, ..)| *command == entry.command);
        let shown = label(entry.command, Language::English);
        assert_eq!(shown.is_some(), has_one, "{:?}", entry.command);
    }
    // What the table has more than the lists above is the second key of In
    // Selection.
    assert_eq!(SHORTCUTS.len(), DECIDED.len() + BY_PLACE.len() + 1);
    assert_eq!(
        shortcut(letter(b'E'), 0x12, CONTROL_ALT),
        Some(Command::ToggleInSelection)
    );
}

#[test]
fn a_shortcut_on_a_punctuation_character_follows_the_place_of_the_key() {
    for (command, held, modifiers, scan) in BY_PLACE {
        let shown = format!("{held}{}", key_label(scan));
        assert_eq!(label(command, Language::English), Some(shown));
        assert!(!key_label(scan).is_control());
        // Its place decides, whatever the layout has there. The key with `/` on
        // the US layout is `-` on the Swiss German one.
        for code in [
            VK_OEM_PERIOD,
            VK_OEM_COMMA,
            VK_OEM_1,
            VK_OEM_2,
            VK_OEM_MINUS,
        ] {
            assert_eq!(shortcut(code, scan, modifiers), Some(command));
        }
    }
    // Another key with the same virtual key is none of them.
    assert_eq!(shortcut(VK_OEM_2, 0x0C, CONTROL), None);
    assert_eq!(shortcut(VK_OEM_PERIOD, 0x34, CONTROL_SHIFT), None);
}

#[test]
fn no_key_has_two_commands_and_other_keys_have_none() {
    for (index, (modifiers, on, command)) in SHORTCUTS.iter().enumerate() {
        // The core makes it of the one that the key has.
        if *command == Command::NextDifference {
            continue;
        }
        let is_same =
            |(held, other, _): &(Modifiers, super::On, Command)| held == modifiers && other == on;
        let first = SHORTCUTS.iter().position(is_same);
        assert_eq!(first, Some(index), "{on:?}");
    }
    // Alt+Down stays a key, which a field opens its history with.
    assert_eq!(shortcut(VK_DOWN, 0x50, ALT), None);
    assert_eq!(key(VK_DOWN, ALT), Some(Key::Down));
    assert_eq!(shortcut(letter(b'F'), 0x21, NONE), None);
    assert_eq!(shortcut(VK_F4, 0x3E, NONE), None);
    assert_eq!(
        shortcut(letter(b'J'), 0x24, CONTROL_ALT_SHIFT),
        Some(Command::SelectAllOccurrences)
    );
    assert_eq!(shortcut(letter(b'F'), 0x21, SHIFT), None);
}

#[test]
fn the_keys_have_the_names_of_the_keyboard() {
    let shown = |command: Command| {
        [Language::English, Language::German, Language::SwissGerman]
            .map(|language| label(command, language).unwrap_or_default())
    };
    for (command, expected) in [
        (
            Command::AddCursorAbove,
            ["Ctrl, Ctrl+↑", "Strg, Strg+↑", "Ctrl, Ctrl+↑"],
        ),
        (
            Command::MoveLineDown,
            ["Alt+Shift+↓", "Alt+Umschalt+↓", "Alt+Shift+↓"],
        ),
        (Command::NextTab, ["Alt+→"; 3]),
        (Command::NewFile, ["Alt+Insert", "Alt+Einfg", "Alt+Insert"]),
        (Command::MoveToTrash, ["Delete", "Entf", "Delete"]),
        (
            Command::SearchEverywhere,
            ["Shift, Shift", "Umschalt, Umschalt", "Shift, Shift"],
        ),
        (
            Command::CompleteWord,
            ["Ctrl+Space", "Strg+Leertaste", "Ctrl+Leertaste"],
        ),
        (Command::FindNext, ["F3"; 3]),
    ] {
        assert_eq!(shown(command), expected);
    }
    // No other key of a shortcut has another name in German.
    for entry in PALETTE {
        let label = label(entry.command, Language::German).unwrap_or_default();
        let words = label.split(['+', ',', ' ']).filter(|word| word.len() > 3);
        for word in words {
            let known = ["Strg", "Umschalt", "Einfg", "Entf", "Leertaste"];
            assert!(known.contains(&word), "{label}");
        }
    }
}

#[test]
fn pressed_keys_are_written_as_the_labels_are() {
    let languages = [Language::English, Language::German, Language::SwissGerman];
    for &(command, shown) in DECIDED {
        if shown.contains(", ") {
            continue;
        }
        let (code, modifiers) = read(shown);
        for language in languages {
            let keys = pressed(code, modifiers, language);
            assert_eq!(keys, label(command, language), "{shown}");
        }
    }
    for (command, _, modifiers, scan) in BY_PLACE {
        // SAFETY: reading the keyboard layout of this thread.
        let code =
            unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(GetKeyboardLayout(0))) };
        let code = VIRTUAL_KEY(u16::try_from(code).expect("a virtual key code"));
        for language in languages {
            let keys = pressed(code, modifiers, language);
            assert_eq!(keys, label(command, language), "{command:?}");
        }
    }
    // Keys that no command has.
    for (code, modifiers, expected) in [
        (VK_HOME, CONTROL, ["Ctrl+Home", "Strg+Pos1", "Ctrl+Home"]),
        (VK_END, SHIFT, ["Shift+End", "Umschalt+Ende", "Shift+End"]),
        (VK_PRIOR, NONE, ["Page Up", "Bild auf", "Page Up"]),
        (
            VK_NEXT,
            ALT,
            ["Alt+Page Down", "Alt+Bild ab", "Alt+Page Down"],
        ),
        (
            VK_BACK,
            CONTROL,
            ["Ctrl+Backspace", "Strg+Rücktaste", "Ctrl+Backspace"],
        ),
        (
            VK_RETURN,
            CONTROL,
            ["Ctrl+Enter", "Strg+Eingabe", "Ctrl+Enter"],
        ),
        (VK_ESCAPE, SHIFT, ["Shift+Esc", "Umschalt+Esc", "Shift+Esc"]),
        (
            VK_NUMPAD7,
            CONTROL,
            ["Ctrl+Num 7", "Strg+Num 7", "Ctrl+Num 7"],
        ),
        (VK_ADD, CONTROL, ["Ctrl+Num +", "Strg+Num +", "Ctrl+Num +"]),
        (VK_F24, NONE, ["F24"; 3]),
        (letter(b'Q'), NONE, ["Q"; 3]),
    ] {
        let keys = languages.map(|language| pressed(code, modifiers, language));
        assert_eq!(keys, expected.map(|keys| Some(keys.to_owned())));
    }
    // What is no shortcut, and what stays with the system.
    for (code, modifiers) in [
        (VK_CONTROL, CONTROL),
        (VK_SHIFT, SHIFT),
        (VK_MENU, ALT),
        (VK_LWIN, NONE),
        (VK_CAPITAL, NONE),
        (VK_ESCAPE, NONE),
        (VK_F4, ALT),
        (VK_SPACE, ALT),
    ] {
        assert_eq!(
            pressed(code, modifiers, Language::English),
            None,
            "{code:?}"
        );
    }
}

#[test]
fn a_dead_key_that_is_forgotten_puts_no_accent_on_the_next_letter() {
    let letter = u32::from(b'A');
    // SAFETY: reading the keyboard layout of this thread.
    let layout = Some(unsafe { GetKeyboardLayout(0) });
    // What Windows makes of a key alone, as it does for the message with it.
    let typed = |code: u32| {
        let mut text = [0_u16; 8];
        // SAFETY: as above; `text` is as long as it says.
        let count = unsafe {
            let scan = MapVirtualKeyExW(code, MAPVK_VK_TO_VSC, layout);
            ToUnicodeEx(code, scan, &[0; 256], &mut text, 0, layout)
        };
        (count, String::from_utf16_lossy(&text).replace('\0', ""))
    };
    let own = typed(letter);
    // SAFETY: as above.
    let made = |code: &u32| unsafe { MapVirtualKeyExW(*code, MAPVK_VK_TO_CHAR, layout) };
    // Not every layout has such keys.
    for dead in (0x30..=0xE2).filter(|code| made(code) & 0x8000_0000 != 0) {
        assert_eq!(typed(dead).0, -1, "{dead:#x} is dead");
        forget_dead_key();
        assert_eq!(typed(letter), own, "after {dead:#x}");
    }
    forget_dead_key();
    assert_eq!(typed(letter), own, "after none");
}

#[test]
fn a_terminal_has_keys_of_its_own() {
    for (code, command) in [
        (b'C', Command::Copy),
        (b'V', Command::Paste),
        (b'W', Command::CloseTerminal),
    ] {
        assert_eq!(raw_shortcut(letter(code), CONTROL_SHIFT), Some(command));
        assert_eq!(raw_shortcut(letter(code), CONTROL), None);
        assert_eq!(raw_shortcut(letter(code), CONTROL_ALT_SHIFT), None);
    }
    assert_eq!(raw_shortcut(letter(b'X'), CONTROL_SHIFT), None);
    assert_eq!(raw_key(VK_F12, NONE), Some(Key::Function(12)));
    assert_eq!(raw_key(VK_F4, NONE), Some(Key::Function(4)));
    assert_eq!(raw_key(VK_F4, ALT), None);
    assert_eq!(raw_key(VK_INSERT, NONE), Some(Key::Insert));
    assert_eq!(raw_key(letter(b'A'), NONE), None);
}

#[test]
fn only_alt_alone_opens_the_menus() {
    let menu = |alt: AltKey| !alt.stops(WPARAM(SC_KEYMENU as usize), LPARAM(0));
    let mut alt = AltKey::default();
    alt.press(VK_MENU, true, false);
    assert!(menu(alt));
    // Alt+Down; Alt goes up first, and the system asks for its menu.
    alt.press(VK_DOWN, true, false);
    assert!(!menu(alt));
    // The next time Alt is alone, held until it repeats.
    alt.press(VK_MENU, true, false);
    alt.press(VK_MENU, true, true);
    assert!(menu(alt));
    // After Alt and a shortcut, Alt goes up in another window: F10 opens
    // the menu here.
    alt.press(VK_UP, true, false);
    alt.press(VK_F10, false, false);
    assert!(menu(alt));
    // The menu of Alt+Space and the other system commands go on.
    alt.press(VK_SPACE, true, false);
    assert!(!alt.stops(WPARAM(SC_KEYMENU as usize), LPARAM(0x20)));
    assert!(!alt.stops(WPARAM(SC_CLOSE as usize), LPARAM(0)));
}
