//! The translation of AppKit's input into the core's events, free of system
//! calls, so that its tests run on every system.
//!
//! A key press goes through the system's text input: AppKit composes dead keys
//! and text and hands the view either text or a command of the system's key
//! bindings, such as `moveWordLeft:` for Option and Left Arrow. Those commands
//! are the text navigation of macOS, and they become the keys of the core in
//! its own terms, which follow Windows: Option and Left Arrow is Control and
//! Left, Command and Up Arrow is Control and Home. The Home, End and Page keys
//! only scroll, as in every Mac program, and become the core's scroll commands.
//! What has neither a key nor a command there, such as Control and K, is a
//! [`Binding`]. A user's own key file can name any action, also those of the
//! menus.
//!
//! Two kinds of actions do nothing here: those for completions, which the
//! editor does not have, and those for the direction of writing.

use crate::menu::capitals;
use bracefly_core::ui::{Binding, Command, Event, Key, Modifiers, Wheel, WheelUnit};

/// How many lines one step of a mouse wheel scrolls, as many as Windows
/// starts with; macOS has no such setting and gives more steps the faster the
/// wheel turns.
const LINES_PER_WHEEL_STEP: f32 = 3.0;

/// The event of the core for a command of the system's key bindings, named
/// by its selector; `None` for a command the editor does not handle, such as
/// `noop:`.
pub(crate) fn command_event(selector: &str) -> Option<Event> {
    if let Some(command) = command(selector) {
        return Some(Event::Command(command));
    }
    match selector {
        "insertSingleQuoteIgnoringSubstitution:" => return Some(Event::Text("'".to_owned())),
        "insertDoubleQuoteIgnoringSubstitution:" => return Some(Event::Text("\"".to_owned())),
        "showContextMenuForSelection:" => return Some(Event::ContextMenu(None)),
        _ => {}
    }
    let (name, shift) = match selector.strip_suffix("AndModifySelection:") {
        Some(name) => (name, true),
        None => (selector.strip_suffix(':')?, false),
    };
    let (key, control) = match name {
        "moveLeft" | "moveBackward" => (Key::Left, false),
        "moveRight" | "moveForward" => (Key::Right, false),
        "moveUp" => (Key::Up, false),
        "moveDown" => (Key::Down, false),
        "moveWordLeft" | "moveWordBackward" => (Key::Left, true),
        "moveWordRight" | "moveWordForward" => (Key::Right, true),
        // A line of AppKit is a row that one sees, and a paragraph is a line of
        // the text.
        "moveToBeginningOfLine" | "moveToLeftEndOfLine" => (Key::Home, false),
        "moveToEndOfLine" | "moveToRightEndOfLine" => (Key::End, false),
        "moveToBeginningOfParagraph" => (Key::LineStart, false),
        "moveToEndOfParagraph" => (Key::LineEnd, false),
        "moveToBeginningOfDocument" => (Key::Home, true),
        "moveToEndOfDocument" => (Key::End, true),
        // Option with the Page keys moves the cursor by a page.
        "pageUp" => (Key::PageUp, false),
        "pageDown" => (Key::PageDown, false),
        "deleteBackward" | "deleteBackwardByDecomposingPreviousCharacter" => {
            (Key::Backspace, false)
        }
        "deleteForward" => (Key::Delete, false),
        "deleteWordBackward" => (Key::Backspace, true),
        "deleteWordForward" => (Key::Delete, true),
        "insertNewline"
        | "insertLineBreak"
        | "insertParagraphSeparator"
        | "insertNewlineIgnoringFieldEditor" => (Key::Enter, false),
        "insertTab" | "insertTabIgnoringFieldEditor" | "insertBacktab" => (Key::Tab, false),
        "cancelOperation" => (Key::Escape, false),
        _ => return None,
    };
    // Shift and Tab arrives as a command of its own.
    let shift = shift || name == "insertBacktab";
    Some(Event::Key {
        key,
        modifiers: Modifiers {
            shift,
            control,
            alt: false,
        },
    })
}

/// The command of the core for `selector`, where a key of the core does not
/// say as much.
fn command(selector: &str) -> Option<Command> {
    // A line of AppKit is a row that one sees, and a paragraph is a line of the
    // text.
    Some(match selector {
        "scrollToBeginningOfDocument:" => Command::ScrollToStart,
        "scrollToEndOfDocument:" => Command::ScrollToEnd,
        "scrollPageUp:" => Command::ScrollPageUp,
        "scrollPageDown:" => Command::ScrollPageDown,
        "undo:" => Command::Undo,
        "redo:" => Command::Redo,
        "cut:" => Command::Cut,
        "copy:" => Command::Copy,
        "paste:" => Command::Paste,
        "selectAll:" => Command::SelectAll,
        "indent:" => Command::IndentLines,
        "complete:" => Command::CompleteWord,
        _ => Command::Binding(binding(selector)?),
    })
}

/// What `selector` asks of a text that has neither a key nor a command.
fn binding(selector: &str) -> Option<Binding> {
    Some(match selector {
        "deleteToBeginningOfLine:" => Binding::DeleteToRowStart,
        "deleteToEndOfLine:" => Binding::DeleteToRowEnd,
        "deleteToBeginningOfParagraph:" => Binding::DeleteToLineStart,
        "deleteToEndOfParagraph:" => Binding::DeleteToLineEnd,
        "deleteToMark:" => Binding::DeleteToMark,
        "delete:" => Binding::DeleteSelection,
        "yank:" => Binding::Yank,
        "transpose:" => Binding::Transpose,
        "uppercaseWord:" => Binding::Uppercase,
        "lowercaseWord:" => Binding::Lowercase,
        "capitalizeWord:" => Binding::Capitalize,
        "selectWord:" => Binding::SelectWord,
        "selectLine:" => Binding::SelectRow,
        "selectParagraph:" => Binding::SelectLine,
        "moveParagraphBackwardAndModifySelection:" => Binding::SelectToLineStart,
        "moveParagraphForwardAndModifySelection:" => Binding::SelectToLineEnd,
        "setMark:" => Binding::SetMark,
        "selectToMark:" => Binding::SelectToMark,
        "swapWithMark:" => Binding::SwapWithMark,
        "scrollLineUp:" => Binding::ScrollRowUp,
        "scrollLineDown:" => Binding::ScrollRowDown,
        "centerSelectionInVisibleArea:" => Binding::Center,
        _ => return None,
    })
}

/// The arrow, Home or End with the virtual key code `code`: the keys that
/// Option pressed twice and held gives another meaning.
pub(crate) const fn arrow(code: u16) -> Option<Key> {
    // The codes of kVK_UpArrow, kVK_DownArrow, kVK_LeftArrow,
    // kVK_RightArrow, kVK_Home and kVK_End.
    Some(match code {
        0x7E => Key::Up,
        0x7D => Key::Down,
        0x7B => Key::Left,
        0x7C => Key::Right,
        0x73 => Key::Home,
        0x77 => Key::End,
        _ => return None,
    })
}

/// The modifiers with which a key goes by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// ⌘.
    Command,
    /// ⌥ ⌘.
    OptionCommand,
    /// ⇧ ⌘.
    ShiftCommand,
    /// ⌃ ⇧.
    ControlShift,
    /// ⌥.
    Option,
}

/// The command of the key with the virtual key code `code` while `held` are down:
/// the keys that have `/`, `[`, `]`, `.`, `,` and `\` on the US layout keep their
/// places on every other one. ⌥ ⇥ is one of these because the key bindings of the
/// system make a tab to type of it, and ⌥ F12 because the menu has the other key
/// of its command.
pub(crate) const fn command_of_place(held: Held, code: u16) -> Option<Command> {
    // The codes of kVK_ANSI_Slash, kVK_ANSI_LeftBracket,
    // kVK_ANSI_RightBracket, kVK_ANSI_Period, kVK_ANSI_Comma,
    // kVK_ANSI_Backslash, kVK_Tab and kVK_F12.
    Some(match (held, code) {
        (Held::Command, 0x2C) => Command::CommentLine,
        (Held::OptionCommand, 0x2C) => Command::BlockComment,
        (Held::Command, 0x21) => Command::Back,
        (Held::Command, 0x1E) => Command::Forward,
        (Held::ShiftCommand, 0x21) => Command::PreviousTab,
        (Held::ShiftCommand, 0x1E) => Command::NextTab,
        (Held::ControlShift, 0x2F) => Command::LargerFont,
        (Held::ControlShift, 0x2B) => Command::SmallerFont,
        (Held::Command, 0x2A) => Command::OpenBeside,
        (Held::Option, 0x30) => Command::OtherSide,
        (Held::Option, 0x6F) => Command::ToggleTerminal,
        _ => return None,
    })
}

/// What a key is for while a terminal has the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Raw {
    /// For the window, as always: every key with ⌘, of which no program knows,
    /// and those that switch and hide the terminals.
    Window,
    /// For the program, as this key.
    Key(Key),
    /// For the program, as this sign, because it does not know the key.
    Sign(char),
    /// For the program, as the sign that Control makes of it.
    Control,
    /// It types, also with ⌥, with which many layouts have the brackets.
    Text,
}

/// The codes of `kVK_F1` to `kVK_F12`.
const FUNCTION_KEYS: [u16; 12] = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F,
];

/// What the key with the virtual key code `code` is for then, while
/// `modifiers` are held, and ⌘ as well when it is `with_command`.
pub(crate) fn raw(code: u16, with_command: bool, modifiers: Modifiers) -> Raw {
    let Modifiers {
        shift,
        control,
        alt,
    } = modifiers;
    if with_command {
        return match code {
            // ⌘ ← and ⌘ → lead to the ends of the line, which the shells know by
            // Control and A or E.
            0x7B if !(shift || control || alt) => Raw::Sign('\u{1}'),
            0x7C if !(shift || control || alt) => Raw::Sign('\u{5}'),
            _ => Raw::Window,
        };
    }
    let is_of_window = match code {
        // ⌃ ⇥ goes to another terminal, and ⌥ F12 hides them as ⌘ J does.
        0x30 => control,
        0x6F => alt && !control && !shift,
        _ => control && shift && !alt && command_of_place(Held::ControlShift, code).is_some(),
    };
    if is_of_window {
        return Raw::Window;
    }
    // The codes of kVK_Return, kVK_ANSI_KeypadEnter, kVK_Tab, kVK_Delete,
    // kVK_Escape, kVK_Help, which is Insert on other keyboards, and from
    // kVK_Home to kVK_UpArrow.
    Raw::Key(match code {
        0x24 | 0x4C => Key::Enter,
        0x30 => Key::Tab,
        0x33 => Key::Backspace,
        0x35 => Key::Escape,
        0x72 => Key::Insert,
        0x73 => Key::Home,
        0x74 => Key::PageUp,
        0x75 => Key::Delete,
        0x77 => Key::End,
        0x79 => Key::PageDown,
        0x7B => Key::Left,
        0x7C => Key::Right,
        0x7D => Key::Down,
        0x7E => Key::Up,
        _ => {
            let place = FUNCTION_KEYS.iter().position(|known| *known == code);
            match place.and_then(|place| u8::try_from(place + 1).ok()) {
                Some(number) => Key::Function(number),
                None if control => return Raw::Control,
                None => return Raw::Text,
            }
        }
    })
}

/// The keys of a press as macOS writes a shortcut: the signs of those of ⌃ ⌥ ⇧ ⌘ that
/// are `held`, and the key with the virtual key code `code`, which types `typed` by
/// itself.
pub(crate) fn keys_pressed(code: u16, typed: &str, held: [bool; 4]) -> String {
    let signs = ['⌃', '⌥', '⇧', '⌘'].into_iter().zip(held);
    let signs = signs.filter_map(|(sign, is_held)| is_held.then_some(sign));
    let keys: String = signs.collect();
    if let Some(name) = name_of(code) {
        return keys + name;
    }
    match FUNCTION_KEYS.iter().position(|known| *known == code) {
        Some(place) => format!("{keys}F{}", place + 1),
        None => keys + &capitals(typed),
    }
}

/// How macOS writes the key with the virtual key code `code`, if it types nothing that
/// says it.
const fn name_of(code: u16) -> Option<&'static str> {
    // The codes of kVK_Return, kVK_ANSI_KeypadEnter, kVK_Tab, kVK_Space, kVK_Delete,
    // kVK_Escape, from kVK_Home to kVK_UpArrow, and of kVK_F13 to kVK_F19.
    Some(match code {
        0x24 => "↩",
        0x4C => "⌤",
        0x30 => "⇥",
        0x31 => "Space",
        0x33 => "⌫",
        0x35 => "⎋",
        0x73 => "↖",
        0x74 => "⇞",
        0x75 => "⌦",
        0x77 => "↘",
        0x79 => "⇟",
        0x7B => "←",
        0x7C => "→",
        0x7D => "↓",
        0x7E => "↑",
        0x69 => "F13",
        0x6B => "F14",
        0x71 => "F15",
        0x6A => "F16",
        0x40 => "F17",
        0x4F => "F18",
        0x50 => "F19",
        _ => return None,
    })
}

/// The time of an event, which AppKit gives in seconds since the start of
/// the system, in the milliseconds of the gestures, which wrap around.
pub(crate) const fn milliseconds(seconds: f64) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a time since the start, of which the gestures take the lowest bits"
    )]
    let time = (seconds * 1000.0) as u64 as u32;
    time
}

/// The turn of the wheel for the deltas of an event of AppKit, which are
/// positive when the content moves right and down: steps of a wheel or,
/// `precise`, the points that fingers moved on a trackpad, each of `scale`
/// pixels. `None` when nothing moved, as when fingers only rest.
pub(crate) fn wheel((x, y): (f64, f64), precise: bool, scale: f64) -> Option<Wheel> {
    if x == 0.0 && y == 0.0 {
        return None;
    }
    let (factor, unit) = if precise {
        (scale, WheelUnit::Pixels)
    } else {
        (1.0, WheelUnit::Notches(LINES_PER_WHEEL_STEP))
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a scroll of a few lines at a time"
    )]
    let (down, right) = ((-y * factor) as f32, (-x * factor) as f32);
    Some(Wheel { down, right, unit })
}

#[cfg(test)]
mod tests {
    use super::{
        Held, Raw, arrow, command_event, command_of_place, keys_pressed, milliseconds, raw, wheel,
    };
    use bracefly_core::ui::{Binding, Command, Event, Key, Modifiers, Wheel, WheelUnit};

    fn modifiers(shift: bool, control: bool) -> Modifiers {
        Modifiers {
            shift,
            control,
            alt: false,
        }
    }

    #[expect(clippy::unnecessary_wraps, reason = "as what is tested answers")]
    fn key(key: Key, shift: bool, control: bool) -> Option<Event> {
        Some(Event::Key {
            key,
            modifiers: modifiers(shift, control),
        })
    }

    #[test]
    fn commands_of_the_key_bindings_become_events_of_the_core() {
        assert_eq!(command_event("moveLeft:"), key(Key::Left, false, false));
        assert_eq!(command_event("moveDown:"), key(Key::Down, false, false));
        // Option and Left Arrow, a word in macOS, is Control and Left.
        assert_eq!(command_event("moveWordLeft:"), key(Key::Left, false, true));
        // Command and Left Arrow, the start of the line, is smart Home.
        assert_eq!(
            command_event("moveToLeftEndOfLine:"),
            key(Key::Home, false, false)
        );
        // Control and A or E, the ends of a paragraph, are those of the line
        // over all its rows.
        assert_eq!(
            command_event("moveToBeginningOfParagraph:"),
            key(Key::LineStart, false, false)
        );
        assert_eq!(
            command_event("moveToEndOfParagraphAndModifySelection:"),
            key(Key::LineEnd, true, false)
        );
        // Command and Up Arrow lead to the start of the text.
        assert_eq!(
            command_event("moveToBeginningOfDocument:"),
            key(Key::Home, false, true)
        );
        assert_eq!(
            command_event("moveToEndOfDocumentAndModifySelection:"),
            key(Key::End, true, true)
        );
        assert_eq!(
            command_event("moveUpAndModifySelection:"),
            key(Key::Up, true, false)
        );
        // Home, End and the Page keys only scroll; Option with a Page key moves
        // the cursor.
        assert_eq!(
            command_event("scrollToBeginningOfDocument:"),
            Some(Event::Command(Command::ScrollToStart))
        );
        assert_eq!(
            command_event("scrollToEndOfDocument:"),
            Some(Event::Command(Command::ScrollToEnd))
        );
        assert_eq!(
            command_event("scrollPageDown:"),
            Some(Event::Command(Command::ScrollPageDown))
        );
        assert_eq!(command_event("pageDown:"), key(Key::PageDown, false, false));
        assert_eq!(
            command_event("deleteBackward:"),
            key(Key::Backspace, false, false)
        );
        assert_eq!(
            command_event("deleteWordBackward:"),
            key(Key::Backspace, false, true)
        );
        assert_eq!(
            command_event("deleteForward:"),
            key(Key::Delete, false, false)
        );
        assert_eq!(
            command_event("insertNewline:"),
            key(Key::Enter, false, false)
        );
        assert_eq!(command_event("insertTab:"), key(Key::Tab, false, false));
        assert_eq!(command_event("insertBacktab:"), key(Key::Tab, true, false));
        assert_eq!(command_event("noop:"), None);
        // Escape ends several cursors and the selection.
        assert_eq!(
            command_event("cancelOperation:"),
            key(Key::Escape, false, false)
        );
        assert_eq!(command_event("moveLeft"), None);
    }

    /// The actions that AppKit names for its key bindings, from the header of
    /// `NSResponder`, without the two that lead to them.
    const NAMED: [&str; 94] = [
        "moveForward:",
        "moveRight:",
        "moveBackward:",
        "moveLeft:",
        "moveUp:",
        "moveDown:",
        "moveWordForward:",
        "moveWordBackward:",
        "moveToBeginningOfLine:",
        "moveToEndOfLine:",
        "moveToBeginningOfParagraph:",
        "moveToEndOfParagraph:",
        "moveToEndOfDocument:",
        "moveToBeginningOfDocument:",
        "pageDown:",
        "pageUp:",
        "centerSelectionInVisibleArea:",
        "moveBackwardAndModifySelection:",
        "moveForwardAndModifySelection:",
        "moveWordForwardAndModifySelection:",
        "moveWordBackwardAndModifySelection:",
        "moveUpAndModifySelection:",
        "moveDownAndModifySelection:",
        "moveToBeginningOfLineAndModifySelection:",
        "moveToEndOfLineAndModifySelection:",
        "moveToBeginningOfParagraphAndModifySelection:",
        "moveToEndOfParagraphAndModifySelection:",
        "moveToEndOfDocumentAndModifySelection:",
        "moveToBeginningOfDocumentAndModifySelection:",
        "pageDownAndModifySelection:",
        "pageUpAndModifySelection:",
        "moveParagraphForwardAndModifySelection:",
        "moveParagraphBackwardAndModifySelection:",
        "moveWordRight:",
        "moveWordLeft:",
        "moveRightAndModifySelection:",
        "moveLeftAndModifySelection:",
        "moveWordRightAndModifySelection:",
        "moveWordLeftAndModifySelection:",
        "moveToLeftEndOfLine:",
        "moveToRightEndOfLine:",
        "moveToLeftEndOfLineAndModifySelection:",
        "moveToRightEndOfLineAndModifySelection:",
        "scrollPageUp:",
        "scrollPageDown:",
        "scrollLineUp:",
        "scrollLineDown:",
        "scrollToBeginningOfDocument:",
        "scrollToEndOfDocument:",
        "transpose:",
        "transposeWords:",
        "selectAll:",
        "selectParagraph:",
        "selectLine:",
        "selectWord:",
        "indent:",
        "insertTab:",
        "insertBacktab:",
        "insertNewline:",
        "insertParagraphSeparator:",
        "insertNewlineIgnoringFieldEditor:",
        "insertTabIgnoringFieldEditor:",
        "insertLineBreak:",
        "insertContainerBreak:",
        "insertSingleQuoteIgnoringSubstitution:",
        "insertDoubleQuoteIgnoringSubstitution:",
        "changeCaseOfLetter:",
        "uppercaseWord:",
        "lowercaseWord:",
        "capitalizeWord:",
        "deleteForward:",
        "deleteBackward:",
        "deleteBackwardByDecomposingPreviousCharacter:",
        "deleteWordForward:",
        "deleteWordBackward:",
        "deleteToBeginningOfLine:",
        "deleteToEndOfLine:",
        "deleteToBeginningOfParagraph:",
        "deleteToEndOfParagraph:",
        "yank:",
        "complete:",
        "setMark:",
        "deleteToMark:",
        "selectToMark:",
        "swapWithMark:",
        "cancelOperation:",
        "makeBaseWritingDirectionNatural:",
        "makeBaseWritingDirectionLeftToRight:",
        "makeBaseWritingDirectionRightToLeft:",
        "makeTextWritingDirectionNatural:",
        "makeTextWritingDirectionLeftToRight:",
        "makeTextWritingDirectionRightToLeft:",
        "quickLookPreviewItems:",
        "showContextMenuForSelection:",
    ];

    #[test]
    fn all_that_a_key_file_can_name_does_something_but_a_few() {
        let nothing: Vec<_> = NAMED
            .into_iter()
            .filter(|selector| command_event(selector).is_none())
            .collect();
        assert_eq!(
            nothing,
            [
                // AppKit's own text view does nothing with it.
                "transposeWords:",
                // A page break means nothing in a text without pages.
                "insertContainerBreak:",
                // Apple does not say which case follows which.
                "changeCaseOfLetter:",
                "makeBaseWritingDirectionNatural:",
                "makeBaseWritingDirectionLeftToRight:",
                "makeBaseWritingDirectionRightToLeft:",
                "makeTextWritingDirectionNatural:",
                "makeTextWritingDirectionLeftToRight:",
                "makeTextWritingDirectionRightToLeft:",
                "quickLookPreviewItems:",
            ]
        );
        // No two of them are the same binding.
        let mut bindings: Vec<_> = NAMED
            .into_iter()
            .chain(["delete:"])
            .filter_map(command_event)
            .filter(|event| matches!(event, Event::Command(Command::Binding(_))))
            .map(|event| format!("{event:?}"))
            .collect();
        let count = bindings.len();
        bindings.sort_unstable();
        bindings.dedup();
        assert_eq!((bindings.len(), count), (22, 22));
    }

    #[test]
    fn the_keys_of_the_system_beside_the_arrows_become_bindings() {
        let bound = |selector: &str, binding: Binding| {
            let expected = Some(Event::Command(Command::Binding(binding)));
            assert_eq!(command_event(selector), expected, "{selector}");
        };
        // Control with K, Y, T and L.
        bound("deleteToEndOfParagraph:", Binding::DeleteToLineEnd);
        bound("yank:", Binding::Yank);
        bound("transpose:", Binding::Transpose);
        bound("centerSelectionInVisibleArea:", Binding::Center);
        // A line of AppKit is a row, and a paragraph is a line.
        bound("deleteToBeginningOfLine:", Binding::DeleteToRowStart);
        bound("deleteToEndOfLine:", Binding::DeleteToRowEnd);
        bound("deleteToBeginningOfParagraph:", Binding::DeleteToLineStart);
        bound("selectLine:", Binding::SelectRow);
        bound("selectParagraph:", Binding::SelectLine);
        bound(
            "moveParagraphBackwardAndModifySelection:",
            Binding::SelectToLineStart,
        );
        bound(
            "moveParagraphForwardAndModifySelection:",
            Binding::SelectToLineEnd,
        );
        bound("delete:", Binding::DeleteSelection);
        bound("deleteToMark:", Binding::DeleteToMark);
        bound("scrollLineUp:", Binding::ScrollRowUp);
        bound("uppercaseWord:", Binding::Uppercase);
        // Control with a quote, which types it.
        let typed = |text: &str| Some(Event::Text(text.to_owned()));
        assert_eq!(
            command_event("insertSingleQuoteIgnoringSubstitution:"),
            typed("'")
        );
        assert_eq!(
            command_event("insertDoubleQuoteIgnoringSubstitution:"),
            typed("\"")
        );
        assert_eq!(
            command_event("showContextMenuForSelection:"),
            Some(Event::ContextMenu(None))
        );
        // The actions of the menus, which a key file can name as well.
        assert_eq!(command_event("copy:"), Some(Event::Command(Command::Copy)));
        assert_eq!(
            command_event("indent:"),
            Some(Event::Command(Command::IndentLines))
        );
    }

    #[test]
    fn the_wheel_gives_steps_and_the_trackpad_pixels() {
        let to = |down: f32, right: f32, unit| Some(Wheel { down, right, unit });
        let step = WheelUnit::Notches(3.0);
        // AppKit's deltas move the content, so a positive one goes up or to
        // the left. The parts of a step stay.
        assert_eq!(wheel((0.0, -1.0), false, 1.0), to(1.0, 0.0, step));
        assert_eq!(wheel((0.0, 0.25), false, 2.0), to(-0.25, 0.0, step));
        assert_eq!(wheel((-2.0, 0.0), false, 2.0), to(0.0, 2.0, step));
        // The points under the fingers have two pixels each.
        let pixels = WheelUnit::Pixels;
        assert_eq!(wheel((8.0, -24.0), true, 2.0), to(48.0, -16.0, pixels));
        // Fingers that rest.
        assert_eq!(wheel((0.0, 0.0), true, 2.0), None);
    }

    #[test]
    fn the_gestures_get_their_keys_and_times() {
        assert_eq!(arrow(0x7E), Some(Key::Up));
        assert_eq!(arrow(0x77), Some(Key::End));
        // The key A.
        assert_eq!(arrow(0x00), None);
        assert_eq!(milliseconds(12.345_9), 12_345);
        // After 50 days the milliseconds have begun again.
        assert_eq!(milliseconds(4_320_000.0), 25_032_704);
    }

    #[test]
    fn some_keys_go_by_their_places() {
        use Held::{ControlShift, OptionCommand, ShiftCommand};
        let held = [
            Held::Command,
            OptionCommand,
            ShiftCommand,
            ControlShift,
            Held::Option,
        ];
        let all = held
            .into_iter()
            .flat_map(|held| (0..0x80).map(move |code| (held, code)));
        let found: Vec<_> = all
            .filter_map(|(held, code)| Some((held, code, command_of_place(held, code)?)))
            .collect();
        assert_eq!(
            found,
            [
                (Held::Command, 0x1E, Command::Forward),
                (Held::Command, 0x21, Command::Back),
                (Held::Command, 0x2A, Command::OpenBeside),
                (Held::Command, 0x2C, Command::CommentLine),
                (OptionCommand, 0x2C, Command::BlockComment),
                (ShiftCommand, 0x1E, Command::NextTab),
                (ShiftCommand, 0x21, Command::PreviousTab),
                (ControlShift, 0x2B, Command::SmallerFont),
                (ControlShift, 0x2F, Command::LargerFont),
                (Held::Option, 0x30, Command::OtherSide),
                (Held::Option, 0x6F, Command::ToggleTerminal),
            ]
        );
    }

    #[test]
    fn pressed_keys_are_written_as_the_menus_write_them() {
        for (code, typed, held, keys) in [
            (0x01, "s", "⌘", "⌘S"),
            (0x03, "f", "⇧⌘", "⇧⌘F"),
            (0x26, "j", "⌃⌥⇧⌘", "⌃⌥⇧⌘J"),
            // The sign that the key has on the layout of the user, also a dead one.
            (0x2C, "-", "⌘", "⌘-"),
            (0x1E, "¨", "⌘", "⌘¨"),
            // The letter without a capital, on the German one.
            (0x1B, "ß", "⌘", "⌘ß"),
            (0x21, "ü", "⌘", "⌘Ü"),
            (0x6F, "\u{10}", "⌥", "⌥F12"),
            (0x62, "\u{10}", "", "F7"),
            (0x69, "\u{10}", "⇧", "⇧F13"),
            (0x33, "\u{8}", "⌘", "⌘⌫"),
            (0x30, "\t", "⌃⇧", "⌃⇧⇥"),
            (0x31, " ", "⌃", "⌃Space"),
            (0x7E, "\u{1E}", "⌥", "⌥↑"),
        ] {
            let held = ['⌃', '⌥', '⇧', '⌘'].map(|sign| held.contains(sign));
            assert_eq!(keys_pressed(code, typed, held), keys);
        }
        // They are those of the labels that the interface shows.
        for (code, held, command) in [
            (0x33, [false, false, false, true], Command::DeleteLine),
            (0x30, [false, true, false, false], Command::OtherSide),
            (0x31, [true, false, false, false], Command::CompleteWord),
            (0x7D, [true, true, true, false], Command::NextChange),
        ] {
            let label = crate::menu::shortcut_label(command);
            assert_eq!(Some(keys_pressed(code, "", held).as_str()), label);
        }
    }

    #[test]
    fn a_terminal_gets_the_keys_that_a_program_can_know() {
        let what = |code: u16, held: &str| {
            let modifiers = Modifiers {
                shift: held.contains('⇧'),
                control: held.contains('⌃'),
                alt: held.contains('⌥'),
            };
            raw(code, held.contains('⌘'), modifiers)
        };
        // kVK_ANSI_C, with Control the sign that ends a program, and with ⌘ the
        // copy of the window.
        assert_eq!(what(0x08, ""), Raw::Text);
        assert_eq!(what(0x08, "⌥"), Raw::Text);
        assert_eq!(what(0x08, "⌃"), Raw::Control);
        assert_eq!(what(0x08, "⌃⇧"), Raw::Control);
        assert_eq!(what(0x08, "⌘"), Raw::Window);
        for (code, key) in [
            (0x24, Key::Enter),
            (0x4C, Key::Enter),
            (0x30, Key::Tab),
            (0x33, Key::Backspace),
            (0x35, Key::Escape),
            (0x75, Key::Delete),
            (0x7E, Key::Up),
            (0x7A, Key::Function(1)),
            (0x61, Key::Function(6)),
            (0x6F, Key::Function(12)),
        ] {
            assert_eq!(what(code, ""), Raw::Key(key), "{key:?}");
            assert_eq!(what(code, "⇧"), Raw::Key(key), "{key:?}");
            assert_eq!(what(code, "⌘⇧"), Raw::Window, "{key:?}");
        }
        // Words and lines, as in every text of the system.
        assert_eq!(what(0x7B, "⌥"), Raw::Key(Key::Left));
        assert_eq!(what(0x7B, "⌘"), Raw::Sign('\u{1}'));
        assert_eq!(what(0x7C, "⌘"), Raw::Sign('\u{5}'));
        assert_eq!(what(0x7C, "⌘⇧"), Raw::Window);
        // What switches and hides the terminals, and the size of the text.
        assert_eq!(what(0x30, "⌃"), Raw::Window);
        assert_eq!(what(0x30, "⌃⇧"), Raw::Window);
        assert_eq!(what(0x6F, "⌥"), Raw::Window);
        assert_eq!(what(0x2F, "⌃⇧"), Raw::Window);
        assert_eq!(what(0x2F, "⌃"), Raw::Control);
    }
}
