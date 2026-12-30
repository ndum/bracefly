//! What a program in a terminal writes, taken apart: text, control characters
//! and control sequences. The states are those of the parser of Paul Williams
//! for the terminals of DEC, with UTF-8 in the place of their character sets.
//!
//! The bytes come in portions that end anywhere, also inside a sequence or a
//! character.

use std::str;

/// What the parts of the output are handed to.
pub(super) trait Actions {
    /// Characters that show, at least one.
    fn print(&mut self, text: &str);
    /// A control character.
    fn control(&mut self, byte: u8);
    /// A sequence of an escape and `last`, with `between` before that, which
    /// is zero when there is nothing.
    fn escape(&mut self, between: u8, last: u8);
    /// A control sequence that ends in `last`.
    fn sequence(&mut self, sequence: &Sequence, last: u8);
    /// A command to the terminal as a whole, such as a title.
    fn command(&mut self, text: &[u8]);
}

/// How many numbers of a sequence count.
const MOST_NUMBERS: usize = 32;
/// How many bytes of a command are kept. A longer one is none for a terminal
/// that knows no pictures.
const LONGEST_COMMAND: usize = 4096;
/// The escape, and the two characters that end a sequence at any place.
const ESCAPE: u8 = 0x1B;
const CANCEL: u8 = 0x18;
const SUBSTITUTE: u8 = 0x1A;
/// The bell, which ends a command.
const BELL: u8 = 0x07;
/// The delete character, which means nothing in the output.
const DELETE: u8 = 0x7F;

/// The numbers of a control sequence and the characters beside them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Sequence {
    /// One of `<=>?`, by which a terminal tells its own sequences from those of
    /// the standard; zero for one of those.
    pub(super) mark: u8,
    /// The character between the numbers and the last one; zero for none.
    pub(super) between: u8,
    numbers: [u16; MOST_NUMBERS],
    count: usize,
    /// The numbers that a colon stands before, one bit for each.
    joined: u32,
    /// Whether more stands there than a sequence can have, so that it means
    /// nothing.
    is_broken: bool,
}

impl Sequence {
    /// Number `index`; `usual` when it is not there or zero.
    pub(super) fn or(&self, index: usize, usual: u16) -> u16 {
        match self.numbers[..self.count].get(index) {
            None | Some(0) => usual,
            Some(number) => *number,
        }
    }

    /// Number `index` as a count of steps, at least one.
    pub(super) fn steps(&self, index: usize) -> usize {
        usize::from(self.or(index, 1))
    }

    /// Every number; one that is left out counts as zero, and a sequence
    /// without any has a zero.
    pub(super) fn numbers(&self) -> &[u16] {
        &self.numbers[..self.count.max(1)]
    }

    /// Whether a colon joins number `index` to the one before.
    pub(super) const fn is_joined(&self, index: usize) -> bool {
        index < MOST_NUMBERS && self.joined >> index & 1 == 1
    }

    fn digit(&mut self, digit: u8) {
        if self.count == 0 {
            self.count = 1;
        }
        if let Some(number) = self.numbers.get_mut(self.count - 1) {
            *number = number.saturating_mul(10).saturating_add(u16::from(digit));
        }
    }

    fn next(&mut self, is_joined: bool) {
        self.count = self.count.max(1);
        if self.count < MOST_NUMBERS {
            self.joined |= u32::from(is_joined) << self.count;
            self.count += 1;
        } else {
            self.is_broken = true;
        }
    }
}

/// What the parser is in the middle of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Text.
    #[default]
    Ground,
    /// Behind an escape.
    Escape,
    /// In a control sequence.
    Sequence,
    /// In a command to the terminal.
    Command,
    /// In a string that this terminal has no use for.
    Skipped,
}

/// The parser.
#[derive(Debug, Default)]
pub(super) struct Parser {
    state: State,
    /// The character between an escape and the last one.
    between: u8,
    sequence: Sequence,
    command: Vec<u8>,
    /// Whether an escape in a command or a string may be the start of its end.
    may_end: bool,
    /// The first bytes of a character whose last ones have not come yet.
    cut: [u8; 4],
    cut_length: usize,
}

impl Parser {
    /// Takes `bytes` apart and hands the parts to `actions`.
    pub(super) fn feed(&mut self, mut bytes: &[u8], actions: &mut impl Actions) {
        while let Some(&byte) = bytes.first() {
            if self.state == State::Ground && !is_control(byte) {
                let length = bytes.iter().position(|byte| is_control(*byte));
                let (text, rest) = bytes.split_at(length.unwrap_or(bytes.len()));
                self.text(text, actions);
                bytes = rest;
                continue;
            }
            if self.cut_length > 0 {
                self.drop_cut(actions);
            }
            self.byte(byte, actions);
            bytes = &bytes[1..];
        }
    }

    /// Characters without control characters among them; what is no UTF-8
    /// shows as U+FFFD.
    fn text(&mut self, mut bytes: &[u8], actions: &mut impl Actions) {
        // The rest of a character that the last portion cut.
        while self.cut_length > 0 && !bytes.is_empty() {
            self.cut[self.cut_length] = bytes[0];
            let known = &self.cut[..=self.cut_length];
            match str::from_utf8(known) {
                Ok(character) => {
                    actions.print(character);
                    self.cut_length = 0;
                }
                Err(error) if error.error_len().is_none() => self.cut_length += 1,
                Err(_) => {
                    // The new byte does not belong to it.
                    self.drop_cut(actions);
                    break;
                }
            }
            bytes = &bytes[1..];
        }
        while !bytes.is_empty() {
            let error = match str::from_utf8(bytes) {
                Ok(text) => {
                    actions.print(text);
                    return;
                }
                Err(error) => error,
            };
            let (valid, rest) = bytes.split_at(error.valid_up_to());
            if let Ok(valid) = str::from_utf8(valid)
                && !valid.is_empty()
            {
                actions.print(valid);
            }
            let Some(length) = error.error_len() else {
                self.cut[..rest.len()].copy_from_slice(rest);
                self.cut_length = rest.len();
                return;
            };
            actions.print("\u{FFFD}");
            bytes = &rest[length..];
        }
    }

    /// Shows a sign for a character whose last bytes never came.
    fn drop_cut(&mut self, actions: &mut impl Actions) {
        self.cut_length = 0;
        actions.print("\u{FFFD}");
    }

    /// One byte that is no text.
    fn byte(&mut self, byte: u8, actions: &mut impl Actions) {
        match self.state {
            State::Command | State::Skipped => return self.string(byte, actions),
            State::Ground | State::Escape | State::Sequence => {}
        }
        match byte {
            ESCAPE => self.begin(State::Escape),
            CANCEL | SUBSTITUTE => self.state = State::Ground,
            // A control character counts also in the middle of a sequence.
            0..0x20 => actions.control(byte),
            DELETE => {}
            _ if self.state == State::Sequence => self.in_sequence(byte, actions),
            _ => self.behind_escape(byte, actions),
        }
    }

    fn begin(&mut self, state: State) {
        self.state = state;
        self.between = 0;
        self.may_end = false;
        match state {
            State::Sequence => self.sequence = Sequence::default(),
            State::Command => self.command.clear(),
            State::Ground | State::Escape | State::Skipped => {}
        }
    }

    fn behind_escape(&mut self, byte: u8, actions: &mut impl Actions) {
        match byte {
            0x20..=0x2F => self.between = byte,
            b'[' if self.between == 0 => self.begin(State::Sequence),
            b']' if self.between == 0 => self.begin(State::Command),
            // The strings of devices, of programs and of nobody.
            b'P' | b'X' | b'^' | b'_' if self.between == 0 => self.begin(State::Skipped),
            _ => {
                self.state = State::Ground;
                // A byte beyond ASCII belongs to no sequence.
                if byte.is_ascii() {
                    actions.escape(self.between, byte);
                }
            }
        }
    }

    fn in_sequence(&mut self, byte: u8, actions: &mut impl Actions) {
        let sequence = &mut self.sequence;
        let is_behind = sequence.between != 0;
        match byte {
            b'0'..=b'9' if !is_behind => sequence.digit(byte - b'0'),
            b';' | b':' if !is_behind => sequence.next(byte == b':'),
            b'<'..=b'?' if sequence.count == 0 && sequence.mark == 0 && !is_behind => {
                sequence.mark = byte;
            }
            0x20..=0x2F if !is_behind => sequence.between = byte,
            0x40..=0x7E => {
                self.state = State::Ground;
                if !self.sequence.is_broken {
                    actions.sequence(&self.sequence, byte);
                }
            }
            _ => sequence.is_broken = true,
        }
    }

    /// A byte of a command or of a string, which ends with a bell or with an
    /// escape and a backslash. Any other escape ends it too and begins
    /// something new, as when the program was stopped in the middle of it.
    fn string(&mut self, byte: u8, actions: &mut impl Actions) {
        if std::mem::take(&mut self.may_end) {
            self.end_string(actions);
            self.begin(State::Escape);
            if byte != b'\\' {
                self.byte(byte, actions);
            } else {
                self.state = State::Ground;
            }
            return;
        }
        match byte {
            ESCAPE => self.may_end = true,
            BELL if self.state == State::Command => {
                self.end_string(actions);
                self.state = State::Ground;
            }
            CANCEL | SUBSTITUTE => self.state = State::Ground,
            _ if self.state == State::Command && self.command.len() <= LONGEST_COMMAND => {
                self.command.push(byte);
            }
            _ => {}
        }
    }

    fn end_string(&mut self, actions: &mut impl Actions) {
        if self.state == State::Command && self.command.len() <= LONGEST_COMMAND {
            actions.command(&self.command);
        }
    }
}

const fn is_control(byte: u8) -> bool {
    byte < 0x20 || byte == DELETE
}

#[cfg(test)]
mod tests {
    use super::{Actions, LONGEST_COMMAND, MOST_NUMBERS, Parser, Sequence};

    /// What came, one line for each part, with the neighbours of a text
    /// joined.
    #[derive(Debug, Default, PartialEq)]
    struct Heard(Vec<String>);

    impl Actions for Heard {
        fn print(&mut self, text: &str) {
            assert!(!text.is_empty());
            match self.0.last_mut().filter(|last| last.starts_with("text ")) {
                Some(last) => last.push_str(text),
                None => self.0.push(format!("text {text}")),
            }
        }

        fn control(&mut self, byte: u8) {
            self.0.push(format!("control {byte}"));
        }

        fn escape(&mut self, between: u8, last: u8) {
            let between = char::from(between);
            let last = char::from(last);
            self.0
                .push(format!("escape {between}{last}").replace('\0', ""));
        }

        fn sequence(&mut self, sequence: &Sequence, last: u8) {
            let numbers = sequence.numbers().iter().enumerate();
            let numbers = numbers.map(|(index, number)| {
                let sign = if sequence.is_joined(index) { ":" } else { ";" };
                format!("{}{number}", if index == 0 { "" } else { sign })
            });
            let [mark, between, last] = [sequence.mark, sequence.between, last].map(char::from);
            let text = format!("{mark}{}{between}{last}", numbers.collect::<String>());
            self.0.push(format!("sequence {}", text.replace('\0', "")));
        }

        fn command(&mut self, text: &[u8]) {
            let text = String::from_utf8_lossy(text);
            self.0.push(format!("command {text}"));
        }
    }

    /// What a parser hears that gets `bytes` in portions of `size`.
    fn heard_in(bytes: &[u8], size: usize) -> Vec<String> {
        let (mut parser, mut heard) = (Parser::default(), Heard::default());
        for part in bytes.chunks(size) {
            parser.feed(part, &mut heard);
        }
        heard.0
    }

    /// The same, which does not depend on where the portions end.
    fn heard(bytes: &[u8]) -> Vec<String> {
        let whole = heard_in(bytes, usize::MAX);
        for size in 1..9 {
            assert_eq!(heard_in(bytes, size), whole, "in portions of {size}");
        }
        whole
    }

    #[test]
    fn text_and_control_characters_come_apart() {
        assert_eq!(
            heard("ab\r\n\u{E4}\u{65E5}\u{1F600}\tc\u{7F}d".as_bytes()),
            [
                "text ab",
                "control 13",
                "control 10",
                "text \u{E4}\u{65E5}\u{1F600}",
                "control 9",
                "text cd",
            ]
        );
    }

    #[test]
    fn what_is_no_utf_8_shows_as_a_sign_and_takes_nothing_with_it() {
        for (bytes, expected) in [
            (&b"a\xFFb"[..], "text a\u{FFFD}b"),
            (b"a\xC3b", "text a\u{FFFD}b"),
            (b"\xF0\x9F\x98x", "text \u{FFFD}x"),
            (b"\x80\xC3\xA4", "text \u{FFFD}\u{E4}"),
            // An overlong form and a half of a surrogate pair.
            (b"\xC0\xAF.", "text \u{FFFD}\u{FFFD}."),
            (b"\xED\xA0\x80.", "text \u{FFFD}\u{FFFD}\u{FFFD}."),
        ] {
            assert_eq!(heard(bytes), [expected], "{bytes:?}");
        }
        // A control character comes before the character is whole.
        assert_eq!(heard(b"\xE2\x82\r"), ["text \u{FFFD}", "control 13"]);
    }

    #[test]
    fn sequences_have_numbers_and_marks() {
        for (bytes, expected) in [
            (&b"\x1B[m"[..], "sequence 0m"),
            (b"\x1B[1;31m", "sequence 1;31m"),
            (b"\x1B[;5H", "sequence 0;5H"),
            (b"\x1B[5;H", "sequence 5;0H"),
            (b"\x1B[?25l", "sequence ?25l"),
            (b"\x1B[?1;2$p", "sequence ?1;2$p"),
            (b"\x1B[4 q", "sequence 4 q"),
            (b"\x1B[38:2::1:2:3m", "sequence 38:2:0:1:2:3m"),
            (b"\x1B[99999C", "sequence 65535C"),
            (b"\x1B7", "escape 7"),
            (b"\x1B(0", "escape (0"),
        ] {
            assert_eq!(heard(bytes), [expected], "{bytes:?}");
        }
        // A missing number is the usual one, and so is a zero.
        let mut sequence = Sequence::default();
        assert_eq!((sequence.or(0, 7), sequence.steps(3)), (7, 1));
        sequence.digit(0);
        sequence.next(false);
        sequence.digit(4);
        assert_eq!((sequence.or(0, 1), sequence.or(1, 1)), (1, 4));
        assert_eq!(sequence.numbers(), [0, 4]);
    }

    #[test]
    fn a_sequence_can_be_cut_off_or_hold_a_control_character() {
        // The line feed counts, and the sequence goes on behind it.
        assert_eq!(heard(b"\x1B[3\n1m"), ["control 10", "sequence 31m"]);
        // An escape in the middle begins another one, and CAN ends it.
        assert_eq!(heard(b"\x1B[3\x1B[4m"), ["sequence 4m"]);
        assert_eq!(heard(b"\x1B[3\x184m"), ["text 4m"]);
        assert_eq!(heard(b"\x1B\x1A4"), ["text 4"]);
        // What no sequence can be is skipped up to its end.
        for bytes in [&b"\x1B[1?2mx"[..], b"\x1B[1 2mx", b"\x1B[1 !qx"] {
            assert_eq!(heard(bytes), ["text x"], "{bytes:?}");
        }
        let long = format!("\u{1B}[{}mx", "1;".repeat(MOST_NUMBERS));
        assert_eq!(heard(long.as_bytes()), ["text x"]);
        let full = format!("\u{1B}[{}1mx", "1;".repeat(MOST_NUMBERS - 1));
        assert_eq!(heard(full.as_bytes()).len(), 2);
    }

    #[test]
    fn a_command_ends_with_a_bell_or_its_own_sign() {
        for end in ["\u{7}", "\u{1B}\\"] {
            let text = format!("a\u{1B}]0;Caf\u{E9} 1{end}b");
            assert_eq!(
                heard(text.as_bytes()),
                ["text a", "command 0;Caf\u{E9} 1", "text b"]
            );
        }
        // One that another sequence cuts off still counts, and so does that.
        assert_eq!(heard(b"\x1B]0;a\x1B[1m"), ["command 0;a", "sequence 1m"]);
        assert_eq!(heard(b"\x1B]0;a\x18b"), ["text b"]);
        // One that is too long means nothing and hides nothing.
        let long = format!("\u{1B}]52;{}\u{7}b", "x".repeat(LONGEST_COMMAND));
        assert_eq!(heard_in(long.as_bytes(), 1000), ["text b"]);
    }

    #[test]
    fn strings_that_a_terminal_has_no_use_for_are_skipped() {
        for begin in ["P1$q", "_G", "^", "X"] {
            let text = format!("\u{1B}{begin}m x\u{7}\r\n\u{1B}\\b");
            assert_eq!(heard(text.as_bytes()), ["text b"], "{begin}");
        }
    }
}
