//! The lexer of Markdown: headings and markers (lists, quotes, rules, fences,
//! emphasis) as keywords, code as strings, link texts as functions, escapes and
//! entities as keywords, and HTML comments. It hands the lines of a fenced code
//! block to the lexer of the language that the first word after the fence
//! names, and front matter between `---` lines to YAML and between `+++` lines
//! to TOML.
//!
//! Its own state fills the first slot; the lexer it hands over to keeps its
//! state in the slots after it.

use super::Tokens;
use super::scan::{ahead, entity_end, run_end, skip_blanks};
use crate::lang::Language;
use crate::theme::TokenKind;

/// The three bits of the mode at the start of a line.
const MODE: u32 = 0b111;
/// Paragraphs, headings, lists and the like.
const NORMAL: u32 = 0;
/// Inside a fenced code block.
const FENCE: u32 = 1;
/// Inside front matter in YAML.
const YAML: u32 = 2;
/// Inside front matter in TOML.
const TOML: u32 = 3;
/// Inside an HTML comment.
const COMMENT: u32 = 4;
/// The fence is of tildes, else of backquotes.
const TILDES: u32 = 1 << 3;
/// Where the length of the fence starts, six bits.
const LENGTH: u32 = 4;
/// Not the first line: front matter can start only in the first.
const STARTED: u32 = 1 << 10;
/// Where the number of quotes around the code block starts, three bits.
const QUOTES: u32 = 11;
/// Where the indentation starts that the lines of the list item have which
/// begins on the line of the fence, six bits; 0 without one.
const INDENT: u32 = 14;
/// Where the language of the code block starts, twelve bits: its number, that
/// of plain text for none.
const CODE: u32 = 20;

/// The most list items that begin in one line.
const ITEMS: usize = 8;

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let Some((first, inner)) = state.split_first_mut() else {
        return;
    };
    let saved = *first;
    let bytes = text.as_bytes();
    let trimmed = text.trim_end();
    let mut mode = saved & MODE;
    let mut next = saved | STARTED;
    match mode {
        FENCE => {
            if let Some(at) = inside(text, saved) {
                let ends = fenced(text, base, at, saved, inner, tokens);
                *first = if ends { STARTED } else { next };
                return;
            }
            reset(inner);
            (mode, next) = (NORMAL, STARTED);
        }
        YAML | TOML => {
            let end = if mode == YAML {
                matches!(trimmed, "---" | "...")
            } else {
                trimmed == "+++"
            };
            if end {
                tokens.span(base..base + trimmed.len(), TokenKind::Keyword);
                reset(inner);
                *first = STARTED;
            } else {
                let language = if mode == YAML {
                    Language::Yaml
                } else {
                    Language::Toml
                };
                hand_over(language, text, base, inner, tokens);
                *first = next;
            }
            return;
        }
        _ => {}
    }
    if saved & STARTED == 0 && (trimmed == "---" || trimmed == "+++") {
        tokens.span(base..base + 3, TokenKind::Keyword);
        reset(inner);
        *first = STARTED | if trimmed == "---" { YAML } else { TOML };
        return;
    }
    let at = if mode == COMMENT {
        match text.find("-->") {
            Some(close) => {
                tokens.span(base..base + close + 3, TokenKind::Comment);
                mode = NORMAL;
                close + 3
            }
            None => {
                tokens.span(base..base + bytes.len(), TokenKind::Comment);
                *first = next;
                return;
            }
        }
    } else {
        let start = markers(text, base, tokens);
        if let Some(fence) = opening_fence(text, base, &start, tokens) {
            reset(inner);
            // The code of PHP stands there without its tag, too.
            if let Some(slot) = inner.first_mut()
                && language_of(fence) == Language::Php
            {
                *slot = super::php::IN_CODE;
            }
            *first = fence | STARTED;
            return;
        }
        start.at
    };
    if at < bytes.len() && mode == NORMAL && inline(text, base, at, tokens) {
        mode = COMMENT;
    }
    next = (next & !MODE) | mode;
    *first = next;
}

/// Lexes a line of the code block that `saved` describes, whose text starts
/// at `at`; returns whether it closes the block.
fn fenced(
    text: &str,
    base: usize,
    at: usize,
    saved: u32,
    inner: &mut [u32],
    tokens: &mut Tokens,
) -> bool {
    let bytes = text.as_bytes();
    // Before the text stand only blanks and the markers of the quotes.
    for (marker, _) in text[..at].match_indices('>') {
        tokens.span(base + marker..base + marker + 1, TokenKind::Keyword);
    }
    let fence = if saved & TILDES != 0 { b'~' } else { b'`' };
    let length = ((saved >> LENGTH) & 63) as usize;
    let start = skip_blanks(bytes, at);
    let end = run_end(bytes, start, |byte| byte == fence);
    if end - start >= length && text[end..].trim().is_empty() {
        tokens.span(base + start..base + end, TokenKind::Keyword);
        reset(inner);
        return true;
    }
    hand_over(language_of(saved), &text[at..], base + at, inner, tokens);
    false
}

/// The language of the code block that `saved` describes.
fn language_of(saved: u32) -> Language {
    Language::numbered((saved >> CODE) as usize)
}

/// Hands a line to the lexer of `language`. It is text without colours when
/// there is none or no slot is left for it.
fn hand_over(language: Language, text: &str, base: usize, inner: &mut [u32], tokens: &mut Tokens) {
    tokens.region(base, language, false);
    if language.has_lexer() && !inner.is_empty() {
        super::lex_part(language, text, base, inner, tokens);
    }
    tokens.mark(base + text.len(), TokenKind::Text);
    tokens.region(base + text.len(), Language::Markdown, false);
}

/// Clears the slots of the lexer handed over to.
fn reset(inner: &mut [u32]) {
    inner.fill(0);
}

/// Where the text of a line inside a code block starts, after the markers of
/// the quotes around the block that `saved` describes; `None` when the quote
/// or the list item around it has ended, and the block with it.
fn inside(text: &str, saved: u32) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    for _ in 0..(saved >> QUOTES) & 7 {
        let marker = skip_blanks(bytes, at);
        if bytes.get(marker) != Some(&b'>') {
            return None;
        }
        at = after_marker(bytes, marker);
    }
    let first = skip_blanks(bytes, at);
    let indent = column(bytes, first) - column(bytes, at);
    // An empty line does not end a list item.
    let belongs = first == bytes.len() || indent >= ((saved >> INDENT) & 63) as usize;
    belongs.then_some(at)
}

/// The place after the quote marker at `at` and the blank that belongs to it.
fn after_marker(bytes: &[u8], at: usize) -> usize {
    at + 1 + usize::from(bytes.get(at + 1) == Some(&b' '))
}

/// The column of the byte `at`, which only markers and blanks stand before;
/// a tab goes on to the next multiple of four.
fn column(bytes: &[u8], at: usize) -> usize {
    column_after(0, &bytes[..at])
}

/// The column behind `bytes`, the first of which is in `column`.
fn column_after(column: usize, bytes: &[u8]) -> usize {
    bytes.iter().fold(column, |column, byte| match byte {
        b'\t' => (column / 4 + 1) * 4,
        _ => column + 1,
    })
}

/// What stands before the text of a line.
#[derive(Default)]
struct Start {
    /// Where the text starts, the end of the line when a heading or a rule
    /// fills it.
    at: usize,
    /// How many quote markers stand before it.
    quotes: usize,
    /// How far behind them the text of the list item starts that begins in
    /// the line; 0 without one.
    indent: usize,
}

/// Marks a fence that opens a code block, if there is one after `start`, and
/// returns the state of the block.
fn opening_fence(text: &str, base: usize, start: &Start, tokens: &mut Tokens) -> Option<u32> {
    let (bytes, at) = (text.as_bytes(), start.at);
    let fence = bytes
        .get(at)
        .copied()
        .filter(|byte| matches!(byte, b'`' | b'~'))?;
    let run = run_end(bytes, at, |byte| byte == fence) - at;
    let info = text[at + run..].trim();
    if run < 3 || (fence == b'`' && info.contains('`')) {
        return None;
    }
    tokens.span(base + at..base + text.trim_end().len(), TokenKind::Keyword);
    let language = Language::from_fence(info).unwrap_or(Language::PlainText);
    let bits = |value: usize, most: usize| u32::try_from(value.min(most)).unwrap_or(0);
    Some(
        FENCE
            | (u32::from(fence == b'~') * TILDES)
            | (bits(run, 63) << LENGTH)
            | (bits(start.quotes, 7) << QUOTES)
            | (bits(start.indent, 63) << INDENT)
            | (bits(language.number(), 0xfff) << CODE),
    )
}

/// Marks the markers at the start of a line: quotes and list items, one in
/// the other, and a heading or a rule in them.
fn markers(text: &str, base: usize, tokens: &mut Tokens) -> Start {
    let bytes = text.as_bytes();
    let mut start = Start {
        at: skip_blanks(bytes, 0),
        ..Start::default()
    };
    // Where the list items in the innermost quote count their columns from,
    // and the place in the line that has this column.
    let mut margin = 0;
    let mut from = 0;
    let mut items = 0;
    loop {
        let at = start.at;
        if bytes.get(at) == Some(&b'>') {
            tokens.span(base + at..base + at + 1, TokenKind::Keyword);
            let after = after_marker(bytes, at);
            margin = column_after(margin, &bytes[from..after]);
            from = after;
            start.at = skip_blanks(bytes, at + 1);
            start.quotes += 1;
            start.indent = 0;
            continue;
        }
        let rest = &text[at..];
        if is_heading(rest) || is_rule(rest) || (items == 0 && is_underline(rest)) {
            tokens.span(base + at..base + text.trim_end().len(), TokenKind::Keyword);
            start.at = bytes.len();
            return start;
        }
        let Some(marker) = list_marker(bytes, at).filter(|_| items < ITEMS) else {
            return start;
        };
        tokens.span(base + at..base + marker, TokenKind::Keyword);
        start.at = skip_blanks(bytes, marker);
        start.indent = column_after(margin, &bytes[from..start.at]) - margin;
        items += 1;
        // The box of a task, with a blank behind it: what follows is text.
        let boxes: [&[u8]; 3] = [b"[ ]", b"[x]", b"[X]"];
        let is_task = boxes.iter().any(|task| bytes[start.at..].starts_with(task));
        if is_task && is_blank_or_end(bytes, start.at + 3) {
            tokens.span(base + start.at..base + start.at + 3, TokenKind::Keyword);
            start.at += 3;
            return start;
        }
    }
}

/// Whether `line` is a heading: up to six `#` and a blank.
fn is_heading(line: &str) -> bool {
    let hashes = run_end(line.as_bytes(), 0, |byte| byte == b'#');
    (1..=6).contains(&hashes) && is_blank_or_end(line.as_bytes(), hashes)
}

/// The end of the marker of a list item at `at`: a bullet, or a number with
/// `.` or `)`, before a blank.
fn list_marker(bytes: &[u8], at: usize) -> Option<usize> {
    let end = match bytes.get(at)? {
        b'-' | b'*' | b'+' => at + 1,
        byte if byte.is_ascii_digit() => {
            let digits = run_end(bytes, at, |byte| byte.is_ascii_digit());
            if digits - at > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    is_blank_or_end(bytes, end).then_some(end)
}

/// Whether a blank stands at `at`, or the line ends there.
fn is_blank_or_end(bytes: &[u8], at: usize) -> bool {
    matches!(bytes.get(at), None | Some(b' ' | b'\t'))
}

/// Whether `line` is a thematic break: three or more `-`, `*` or `_`, with
/// blanks between them. The underline of a heading may be one of `-`, too.
fn is_rule(line: &str) -> bool {
    let line = line.trim_end();
    let Some(first @ (b'-' | b'*' | b'_')) = line.bytes().next() else {
        return false;
    };
    line.bytes().filter(|byte| *byte == first).count() >= 3
        && line
            .bytes()
            .all(|byte| byte == first || byte == b' ' || byte == b'\t')
}

/// Whether `line` is the underline of a heading of `=`.
fn is_underline(line: &str) -> bool {
    let line = line.trim_end();
    !line.is_empty() && line.bytes().all(|byte| byte == b'=')
}

/// Marks the inline text from `at`: code spans, escapes, entities, link
/// texts, emphasis markers and comments. Returns whether a comment stays
/// open at the end of the line.
fn inline(text: &str, base: usize, mut at: usize, tokens: &mut Tokens) -> bool {
    let bytes = text.as_bytes();
    let line_start = at;
    while at < bytes.len() {
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        at = match byte {
            b'\\' if next.is_some_and(|next| next.is_ascii_punctuation()) => {
                tokens.span(base + at..base + at + 2, TokenKind::Keyword);
                at + 2
            }
            b'`' => {
                let run = run_end(bytes, at, |byte| byte == b'`') - at;
                match code_span_end(bytes, at + run, run) {
                    Some(end) => {
                        tokens.span(base + at..base + end, TokenKind::String);
                        end
                    }
                    None => at + run,
                }
            }
            b'<' if bytes[at..].starts_with(b"<!--") => match text[at + 4..].find("-->") {
                Some(close) => {
                    let end = at + 4 + close + 3;
                    tokens.span(base + at..base + end, TokenKind::Comment);
                    end
                }
                None => {
                    tokens.span(base + at..base + bytes.len(), TokenKind::Comment);
                    return true;
                }
            },
            b'&' => {
                let entity = entity_end(bytes, at);
                if let Some(end) = entity {
                    tokens.span(base + at..base + end, TokenKind::Keyword);
                }
                entity.unwrap_or(at + 1)
            }
            b'[' => match link_text_end(bytes, at) {
                Some(end)
                    if matches!(bytes.get(end), Some(b'(' | b'['))
                        || (at == line_start && bytes.get(end) == Some(&b':')) =>
                {
                    tokens.span(base + at..base + end, TokenKind::Function);
                    end
                }
                _ => at + 1,
            },
            b'*' | b'_' | b'~' => {
                let end = run_end(bytes, at, |other| other == byte);
                let previous = at.checked_sub(1).map(|index| bytes[index]);
                let following = bytes.get(end).copied();
                let blank = |byte: Option<u8>| byte.is_none_or(|byte| byte.is_ascii_whitespace());
                let word = |byte: Option<u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric());
                let flanking = !blank(following) || !blank(previous);
                let inside_word = byte == b'_' && word(previous) && word(following);
                let strike = byte != b'~' || end - at == 2;
                if flanking && !inside_word && strike {
                    tokens.span(base + at..base + end, TokenKind::Keyword);
                }
                end
            }
            _ => at + 1,
        };
    }
    false
}

/// The end of the code span whose opening run of `run` backquotes ends at
/// `from`: after a closing run of the same length.
fn code_span_end(bytes: &[u8], from: usize, run: usize) -> Option<usize> {
    let mut at = from;
    while at < ahead(bytes, from) {
        if bytes[at] == b'`' {
            let end = run_end(bytes, at, |byte| byte == b'`');
            if end - at == run {
                return Some(end);
            }
            at = end;
        } else {
            at += 1;
        }
    }
    None
}

/// The end of the link text whose `[` is at `at`: after its matching `]`.
fn link_text_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0;
    let mut index = at;
    while index < ahead(bytes, at) {
        match bytes[index] {
            b'\\' => index += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}
