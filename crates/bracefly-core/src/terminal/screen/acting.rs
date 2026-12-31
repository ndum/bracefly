//! What the characters and the control sequences of a program do to the screen.

use std::fmt::Write as _;
use std::time::Instant;

use super::super::Between;
use super::super::parser::{Actions, Sequence};
use super::super::row::{Marks, Paint, Style};
use super::{Break, Cursor, Modes, MouseUse, Screen, Shape, tone_of};

impl Actions for Screen {
    fn print(&mut self, text: &str) {
        let has_lines = self.cursor.has_lines[self.cursor.set];
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let plain = rest.bytes().position(|byte| !byte.is_ascii());
            let plain = plain.unwrap_or(rest.len());
            if plain > 0 && !has_lines {
                let (now, later) = rest.split_at(plain);
                self.write(now.as_bytes());
                rest = later;
            } else {
                self.put(if has_lines { line_sign(first) } else { first });
                rest = &rest[first.len_utf8()..];
            }
        }
        self.last = text.chars().next_back();
    }

    fn control(&mut self, byte: u8) {
        match byte {
            0x08 => self.go_by(0, -1),
            b'\t' => self.tab(1),
            b'\n' | 0x0B | 0x0C => {
                let has_returned = self.breaks == Break::Returned && self.cursor.column == 0;
                self.line_feed();
                self.breaks = if has_returned {
                    Break::Below(self.cursor.row)
                } else {
                    Break::None
                };
                if self.modes.returns {
                    self.cursor.column = 0;
                }
            }
            b'\r' => {
                self.breaks = if self.between == Between::OldConsole && self.cursor.is_behind {
                    Break::Returned
                } else {
                    Break::None
                };
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            0x0E => self.cursor.set = 1,
            0x0F => self.cursor.set = 0,
            // The bell among them: this terminal is a quiet one.
            _ => {}
        }
    }

    fn escape(&mut self, between: u8, last: u8) {
        match (between, last) {
            (0, b'7') => self.keep_cursor(),
            (0, b'8') => self.give_cursor_back(),
            (0, b'D') => self.line_feed(),
            (0, b'E') => {
                self.line_feed();
                self.cursor.column = 0;
            }
            (0, b'H') => self.stops[self.cursor.column] = true,
            (0, b'M') => self.reverse_line_feed(),
            (0, b'Z') => self.answer(ABOUT),
            (0, b'c') => self.reset(),
            (b'(', set) => self.cursor.has_lines[0] = set == b'0',
            (b')', set) => self.cursor.has_lines[1] = set == b'0',
            (b'#', b'8') => {
                for row in &mut self.rows {
                    row.clear(Style::default());
                    row.write(0, &vec![b'E'; self.columns], Style::default());
                }
            }
            _ => {}
        }
    }

    fn sequence(&mut self, sequence: &Sequence, last: u8) {
        let signed = |index: usize| isize::try_from(sequence.steps(index)).unwrap_or(isize::MAX);
        let place = |index: usize| sequence.steps(index) - 1;
        let part = sequence.or(0, 0);
        let style = self.cursor.style;
        match (sequence.mark, sequence.between, last) {
            (0, 0, b'@') => {
                let column = self.cursor.column;
                self.row().insert(column, sequence.steps(0), style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'A') => self.go_by(-signed(0), 0),
            (0, 0, b'B' | b'e') => self.go_by(signed(0), 0),
            (0, 0, b'C' | b'a') => self.go_by(0, signed(0)),
            (0, 0, b'D') => self.go_by(0, -signed(0)),
            (0, 0, b'E') => {
                self.go_by(signed(0), 0);
                self.cursor.column = 0;
            }
            (0, 0, b'F') => {
                self.go_by(-signed(0), 0);
                self.cursor.column = 0;
            }
            (0, 0, b'G' | b'`') => {
                self.cursor.column = place(0).min(self.columns - 1);
                self.cursor.is_behind = false;
            }
            (0, 0, b'H' | b'f') => self.go_to(place(0), place(1)),
            (0, 0, b'I') => self.tab(sequence.steps(0)),
            (0 | b'?', 0, b'J') => self.erase_in_screen(part),
            (0 | b'?', 0, b'K') => self.erase_in_line(part),
            (0, 0, b'L') if self.region.contains(&self.cursor.row) => {
                self.scroll_down(self.cursor.row, sequence.steps(0));
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            (0, 0, b'M') if self.region.contains(&self.cursor.row) => {
                self.take_lines(self.cursor.row, sequence.steps(0));
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            (0, 0, b'P') => {
                let column = self.cursor.column;
                self.row().remove(column, sequence.steps(0), style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'S') => self.scroll_up(sequence.steps(0)),
            (0, 0, b'T') => self.scroll_down(self.region.start, sequence.steps(0)),
            (0, 0, b'X') => {
                let column = self.cursor.column;
                let end = column.saturating_add(sequence.steps(0));
                self.row().erase(column..end, style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'Z') => self.tab_back(sequence.steps(0)),
            (0, 0, b'b') => {
                // Programs repeat a character within its line.
                let most = self.columns;
                if let Some(last) = self.last {
                    let text = last.to_string().repeat(sequence.steps(0).min(most));
                    self.print(&text);
                }
            }
            (0, 0, b'c') if part == 0 => self.answer(ABOUT),
            (b'>', 0, b'c') if part == 0 => self.answer(ABOUT_MORE),
            (0, 0, b'd') => {
                let column = self.cursor.column;
                self.go_to(place(0), column);
            }
            (0, 0, b'g') => match part {
                0 => self.stops[self.cursor.column] = false,
                3 => self.stops.fill(false),
                _ => {}
            },
            (0, 0, b'h' | b'l') => {
                for number in sequence.numbers() {
                    match number {
                        4 => self.modes.inserts = last == b'h',
                        20 => self.modes.returns = last == b'h',
                        _ => {}
                    }
                }
            }
            (b'?', 0, b'h' | b'l') => {
                for number in sequence.numbers() {
                    self.switch(*number, last == b'h');
                }
            }
            (0, 0, b'm') => self.change_style(sequence),
            (0, 0, b'n') if part == 5 => self.answer("\x1B[0n"),
            (0 | b'?', 0, b'n') if part == 6 => {
                let Cursor { row, column, .. } = self.cursor;
                let first = if self.modes.from_region {
                    self.region.start
                } else {
                    0
                };
                let mark = if sequence.mark == 0 { "" } else { "?" };
                let row = (row + 1).saturating_sub(first);
                self.answer(&format!("\x1B[{mark}{row};{}R", column + 1));
            }
            (0, b'!', b'p') => {
                self.modes = Modes {
                    mouse: self.modes.mouse,
                    has_wide_mouse: self.modes.has_wide_mouse,
                    ..Modes::default()
                };
                self.region = 0..self.rows.len();
                self.cursor.style = Style::default();
                self.cursor.has_lines = [false; 2];
                self.cursor.set = 0;
                self.kept[usize::from(self.is_second)] = (Cursor::default(), false);
            }
            (b'?', b'$', b'p') => {
                let state = match self.mode(part) {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                };
                self.answer(&format!("\x1B[?{part};{state}$y"));
            }
            (b'>', 0, b'q') if part == 0 && self.between != Between::OldConsole => {
                let version = crate::VERSION;
                self.answer(&format!("\x1BP>|Bracefly {version}\x1B\\"));
            }
            (0, b' ', b'q') => {
                self.shape = match part {
                    1 | 2 => Shape::Block,
                    3 | 4 => Shape::Underline,
                    5 | 6 => Shape::Bar,
                    _ => Shape::Usual,
                }
            }
            (0, 0, b'r') => {
                let rows = self.rows.len();
                let (start, end) = (place(0), usize::from(sequence.or(1, u16::MAX)).min(rows));
                if start + 1 < end {
                    self.region = start..end;
                    self.go_to(0, 0);
                }
            }
            (0, 0, b's') => self.keep_cursor(),
            (0, 0, b'u') => self.give_cursor_back(),
            (0, 0, b't') if part == 18 => {
                let (rows, columns) = (self.rows.len(), self.columns);
                self.answer(&format!("\x1B[8;{rows};{columns}t"));
            }
            _ => {}
        }
    }

    /// Answers a program that asks for a colour, by which it learns whether the
    /// ground is light or dark. Everything else is about the window, which is
    /// the editor's.
    fn command(&mut self, text: &[u8]) {
        let Ok(text) = str::from_utf8(text) else {
            return;
        };
        let mut parts = text.split(';');
        let number = parts.next().unwrap_or_default();
        let tones = &self.tones;
        match number {
            "4" => {
                let mut answer = String::new();
                while let (Some(index), Some("?")) = (parts.next(), parts.next()) {
                    if let Ok(index) = index.parse::<u8>() {
                        let tone = Self::tone(tone_of(tones, index));
                        let _ = write!(answer, "\x1B]4;{index};{tone}\x1B\\");
                    }
                }
                self.answer(&answer);
            }
            "10" | "11" | "12" if parts.next() == Some("?") => {
                let tone = Self::tone(match number {
                    "10" => tones.front,
                    "11" => tones.back,
                    _ => tones.cursor,
                });
                self.answer(&format!("\x1B]{number};{tone}\x1B\\"));
            }
            _ => {}
        }
    }
}

impl Screen {
    /// Switches the mode `number` of the terminal's own; what this one does
    /// not know stays without a trace.
    fn switch(&mut self, number: u16, is_on: bool) {
        let modes = &mut self.modes;
        let mouse = |kind: MouseUse| if is_on { kind } else { MouseUse::None };
        match number {
            1 => modes.has_own_arrows = is_on,
            5 => modes.is_reversed = is_on,
            6 => {
                modes.from_region = is_on;
                self.go_to(0, 0);
            }
            7 => modes.wraps = is_on,
            25 => modes.shows_cursor = is_on,
            47 | 1047 => self.show_second(is_on),
            1048 if is_on => self.keep_cursor(),
            1048 => self.give_cursor_back(),
            1049 if is_on && !self.is_second => {
                self.keep_cursor();
                self.show_second(true);
            }
            1049 if !is_on && self.is_second => {
                self.show_second(false);
                self.give_cursor_back();
            }
            1000 => modes.mouse = mouse(MouseUse::Buttons),
            1002 => modes.mouse = mouse(MouseUse::Drags),
            1003 => modes.mouse = mouse(MouseUse::Moves),
            1004 => modes.wants_focus = is_on,
            1006 => modes.has_wide_mouse = is_on,
            1007 => modes.wheel_is_arrows = is_on,
            // The old console would drop the marks and hand on the text without them.
            2004 => modes.marks_pasted = is_on && self.between != Between::OldConsole,
            2026 => self.held = is_on.then(Instant::now),
            _ => {}
        }
    }

    /// Whether the mode `number` is on; `None` for one that is not known.
    fn mode(&self, number: u16) -> Option<bool> {
        let modes = &self.modes;
        Some(match number {
            1 => modes.has_own_arrows,
            5 => modes.is_reversed,
            6 => modes.from_region,
            7 => modes.wraps,
            25 => modes.shows_cursor,
            47 | 1047 | 1049 => self.is_second,
            1000 => modes.mouse == MouseUse::Buttons,
            1002 => modes.mouse == MouseUse::Drags,
            1003 => modes.mouse == MouseUse::Moves,
            1004 => modes.wants_focus,
            1006 => modes.has_wide_mouse,
            1007 => modes.wheel_is_arrows,
            2004 => modes.marks_pasted,
            2026 => self.is_held(),
            _ => return None,
        })
    }

    fn answer(&mut self, text: &str) {
        self.answers.extend_from_slice(text.as_bytes());
    }

    /// Changes the look of the characters that come next.
    fn change_style(&mut self, sequence: &Sequence) {
        let numbers = sequence.numbers();
        let style = &mut self.cursor.style;
        let mut index = 0;
        while let Some(number) = numbers.get(index).copied() {
            // The numbers behind colons belong to the one before them.
            let start = index;
            index += 1;
            while sequence.is_joined(index) && index < numbers.len() {
                index += 1;
            }
            let own = &numbers[start + 1..index];
            let marks = &mut style.marks;
            match number {
                0 => *style = Style::default(),
                1 => marks.set(Marks::BOLD, true),
                2 => marks.set(Marks::FAINT, true),
                4 => marks.set(Marks::UNDERLINED, own.first() != Some(&0)),
                7 => marks.set(Marks::REVERSED, true),
                8 => marks.set(Marks::HIDDEN, true),
                9 => marks.set(Marks::STRUCK, true),
                21 => marks.set(Marks::UNDERLINED, true),
                22 => {
                    marks.set(Marks::BOLD, false);
                    marks.set(Marks::FAINT, false);
                }
                24 => marks.set(Marks::UNDERLINED, false),
                27 => marks.set(Marks::REVERSED, false),
                28 => marks.set(Marks::HIDDEN, false),
                29 => marks.set(Marks::STRUCK, false),
                30..=37 => style.front = named(number - 30),
                39 => style.front = Paint::Usual,
                40..=47 => style.back = named(number - 40),
                49 => style.back = Paint::Usual,
                90..=97 => style.front = named(number - 90 + 8),
                100..=107 => style.back = named(number - 100 + 8),
                38 | 48 | 58 => {
                    let paint = if own.is_empty() {
                        let (paint, taken) = mixed(&numbers[index..]);
                        index += taken;
                        paint
                    } else {
                        // Between colons the name of a space can stand before
                        // the three parts.
                        let own = match own {
                            [2, _, parts @ ..] if parts.len() >= 3 => &[&[2], parts].concat(),
                            _ => own,
                        };
                        mixed(own).0
                    };
                    match (number, paint) {
                        (38, Some(paint)) => style.front = paint,
                        (48, Some(paint)) => style.back = paint,
                        // An underline has the colour of its character.
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    /// A colour as an answer: each part with four digits.
    fn tone(tone: [u8; 3]) -> String {
        let [red, green, blue] = tone.map(|part| format!("{part:02x}{part:02x}"));
        format!("rgb:{red}/{green}/{blue}")
    }
}

/// The colour with the number `number` among those with a name.
fn named(number: u16) -> Paint {
    Paint::Numbered(u8::try_from(number).unwrap_or_default())
}

/// The colour that `numbers` tell behind a 38 or a 48, and how many of them
/// that takes.
fn mixed(numbers: &[u16]) -> (Option<Paint>, usize) {
    let part = |number: u16| u8::try_from(number).ok();
    match *numbers {
        [5, number, ..] => (part(number).map(Paint::Numbered), 2),
        [2, red, green, blue, ..] => {
            let parts = part(red).zip(part(green)).zip(part(blue));
            (parts.map(|((r, g), b)| Paint::Mixed(r, g, b)), 4)
        }
        _ => (None, numbers.len()),
    }
}

/// The sign that `character` stands for in the set with the lines, which
/// older programs draw their boxes with.
const fn line_sign(character: char) -> char {
    match character {
        '`' => '\u{25C6}',
        'a' => '\u{2592}',
        'f' => '\u{B0}',
        'g' => '\u{B1}',
        'j' => '\u{2518}',
        'k' => '\u{2510}',
        'l' => '\u{250C}',
        'm' => '\u{2514}',
        'n' => '\u{253C}',
        'o' => '\u{23BA}',
        'p' => '\u{23BB}',
        'q' => '\u{2500}',
        'r' => '\u{23BC}',
        's' => '\u{23BD}',
        't' => '\u{251C}',
        'u' => '\u{2524}',
        'v' => '\u{2534}',
        'w' => '\u{252C}',
        'x' => '\u{2502}',
        'y' => '\u{2264}',
        'z' => '\u{2265}',
        '{' => '\u{3C0}',
        '|' => '\u{2260}',
        '}' => '\u{A3}',
        '~' => '\u{B7}',
        other => other,
    }
}

/// What the terminal says it is: one with the sequences of the VT220 and with
/// colours.
const ABOUT: &str = "\x1B[?62;22c";

/// And which version of that, as xterm says it, by which programs tell what
/// they can use of the mouse.
const ABOUT_MORE: &str = "\x1B[>0;276;0c";
