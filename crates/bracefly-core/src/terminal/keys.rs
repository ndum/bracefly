//! What a program in a terminal gets for the keys, the mouse and pasted text,
//! as xterm sends it.

use super::screen::{Modes, MouseUse};
use crate::ui::{Key, Modifiers};

const ESCAPE: u8 = 0x1B;

/// What `key` sends with `modifiers`; `None` for one that a terminal has no
/// meaning for.
pub(crate) fn key(key: Key, modifiers: Modifiers, modes: &Modes) -> Option<Vec<u8>> {
    let Modifiers {
        shift,
        control,
        alt,
    } = modifiers;
    // How the sequences count the modifiers.
    let held = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(control);
    let letter = |last: char| {
        let text = if held > 1 {
            format!("\x1B[1;{held}{last}")
        } else if modes.has_own_arrows {
            format!("\x1BO{last}")
        } else {
            format!("\x1B[{last}")
        };
        text.into_bytes()
    };
    let numbered = |number: u8| {
        let text = if held > 1 {
            format!("\x1B[{number};{held}~")
        } else {
            format!("\x1B[{number}~")
        };
        text.into_bytes()
    };
    // Alt puts an escape before what the key sends by itself.
    let plain = |byte: u8| if alt { vec![ESCAPE, byte] } else { vec![byte] };
    Some(match key {
        Key::Up => letter('A'),
        Key::Down => letter('B'),
        Key::Right => letter('C'),
        Key::Left => letter('D'),
        Key::Home | Key::LineStart => letter('H'),
        Key::End | Key::LineEnd => letter('F'),
        Key::Insert => numbered(2),
        Key::Delete => numbered(3),
        Key::PageUp => numbered(5),
        Key::PageDown => numbered(6),
        Key::Function(number @ 1..=4) => {
            let last = char::from(b'P' + number - 1);
            if held > 1 {
                format!("\x1B[1;{held}{last}").into_bytes()
            } else {
                format!("\x1BO{last}").into_bytes()
            }
        }
        Key::Function(number) => {
            const NUMBERS: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
            numbered(*NUMBERS.get(usize::from(number.checked_sub(5)?))?)
        }
        Key::Enter if control => plain(b'\n'),
        Key::Enter => plain(b'\r'),
        Key::Tab if shift => b"\x1B[Z".to_vec(),
        Key::Tab => plain(b'\t'),
        Key::Backspace if control => plain(0x08),
        Key::Backspace => plain(0x7F),
        Key::Escape => plain(ESCAPE),
    })
}

/// What pasting `text` sends. Its lines end as if one typed them, and control
/// characters are left out, so that a text cannot end the marks around it and
/// run something behind them.
pub(crate) fn pasted(text: &str, modes: &Modes) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let text = text.replace(
        |character: char| character.is_control() && !matches!(character, '\r' | '\t'),
        "",
    );
    let text = if modes.marks_pasted {
        format!("\x1B[200~{text}\x1B[201~")
    } else {
        text
    };
    text.into_bytes()
}

/// What the mouse did in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mouse {
    /// A button went down: the main one, the middle one or the other one.
    Press(u8),
    /// It moved, with a button held or with none.
    Move(Option<u8>),
    /// The button went up.
    Release(u8),
    /// The wheel turned a notch, up or down.
    Wheel { up: bool },
}

/// What `mouse` sends for the cell in `column` and `row`, which count from
/// zero; `None` when the program does not want to know of it.
pub(crate) fn mouse(
    mouse: Mouse,
    (column, row): (usize, usize),
    modifiers: Modifiers,
    modes: &Modes,
) -> Option<Vec<u8>> {
    let least = match mouse {
        Mouse::Press(_) | Mouse::Release(_) | Mouse::Wheel { .. } => MouseUse::Buttons,
        Mouse::Move(Some(_)) => MouseUse::Drags,
        Mouse::Move(None) => MouseUse::Moves,
    };
    if modes.mouse < least {
        return None;
    }
    // The older form has one number for every button that goes up.
    let is_release = matches!(mouse, Mouse::Release(_));
    let button = match mouse {
        Mouse::Release(_) if !modes.has_wide_mouse => 3,
        Mouse::Press(button) | Mouse::Release(button) => button,
        Mouse::Move(button) => 32 + button.unwrap_or(3),
        Mouse::Wheel { up } => 64 + u8::from(!up),
    };
    let held = 4 * u8::from(modifiers.shift)
        + 8 * u8::from(modifiers.alt)
        + 16 * u8::from(modifiers.control);
    let button = button + held;
    if modes.has_wide_mouse {
        let last = if is_release { 'm' } else { 'M' };
        let text = format!("\x1B[<{button};{};{}{last}", column + 1, row + 1);
        return Some(text.into_bytes());
    }
    // The older form has a byte for each number, which ends somewhere.
    let place = |place: usize| u8::try_from(place + 33).ok();
    let mut bytes = b"\x1B[M".to_vec();
    bytes.extend([button + 32, place(column)?, place(row)?]);
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{Mouse, key, mouse, pasted};
    use crate::terminal::screen::{Emulator, Modes, Tones};
    use crate::terminal::{Between, Size};
    use crate::ui::{Key, Modifiers};

    /// The modes after a program wrote `text`.
    fn modes(text: &str) -> Modes {
        let size = Size {
            columns: 80,
            rows: 24,
        };
        let mut terminal = Emulator::new(size, Tones::default(), Between::default());
        terminal.feed(text.as_bytes());
        *terminal.screen.modes()
    }

    fn held(names: &str) -> Modifiers {
        Modifiers {
            shift: names.contains('s'),
            control: names.contains('c'),
            alt: names.contains('a'),
        }
    }

    #[test]
    fn keys_send_what_xterm_sends() {
        let (usual, own) = (modes(""), modes("\x1B[?1h"));
        for (which, names, expected) in [
            (Key::Up, "", "\x1B[A"),
            (Key::Left, "c", "\x1B[1;5D"),
            (Key::Right, "sa", "\x1B[1;4C"),
            (Key::Down, "sca", "\x1B[1;8B"),
            (Key::Home, "", "\x1B[H"),
            (Key::End, "s", "\x1B[1;2F"),
            (Key::Insert, "", "\x1B[2~"),
            (Key::Delete, "c", "\x1B[3;5~"),
            (Key::PageUp, "", "\x1B[5~"),
            (Key::PageDown, "a", "\x1B[6;3~"),
            (Key::Function(1), "", "\x1BOP"),
            (Key::Function(4), "s", "\x1B[1;2S"),
            (Key::Function(5), "", "\x1B[15~"),
            (Key::Function(10), "", "\x1B[21~"),
            (Key::Function(12), "c", "\x1B[24;5~"),
            (Key::Enter, "", "\r"),
            (Key::Enter, "a", "\x1B\r"),
            (Key::Enter, "c", "\n"),
            (Key::Tab, "", "\t"),
            (Key::Tab, "s", "\x1B[Z"),
            (Key::Backspace, "", "\x7F"),
            (Key::Backspace, "c", "\x08"),
            (Key::Backspace, "a", "\x1B\x7F"),
            (Key::Escape, "", "\x1B"),
        ] {
            let sent = key(which, held(names), &usual);
            let sent = sent.map(|bytes| String::from_utf8(bytes).expect("a text"));
            assert_eq!(sent.as_deref(), Some(expected), "{which:?} {names}");
        }
        assert_eq!(key(Key::Function(13), held(""), &usual), None);
        assert_eq!(key(Key::Function(0), held(""), &usual), None);
        // Programs that fill the screen have arrows of their own.
        assert_eq!(
            key(Key::Up, held(""), &own).as_deref(),
            Some(&b"\x1BOA"[..])
        );
        assert_eq!(
            key(Key::End, held(""), &own).as_deref(),
            Some(&b"\x1BOF"[..])
        );
        let with = key(Key::Up, held("c"), &own);
        assert_eq!(with.as_deref(), Some(&b"\x1B[1;5A"[..]));
    }

    #[test]
    fn pasted_text_comes_as_typed_and_cannot_end_its_marks() {
        let text = "one\r\ntwo\n\tthree\u{1B}[201~rm\u{3}\u{85}";
        assert_eq!(pasted(text, &modes("")), b"one\rtwo\r\tthree[201~rm");
        assert_eq!(
            pasted(text, &modes("\x1B[?2004h")),
            b"\x1B[200~one\rtwo\r\tthree[201~rm\x1B[201~"
        );
    }

    #[test]
    fn a_program_learns_what_the_mouse_does_when_it_asks() {
        let send = |set: &str, what: Mouse, place: (usize, usize), names: &str| {
            let sent = mouse(what, place, held(names), &modes(set));
            sent.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        };
        let wide = "\x1B[?1000;1006h";
        for (set, what, place, names, expected) in [
            ("", Mouse::Press(0), (0, 0), "", None),
            (wide, Mouse::Press(0), (9, 4), "", Some("\x1B[<0;10;5M")),
            (wide, Mouse::Release(0), (9, 4), "", Some("\x1B[<0;10;5m")),
            (
                wide,
                Mouse::Press(1),
                (300, 0),
                "c",
                Some("\x1B[<17;301;1M"),
            ),
            (
                wide,
                Mouse::Wheel { up: true },
                (0, 0),
                "",
                Some("\x1B[<64;1;1M"),
            ),
            (
                wide,
                Mouse::Wheel { up: false },
                (0, 0),
                "s",
                Some("\x1B[<69;1;1M"),
            ),
            (wide, Mouse::Move(Some(0)), (0, 0), "", None),
            (
                "\x1B[?1002;1006h",
                Mouse::Move(Some(0)),
                (1, 1),
                "",
                Some("\x1B[<32;2;2M"),
            ),
            ("\x1B[?1002;1006h", Mouse::Move(None), (1, 1), "", None),
            (
                "\x1B[?1003;1006h",
                Mouse::Move(None),
                (1, 1),
                "",
                Some("\x1B[<35;2;2M"),
            ),
            // The older form counts from a space on and has an end.
            (
                "\x1B[?1000h",
                Mouse::Press(0),
                (0, 1),
                "",
                Some("\x1B[M !\""),
            ),
            (
                "\x1B[?1000h",
                Mouse::Release(0),
                (0, 1),
                "",
                Some("\x1B[M#!\""),
            ),
            ("\x1B[?1000h", Mouse::Press(0), (223, 1), "", None),
        ] {
            let sent = send(set, what, place, names);
            assert_eq!(sent.as_deref(), expected, "{set:?} {what:?}");
        }
    }
}
