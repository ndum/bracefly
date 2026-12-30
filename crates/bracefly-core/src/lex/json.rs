//! The lexer of JSON and JSON with comments: keys as properties, strings with
//! their escapes as keywords, numbers, `true`, `false` and `null` as keywords,
//! and comments, which it reads in every JSON file. A string ends at the end of
//! its line, as JSON allows no line breaks in strings; a block comment may span
//! lines, which the state remembers.

use super::Tokens;
use super::scan::{mark_quoted, quoted_end};
use crate::theme::TokenKind;

/// The state of a line that starts inside a block comment.
const IN_COMMENT: u32 = 1;

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut at = 0;
    if state[0] == IN_COMMENT {
        match text.find("*/") {
            Some(end) => {
                tokens.span(base..base + end + 2, TokenKind::Comment);
                at = end + 2;
                state[0] = 0;
            }
            None => {
                tokens.span(base..base + text.len(), TokenKind::Comment);
                return;
            }
        }
    }
    while at < bytes.len() {
        let byte = bytes[at];
        match byte {
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                tokens.span(base + at..base + text.len(), TokenKind::Comment);
                return;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => match text[at + 2..].find("*/") {
                Some(end) => {
                    let end = at + 2 + end + 2;
                    tokens.span(base + at..base + end, TokenKind::Comment);
                    at = end;
                }
                None => {
                    tokens.span(base + at..base + text.len(), TokenKind::Comment);
                    state[0] = IN_COMMENT;
                    return;
                }
            },
            b'"' => {
                let (end, _) = quoted_end(bytes, at + 1, b"\"", true);
                // A string followed by a colon is a key.
                let rest = text[end..].trim_start();
                let kind = if rest.starts_with(':') {
                    TokenKind::Property
                } else {
                    TokenKind::String
                };
                mark_quoted(text, base, at..end, kind, true, tokens);
                at = end;
            }
            b'-' | b'0'..=b'9' => {
                let end = at
                    + bytes[at..]
                        .iter()
                        .position(|byte| {
                            !(byte.is_ascii_digit()
                                || matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E'))
                        })
                        .unwrap_or(bytes.len() - at);
                tokens.span(base + at..base + end, TokenKind::Number);
                at = end;
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let end = at
                    + bytes[at..]
                        .iter()
                        .position(|byte| !byte.is_ascii_alphanumeric())
                        .unwrap_or(bytes.len() - at);
                if matches!(&text[at..end], "true" | "false" | "null") {
                    tokens.span(base + at..base + end, TokenKind::Keyword);
                }
                at = end;
            }
            _ => at += 1,
        }
    }
}
