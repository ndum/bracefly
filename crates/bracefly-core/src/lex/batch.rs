//! The lexer of the batch files of Windows: comments behind `rem` and `::`, labels as
//! functions, the words that steer a script as keywords, every other command and the
//! label that is called as calls, variables between `%` or `!` and those of `for` as
//! properties, strings and numbers. A caret takes the meaning from the sign behind it.
//! No line depends on the one before it, so there is no state.

use super::Tokens;
use super::scan::{number_end, run_end, skip_blanks};
use super::words::{Words, words};
use crate::theme::TokenKind;

/// The words that steer a script, with those of its conditions and loops.
pub(crate) static WORDS: Words = words!(
    "call cmdextversion defined do else endlocal equ errorlevel exist exit for geq goto gtr if \
     in leq lss neq not rem set setlocal shift"
);
/// The other commands that the shell has of its own or that come with the system.
pub(crate) static COMMANDS: Words = words!(
    "assoc break cd chcp chdir choice cls color copy date del dir echo erase find findstr ftype \
     md mkdir mklink more move path pause popd prompt pushd rd ren rename rmdir sort start time \
     timeout title type ver verify vol where xcopy"
);

/// What can stand at a place of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Command,
    /// A condition, or what a loop goes through; a command comes behind it.
    Condition,
    /// The label or the file that is called.
    Target,
    /// What a command is given.
    Argument,
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, _: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut at = skip_blanks(bytes, 0);
    if bytes.get(at) == Some(&b':') {
        let is_comment = bytes.get(at + 1) == Some(&b':');
        let kind = if is_comment {
            TokenKind::Comment
        } else {
            TokenKind::Function
        };
        tokens.span(base + at..base + bytes.len(), kind);
        return;
    }
    let mut place = Place::Command;
    // Between `for` and `do`, where brackets hold what the loop goes through.
    let mut loops = false;
    // The blocks that began on the line and go on.
    let mut blocks = 0_usize;
    while at < bytes.len() {
        let start = at;
        // Behind anything but a blank and a sign that opens something, a command is
        // given what follows.
        let mut next = match place {
            Place::Command | Place::Target => Place::Argument,
            other => other,
        };
        let kind = match bytes[at] {
            b' ' | b'\t' => {
                at += 1;
                next = place;
                None
            }
            b'^' => {
                at += 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
                None
            }
            b'"' => {
                at = quoted(text, base, at, tokens);
                None
            }
            b'%' | b'!' if let Some(end) = variable_end(bytes, at) => {
                at = end;
                Some(TokenKind::Property)
            }
            byte @ (b'@' | b'&' | b'|') => {
                at += 1;
                next = if byte == b'@' { place } else { Place::Command };
                None
            }
            b'(' if !loops && matches!(place, Place::Command | Place::Condition) => {
                at += 1;
                blocks += 1;
                next = Place::Command;
                None
            }
            b')' if !loops => {
                at += 1;
                let word = text[at..].trim_start().as_bytes().get(..4);
                let begins_other = word.is_some_and(|word| word.eq_ignore_ascii_case(b"else"));
                next = if blocks > 0 || begins_other || place == Place::Command {
                    Place::Command
                } else {
                    place
                };
                blocks = blocks.saturating_sub(1);
                None
            }
            b':' if place == Place::Target => {
                at = run_end(bytes, at + 1, is_in_word);
                Some(TokenKind::Call)
            }
            byte if byte.is_ascii_digit() => {
                at = number_end(bytes, at);
                // `2>` and `file1.txt` are none.
                let is_alone = start == 0 || !is_in_word(bytes[start - 1]);
                let is_whole = bytes.get(at).is_none_or(|next| !is_in_word(*next));
                (is_alone && is_whole).then_some(TokenKind::Number)
            }
            byte if is_in_word(byte) || byte == b'\\' => {
                at = run_end(bytes, at, |byte| {
                    is_in_word(byte) || matches!(byte, b'\\' | b':')
                });
                // `echo.` and `cd..` are the command alone.
                let name = run_end(&bytes[..at], start, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_'
                });
                let is_whole = bytes[name..at].iter().all(|byte| *byte == b'.');
                let word = &text[start..name];
                let is_word = is_whole && WORDS.has(word, true);
                let is_command = is_whole && COMMANDS.has(word, true);
                match place {
                    Place::Argument => None,
                    // `%1==start` compares.
                    Place::Condition if start > 0 && bytes[start - 1] == b'=' => None,
                    Place::Command | Place::Condition if is_word => {
                        at = name;
                        if word.eq_ignore_ascii_case("rem") {
                            tokens.span(base + start..base + bytes.len(), TokenKind::Comment);
                            return;
                        }
                        next = match word.to_ascii_lowercase().as_str() {
                            "if" | "for" => {
                                loops = word.eq_ignore_ascii_case("for");
                                Place::Condition
                            }
                            "do" | "else" => {
                                loops = false;
                                Place::Command
                            }
                            "call" | "goto" => Place::Target,
                            "endlocal" | "exit" | "set" | "setlocal" | "shift" => Place::Argument,
                            _ => Place::Condition,
                        };
                        Some(TokenKind::Keyword)
                    }
                    Place::Condition if is_command => {
                        at = name;
                        next = Place::Argument;
                        Some(TokenKind::Call)
                    }
                    Place::Condition => None,
                    Place::Command | Place::Target => {
                        if is_command {
                            at = name;
                        }
                        Some(TokenKind::Call)
                    }
                }
            }
            _ => {
                at += text[at..].chars().next().map_or(1, char::len_utf8);
                None
            }
        };
        if let Some(kind) = kind {
            tokens.span(base + start..base + at, kind);
        }
        place = next;
    }
}

const fn is_in_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-') || byte >= 0x80
}

/// Marks the string at `at` with the variables in it, and returns its end.
fn quoted(text: &str, base: usize, at: usize, tokens: &mut Tokens) -> usize {
    let bytes = text.as_bytes();
    let close = text[at + 1..].find('"').map(|close| at + 1 + close + 1);
    let end = close.unwrap_or(bytes.len());
    tokens.mark(base + at, TokenKind::String);
    let mut inside = at + 1;
    while inside < end {
        match variable_end(&bytes[..end], inside) {
            Some(stop) => {
                tokens.span(base + inside..base + stop, TokenKind::Property);
                tokens.mark(base + stop, TokenKind::String);
                inside = stop;
            }
            None => inside += 1,
        }
    }
    tokens.mark(base + end, TokenKind::Text);
    end
}

/// The end of the variable at `at`, if one is there: `%PATH%`, `%~dp0`, `%1`, `%%i`
/// and `!name!`.
fn variable_end(bytes: &[u8], at: usize) -> Option<usize> {
    let sign = bytes[at];
    if !matches!(sign, b'%' | b'!') {
        return None;
    }
    let next = *bytes.get(at + 1)?;
    if sign == b'%' {
        // What a script gets, and the variable of a loop.
        let from = if next == b'%' { at + 2 } else { at + 1 };
        let is_changed = bytes.get(from) == Some(&b'~');
        let from = from + usize::from(is_changed);
        let end = if is_changed {
            run_end(bytes, from, |byte| byte.is_ascii_alphanumeric())
        } else {
            from + 1
        };
        let is_one = bytes.get(from).is_some_and(|byte| match next {
            b'%' => byte.is_ascii_alphabetic(),
            _ => is_changed || byte.is_ascii_digit() || *byte == b'*',
        });
        if is_one {
            return Some(end);
        }
    }
    let is_name = |byte: &u8| !matches!(byte, b' ' | b'\t' | b'"' | b'%' | b'!' | b'<' | b'>');
    if !is_name(&next) {
        return None;
    }
    // `%name:~0,3%` and `%name:a=b%`
    let close = bytes[at + 1..].iter().position(|byte| *byte == sign)?;
    let name = &bytes[at + 1..at + 1 + close];
    let bare = name.split(|byte| *byte == b':').next().unwrap_or(name);
    bare.iter().all(is_name).then_some(at + close + 2)
}
