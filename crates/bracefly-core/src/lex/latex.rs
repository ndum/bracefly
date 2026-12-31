//! The lexer of LaTeX: commands as keywords, the names of environments and labels
//! as functions and properties, formulas as strings with their commands in them,
//! and comments. The state says in which formula the next line begins.

use super::Tokens;
use super::scan::{first, run_end};
use crate::theme::TokenKind;

/// The most bytes that the options of a command have, and its name in braces.
const LONGEST: usize = 1_000;

/// The formulas that go on in the next line, by what ends them.
const ENDS: [&str; 5] = ["", "$$", "\\]", "$", "\\)"];

/// The commands whose braces hold the name of something.
const NAMING: [&str; 9] = [
    "\\label",
    "\\ref",
    "\\eqref",
    "\\pageref",
    "\\cite",
    "\\input",
    "\\include",
    "\\usepackage",
    "\\documentclass",
];

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let mut formula = state.first().map_or(0, |state| *state as usize).min(4);
    // A paragraph ends a formula in the text, whose sign was forgotten.
    if text.trim().is_empty() && formula > 2 {
        formula = 0;
    }
    let plain = |formula: usize| match formula {
        0 => TokenKind::Text,
        _ => TokenKind::String,
    };
    tokens.mark(base, plain(formula));
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        if bytes[at] == b'%' {
            tokens.span(base + at..base + bytes.len(), TokenKind::Comment);
            at = bytes.len();
        } else if formula > 0 && text[at..].starts_with(ENDS[formula]) {
            at += ENDS[formula].len();
            formula = 0;
            tokens.mark(base + at, TokenKind::Text);
        } else if formula == 0
            && let Some(kind) = (1..ENDS.len()).find(|kind| text[at..].starts_with(opening(*kind)))
        {
            formula = kind;
            tokens.mark(base + at, TokenKind::String);
            at += opening(kind).len();
        } else if bytes[at] == b'\\' {
            at = run_end(bytes, at + 1, |byte| byte.is_ascii_alphabetic());
            // One sign, such as `\%` and `\\`.
            if at == start + 1 {
                at += text[at..].chars().next().map_or(0, char::len_utf8);
            }
            at += usize::from(bytes.get(at) == Some(&b'*'));
            tokens.span(base + start..base + at, TokenKind::Keyword);
            tokens.mark(base + at, plain(formula));
            at = named(text, base, start..at, tokens);
        } else {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if let Some(state) = state.first_mut() {
        *state = u32::try_from(formula).unwrap_or(0);
    }
}

/// What begins the formula of a `kind`.
const fn opening(kind: usize) -> &'static str {
    match kind {
        2 => "\\[",
        4 => "\\(",
        _ => ENDS[kind],
    }
}

/// Marks the name in the braces behind the command in `range`, where it has one, and
/// returns the end of both.
fn named(text: &str, base: usize, range: std::ops::Range<usize>, tokens: &mut Tokens) -> usize {
    let command = text[range.clone()].trim_end_matches('*');
    let kind = match command {
        "\\begin" | "\\end" => TokenKind::Function,
        _ if NAMING.contains(&command) => TokenKind::Property,
        _ => return range.end,
    };
    let bytes = text.as_bytes();
    let window = |at: usize| at..bytes.len().min(at + LONGEST);
    // `\usepackage[utf8]{inputenc}`
    let mut at = range.end;
    if text[at..].starts_with('[')
        && let Some(close) = first(bytes, window(at), b']')
    {
        at = close + 1;
    }
    let is_open = text[at..].starts_with('{');
    let close = is_open.then(|| first(bytes, window(at), b'}'));
    let Some(close) = close.flatten() else {
        return range.end;
    };
    tokens.span(base + at + 1..base + close, kind);
    close
}
