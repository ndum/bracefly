//! The lexer of patches: what a line adds shows as a string and what it takes away
//! as a number, whose colours are green and red; the heads of the files as metadata,
//! and the places in them as keywords. The two lines with the names of a file look
//! like changes and are none, so the state knows whether the changes of a place have
//! begun.

use super::Tokens;
use crate::theme::TokenKind;

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let is_inside = state.first().is_some_and(|state| *state == 1);
    let is_place = text.starts_with("@@");
    let is_change = text.starts_with(['+', '-', ' ', '\\']) || text.is_empty();
    let is_inside = is_inside && is_change;
    // `--- a/file` stands before the first place, or behind an empty line of a patch
    // without another head.
    let is_name = !is_inside && (text.starts_with("--- ") || text.starts_with("+++ "));
    if let Some(state) = state.first_mut() {
        *state = u32::from(is_place || is_inside);
    }
    let end = base + text.len();
    if is_place {
        // What stands behind the place is the line of code around it.
        let close = text[2..].find("@@").map_or(text.len(), |close| close + 4);
        tokens.span(base..base + close, TokenKind::Keyword);
        return;
    }
    let kind = match text.as_bytes().first() {
        _ if is_name => TokenKind::Metadata,
        Some(b'+' | b'>') => TokenKind::String,
        Some(b'-' | b'<') => TokenKind::Number,
        Some(b'\\') => TokenKind::Comment,
        Some(first) if first.is_ascii_alphabetic() && !is_inside => TokenKind::Metadata,
        _ => return,
    };
    tokens.span(base..end, kind);
}
