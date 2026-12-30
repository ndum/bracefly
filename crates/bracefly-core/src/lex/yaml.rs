//! The lexer of YAML: keys as properties, quoted strings with their escapes,
//! block scalars as strings, numbers, `true`, `false`, `null` and `~` as
//! keywords, anchors, aliases and tags as metadata, document markers as
//! keywords, directives as metadata, and comments.
//!
//! The state keeps a block scalar (`|` or `>`) with the indentation of its
//! parent, a quoted string that goes on in the next line, and the depth of
//! flow collections (`[`, `{`) that span lines.

use super::Tokens;
use super::scan::{mark_quoted, quoted_end, run_end};
use crate::theme::TokenKind;

/// The two bits of the mode at the start of a line.
const MODE: u32 = 0b11;
/// Inside a block scalar.
const BLOCK: u32 = 1;
/// Inside a double-quoted string.
const DOUBLE: u32 = 2;
/// Inside a single-quoted string.
const SINGLE: u32 = 3;
/// Where the indentation of a block scalar's parent starts, eight bits.
const PARENT: u32 = 2;
/// Where the depth of flow collections starts, eight bits.
const DEPTH: u32 = 10;

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut mode = state[0] & MODE;
    let parent = (state[0] >> PARENT) & 0xff;
    let mut depth = (state[0] >> DEPTH) & 0xff;
    let indent = run_end(bytes, 0, |byte| byte == b' ');
    let mut at = 0;
    match mode {
        BLOCK => {
            let blank = bytes.iter().all(|byte| matches!(byte, b' ' | b'\t'));
            if blank {
                return;
            }
            if indent > parent as usize {
                tokens.span(base + indent..base + bytes.len(), TokenKind::String);
                return;
            }
            mode = 0;
        }
        DOUBLE | SINGLE => {
            let (end, closed) = string_end(bytes, 0, mode == DOUBLE);
            mark_quoted(
                text,
                base,
                0..end,
                TokenKind::String,
                mode == DOUBLE,
                tokens,
            );
            if !closed {
                return;
            }
            mode = 0;
            at = end;
        }
        _ => {}
    }
    // Directives and document markers at the start of a line.
    if at == 0 && depth == 0 {
        if bytes.first() == Some(&b'%') {
            tokens.span(base..base + bytes.len(), TokenKind::Metadata);
            state[0] = depth << DEPTH;
            return;
        }
        if (bytes.starts_with(b"---") || bytes.starts_with(b"..."))
            && bytes.get(3).is_none_or(|byte| matches!(byte, b' ' | b'\t'))
        {
            tokens.span(base..base + 3, TokenKind::Keyword);
            at = 3;
        }
    }
    // The column of the node that a block scalar on this line belongs to.
    let mut node = indent;
    // Whether a value or an entry may start here, where `|` and `>` open a
    // block scalar.
    let mut value_start = true;
    let mut block = None;
    while at < bytes.len() {
        let byte = bytes[at];
        let after_blank = at == 0 || matches!(bytes[at - 1], b' ' | b'\t');
        match byte {
            b' ' | b'\t' => at += 1,
            b'#' if after_blank => {
                tokens.span(base + at..base + bytes.len(), TokenKind::Comment);
                break;
            }
            b'-' | b'?' | b':'
                if bytes
                    .get(at + 1)
                    .is_none_or(|next| matches!(next, b' ' | b'\t')) =>
            {
                // An entry of a sequence, a complex key, or the colon of a
                // mapping: a node may start after it.
                if byte == b'-' {
                    node = at;
                }
                value_start = true;
                at += 1;
            }
            b'&' | b'*' | b'!' => {
                let end = run_end(bytes, at + 1, |byte| {
                    !matches!(byte, b' ' | b'\t' | b',' | b'[' | b']' | b'{' | b'}')
                });
                tokens.span(base + at..base + end, TokenKind::Metadata);
                at = end;
            }
            b'[' | b'{' => {
                depth = (depth + 1).min(0xff);
                value_start = true;
                at += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            b',' if depth > 0 => {
                value_start = true;
                at += 1;
            }
            b'"' | b'\'' => {
                let double = byte == b'"';
                let (end, closed) = string_end(bytes, at + 1, double);
                let key = closed && bytes.get(end) == Some(&b':');
                if key {
                    node = at;
                }
                let kind = if key {
                    TokenKind::Property
                } else {
                    TokenKind::String
                };
                mark_quoted(text, base, at..end, kind, double, tokens);
                at = end;
                value_start = false;
                if !closed {
                    mode = if double { DOUBLE } else { SINGLE };
                }
            }
            b'|' | b'>' if value_start && block_header(bytes, at) => {
                block = Some(node);
                // Only blanks and a comment follow the header.
                if let Some(hash) = bytes[at..].iter().position(|byte| *byte == b'#') {
                    tokens.span(base + at + hash..base + bytes.len(), TokenKind::Comment);
                }
                break;
            }
            _ => {
                let end = plain_end(bytes, at, depth > 0);
                let key = bytes.get(end) == Some(&b':')
                    && bytes
                        .get(end + 1)
                        .is_none_or(|next| matches!(next, b' ' | b'\t' | b',' | b']' | b'}'));
                let word = text[at..end].trim_end();
                let kind = if key {
                    node = at;
                    TokenKind::Property
                } else if matches!(
                    word,
                    "true"
                        | "True"
                        | "TRUE"
                        | "false"
                        | "False"
                        | "FALSE"
                        | "null"
                        | "Null"
                        | "NULL"
                        | "~"
                ) {
                    TokenKind::Keyword
                } else if is_number(word) {
                    TokenKind::Number
                } else {
                    TokenKind::Text
                };
                tokens.span(base + at..base + at + word.len(), kind);
                at = end.max(at + 1);
                value_start = false;
            }
        }
    }
    state[0] = match block {
        Some(node) => BLOCK | (u32::try_from(node.min(0xff)).unwrap_or(0xff) << PARENT),
        None => mode,
    } | (depth << DEPTH);
}

/// Where a quoted string whose inside starts at `from` ends, and whether
/// its quote closed it: a backslash escapes in double quotes, two quotes
/// stand for one in single quotes.
fn string_end(bytes: &[u8], from: usize, double: bool) -> (usize, bool) {
    if double {
        return quoted_end(bytes, from, b"\"", true);
    }
    let mut at = from;
    while at < bytes.len() {
        if bytes[at] == b'\'' {
            if bytes.get(at + 1) == Some(&b'\'') {
                at += 2;
                continue;
            }
            return (at + 1, true);
        }
        at += 1;
    }
    (bytes.len(), false)
}

/// Whether a block scalar header starts at `at`: `|` or `>`, indicators of
/// chomping and indentation, then nothing but blanks and a comment.
fn block_header(bytes: &[u8], at: usize) -> bool {
    let end = run_end(bytes, at + 1, |byte| {
        matches!(byte, b'+' | b'-' | b'1'..=b'9')
    });
    let rest = run_end(bytes, end, |byte| matches!(byte, b' ' | b'\t'));
    rest == bytes.len() || (bytes[rest] == b'#' && rest > end)
}

/// The end of a plain scalar from `at`: before `: `, ` #`, the end of the
/// line, and in a flow collection before `,`, `]` and `}`.
fn plain_end(bytes: &[u8], at: usize, flow: bool) -> usize {
    let mut end = at;
    while end < bytes.len() {
        let byte = bytes[end];
        let next = bytes.get(end + 1);
        let stop = match byte {
            b':' => {
                next.is_none_or(|next| matches!(next, b' ' | b'\t'))
                    || (flow && next.is_some_and(|next| matches!(next, b',' | b']' | b'}')))
            }
            b'#' => end > at && matches!(bytes[end - 1], b' ' | b'\t'),
            b',' | b']' | b'}' | b'[' | b'{' => flow,
            _ => false,
        };
        if stop {
            break;
        }
        end += 1;
    }
    end
}

/// Whether `word` is a number of YAML's core schema: decimal, octal after
/// `0o`, hexadecimal after `0x`, a fraction with an exponent, `.inf` or
/// `.nan`.
fn is_number(word: &str) -> bool {
    let unsigned = word.strip_prefix(['+', '-']).unwrap_or(word);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") || matches!(word, ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    if let Some(digits) = word.strip_prefix("0o") {
        return !digits.is_empty() && digits.bytes().all(|byte| matches!(byte, b'0'..=b'7'));
    }
    if let Some(digits) = word.strip_prefix("0x") {
        return !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let mut parts = mantissa.splitn(2, '.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next();
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok = digits(whole)
        && fraction.is_none_or(digits)
        && (!whole.is_empty() || fraction.is_some_and(|fraction| !fraction.is_empty()));
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !exponent.is_empty() && digits(exponent)
    });
    mantissa_ok && exponent_ok
}
