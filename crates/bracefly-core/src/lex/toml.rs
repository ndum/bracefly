//! The lexer of TOML: table headers as keywords, keys as properties, strings
//! with their escapes, numbers, dates and times as numbers, `true` and `false`
//! as keywords, and comments. Multi-line strings and arrays or inline tables
//! that span lines are kept in the state.

use super::Tokens;
use super::scan::{mark_quoted, quoted_end, skip_blanks};
use crate::theme::TokenKind;

/// The bits of the state that tell a line starting inside a multi-line
/// string.
const STRING: u32 = 0b11;
/// Inside `"""`.
const IN_BASIC: u32 = 1;
/// Inside `'''`.
const IN_LITERAL: u32 = 2;
/// Where the depth of open brackets starts, eight bits.
const DEPTH: u32 = 2;

/// Whether `byte` may be part of a bare key.
const fn is_bare(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut depth = (state[0] >> DEPTH) & 0xff;
    let mut at = 0;
    let pending = state[0] & STRING;
    if pending != 0 {
        let basic = pending == IN_BASIC;
        let quote: &[u8] = if basic { b"\"\"\"" } else { b"'''" };
        let (end, closed) = multi_end(bytes, 0, quote, basic);
        mark_quoted(text, base, 0..end, TokenKind::String, basic, tokens);
        if !closed {
            return;
        }
        at = end;
    }
    if pending == 0 && depth == 0 {
        // A table header at the start of a line outside brackets.
        let start = skip_blanks(bytes, 0);
        if bytes.get(start) == Some(&b'[') {
            let end = header_end(bytes, start);
            tokens.span(base + start..base + end, TokenKind::Keyword);
            at = end;
        }
    }
    let mut string = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match byte {
            b'#' => {
                tokens.span(base + at..base + bytes.len(), TokenKind::Comment);
                break;
            }
            b'"' | b'\'' => {
                let basic = byte == b'"';
                let triple: &[u8] = if basic { b"\"\"\"" } else { b"'''" };
                if bytes[at..].starts_with(triple) {
                    let (end, closed) = multi_end(bytes, at + 3, triple, basic);
                    mark_quoted(text, base, at..end, TokenKind::String, basic, tokens);
                    at = end;
                    if !closed {
                        string = if basic { IN_BASIC } else { IN_LITERAL };
                    }
                } else if let Some(end) = key_end(bytes, at) {
                    mark_key(text, base, at..end, tokens);
                    at = end;
                } else {
                    let (end, _) = quoted_end(bytes, at + 1, &[byte], basic);
                    mark_quoted(text, base, at..end, TokenKind::String, basic, tokens);
                    at = end;
                }
            }
            b'[' | b'{' => {
                depth = (depth + 1).min(0xff);
                at += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            _ if is_bare(byte) || byte == b'+' => {
                if let Some(end) = key_end(bytes, at) {
                    mark_key(text, base, at..end, tokens);
                    at = end;
                    continue;
                }
                // A value: a number, a date or time, or a word.
                let end = super::scan::run_end(bytes, at, |byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'+' | b'-')
                });
                let word = &text[at..end];
                let digits = word.trim_start_matches(['+', '-']);
                let kind = if matches!(word, "true" | "false") {
                    TokenKind::Keyword
                } else if digits.starts_with(|character: char| character.is_ascii_digit())
                    || matches!(digits, "inf" | "nan")
                {
                    TokenKind::Number
                } else {
                    TokenKind::Text
                };
                tokens.span(base + at..base + end, kind);
                at = end.max(at + 1);
            }
            _ => at += 1,
        }
    }
    state[0] = string | (depth << DEPTH);
}

/// The end of a multi-line string whose inside starts at `from`: after its
/// closing three quotes and up to two quotes more, which belong to the
/// string; or the end of the line.
fn multi_end(bytes: &[u8], from: usize, quote: &[u8], escapes: bool) -> (usize, bool) {
    let (mut end, closed) = quoted_end(bytes, from, quote, escapes);
    if closed {
        let mut extra = 0;
        while extra < 2 && bytes.get(end) == Some(&quote[0]) {
            end += 1;
            extra += 1;
        }
    }
    (end, closed)
}

/// The end of a table header that starts at `start`: after its closing
/// bracket or brackets, skipping quoted keys, or the end of the line.
fn header_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => at = quoted_end(bytes, at + 1, b"\"", true).0,
            b'\'' => at = quoted_end(bytes, at + 1, b"'", false).0,
            b']' => {
                let mut end = at + 1;
                if bytes.get(end) == Some(&b']') {
                    end += 1;
                }
                return end;
            }
            b'#' => return at,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// If a key starts at `at`, bare, quoted or dotted, and an equals sign
/// follows it, the end of the key.
fn key_end(bytes: &[u8], at: usize) -> Option<usize> {
    let limit = super::scan::ahead(bytes, at);
    let mut end = at;
    loop {
        if end >= limit {
            return None;
        }
        end = match bytes.get(end) {
            Some(b'"') => quoted_end(bytes, end + 1, b"\"", true).0,
            Some(b'\'') => quoted_end(bytes, end + 1, b"'", false).0,
            Some(&byte) if is_bare(byte) => super::scan::run_end(bytes, end, is_bare),
            _ => return None,
        };
        let next = skip_blanks(bytes, end);
        match bytes.get(next) {
            Some(b'.') => end = skip_blanks(bytes, next + 1),
            Some(b'=') => return Some(end),
            _ => return None,
        }
    }
}

/// Marks the key in `range`: its parts as properties, the dots between them
/// as text.
fn mark_key(text: &str, base: usize, range: std::ops::Range<usize>, tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut at = range.start;
    while at < range.end {
        match bytes[at] {
            b'"' => {
                let (end, _) = quoted_end(bytes, at + 1, b"\"", true);
                mark_quoted(text, base, at..end, TokenKind::Property, true, tokens);
                at = end;
            }
            b'\'' => {
                let (end, _) = quoted_end(bytes, at + 1, b"'", false);
                tokens.span(base + at..base + end, TokenKind::Property);
                at = end;
            }
            byte if is_bare(byte) => {
                let end = super::scan::run_end(bytes, at, is_bare);
                tokens.span(base + at..base + end, TokenKind::Property);
                at = end;
            }
            _ => at += 1,
        }
    }
}
