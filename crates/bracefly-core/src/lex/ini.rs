//! The lexer of INI files and of the settings, properties and lists that look
//! like them: sections as keywords, keys as properties, comments, and in the
//! values strings, numbers, `${…}` as a property and the words for yes and no
//! as keywords. A line without a key, as in a list of files to ignore, stays
//! plain. No line depends on the one before it, so there is no state.

use super::Tokens;
use super::scan::{number_end, quoted_end, skip_blanks};
use crate::theme::TokenKind;

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, _: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut start = skip_blanks(bytes, 0);
    match bytes.get(start) {
        None => return,
        Some(b'#' | b';') => {
            tokens.span(base + start..base + bytes.len(), TokenKind::Comment);
            return;
        }
        Some(b'[') => {
            let Some(close) = text.rfind(']') else {
                return;
            };
            // What follows a section is nothing or a comment; else the line
            // is a pattern such as `[Bb]in/`.
            let after = skip_blanks(bytes, close + 1);
            if matches!(bytes.get(after), None | Some(b'#' | b';')) {
                tokens.span(base + start..base + close + 1, TokenKind::Keyword);
                tokens.span(base + after..base + bytes.len(), TokenKind::Comment);
            }
            return;
        }
        Some(_) => {}
    }
    if text[start..].starts_with("export ") {
        tokens.span(base + start..base + start + 6, TokenKind::Keyword);
        start = skip_blanks(bytes, start + 6);
    }
    // A colon separates only with a blank behind it: `http://…` is no key.
    let mut signs = text.match_indices(['=', ':']);
    let sign = signs
        .find(|(at, sign)| *sign == "=" || matches!(bytes.get(at + 1), None | Some(b' ' | b'\t')));
    let Some((sign, _)) = sign else {
        return;
    };
    let key = text[..sign].trim_end().len();
    if key > start {
        tokens.span(base + start..base + key, TokenKind::Property);
    }
    value(text, base, skip_blanks(bytes, sign + 1), tokens);
}

/// Marks the value from `at` to the end of the line.
fn value(text: &str, base: usize, at: usize, tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let whole = text[at..].trim_end();
    let end = at + whole.len();
    let is_word = ["true", "false", "yes", "no", "on", "off"]
        .iter()
        .any(|word| whole.eq_ignore_ascii_case(word));
    if is_word {
        tokens.span(base + at..base + end, TokenKind::Keyword);
        return;
    }
    let digits = at + usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
    if bytes.get(digits).is_some_and(u8::is_ascii_digit) && number_end(bytes, digits) == end {
        tokens.span(base + at..base + end, TokenKind::Number);
        return;
    }
    let quote = bytes.get(at).copied();
    let quote = quote.filter(|quote| matches!(quote, b'"' | b'\''));
    let string = quote.map_or(at, |quote| quoted_end(bytes, at + 1, &[quote], false).0);
    let kind_at = |place| {
        if place < string {
            TokenKind::String
        } else {
            TokenKind::Text
        }
    };
    tokens.mark(base + at, kind_at(at));
    // The variables, also in the string.
    let mut from = at;
    while let Some(start) = text[from..end].find("${").map(|found| from + found) {
        let Some(length) = text[start..end].find('}') else {
            break;
        };
        if from < string && string <= start {
            tokens.mark(base + string, TokenKind::Text);
        }
        from = start + length + 1;
        tokens.mark(base + start, TokenKind::Property);
        tokens.mark(base + from, kind_at(from));
    }
    if from < string {
        tokens.mark(base + string, TokenKind::Text);
    }
}
