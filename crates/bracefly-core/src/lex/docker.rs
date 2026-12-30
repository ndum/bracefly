//! The lexer of Dockerfiles: instructions as keywords, their options and the
//! names of variables as properties, strings, numbers and comments. What RUN,
//! CMD and ENTRYPOINT run goes to the lexer of shell scripts.
//!
//! The first slot keeps the instruction that goes on after a backslash, the
//! slots after it the state of the shell.

use super::scan::{escape_len, is_name_byte, is_name_start, number_end, run_end, skip_blanks};
use super::words::{Words, words};
use super::{Tokens, shell};
use crate::theme::TokenKind;

/// What goes on in the next line: nothing, a command, names with values, or
/// other words.
const COMMAND: u32 = 1;
const PAIRS: u32 = 2;
const WORDS: u32 = 3;

/// The instructions, but one that is no longer to be used.
pub(crate) static INSTRUCTIONS: Words = words!(
    "ADD ARG CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL ONBUILD RUN SHELL STOPSIGNAL \
     USER VOLUME WORKDIR"
);

/// What follows the instruction `name`, if it is one.
fn instruction(name: &str) -> Option<u32> {
    Some(match name.to_ascii_uppercase().as_str() {
        "RUN" | "CMD" | "ENTRYPOINT" => COMMAND,
        "ARG" | "ENV" | "LABEL" => PAIRS,
        "ADD" | "COPY" | "EXPOSE" | "FROM" | "HEALTHCHECK" | "MAINTAINER" | "ONBUILD" | "SHELL"
        | "STOPSIGNAL" | "USER" | "VOLUME" | "WORKDIR" => WORDS,
        _ => return None,
    })
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let Some((open, inner)) = state.split_first_mut() else {
        return;
    };
    let bytes = text.as_bytes();
    let start = skip_blanks(bytes, 0);
    if start == bytes.len() {
        return;
    }
    // A string or a here-document of the shell goes on.
    let in_shell = *open == COMMAND && inner.first().is_some_and(|state| shell::is_open(*state));
    if bytes[start] == b'#' && !in_shell {
        // A comment does not end an instruction that goes on.
        tokens.span(base + start..base + bytes.len(), TokenKind::Comment);
        return;
    }
    let mut line = Line { text, base, tokens };
    let mut kind = *open;
    let mut at = start;
    if kind == 0 {
        inner.fill(0);
        kind = WORDS;
        // One instruction can stand in another: `HEALTHCHECK … CMD …`.
        while let Some(found) = line.instruction(at) {
            kind = found;
            at = run_end(bytes, at, |byte| byte.is_ascii_alphabetic());
            at = line.options(at);
        }
        if kind == PAIRS && is_name_start(*bytes.get(at).unwrap_or(&0)) {
            // `ENV NAME value` has no sign between the two.
            at = line.name(at);
        }
    }
    if kind == COMMAND && text[at..].trim() == "\\" {
        // The command begins in the next line.
    } else if kind == COMMAND && !inner.is_empty() {
        shell::lex(&text[at..], base + at, inner, line.tokens);
    } else {
        line.words(at, kind == PAIRS);
    }
    let goes_on = text.trim_end().ends_with('\\')
        || (kind == COMMAND && inner.first().is_some_and(|state| shell::is_open(*state)));
    *open = if goes_on { kind } else { 0 };
    if !goes_on {
        inner.fill(0);
    }
}

/// One line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Marks the instruction at `at`, if one is there, and returns what
    /// follows it.
    fn instruction(&mut self, at: usize) -> Option<u32> {
        let end = run_end(self.bytes(), at, is_name_byte);
        let found = instruction(&self.text[at..end])?;
        self.span(at..end, TokenKind::Keyword);
        Some(found)
    }

    /// Marks the options from `at` on, such as `--from=…`, and returns where
    /// the word after them starts.
    fn options(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let mut at = skip_blanks(bytes, at);
        while bytes[at..].starts_with(b"--") {
            let end = run_end(bytes, at, |byte| !matches!(byte, b' ' | b'\t'));
            self.word(at, end);
            at = skip_blanks(bytes, end);
        }
        at
    }

    /// Marks the name of a variable or a label at `at` and returns its end.
    fn name(&mut self, at: usize) -> usize {
        let is_part = |byte| is_name_byte(byte) || matches!(byte, b'.' | b'-' | b'/');
        let end = run_end(self.bytes(), at, is_part);
        self.span(at..end, TokenKind::Property);
        end
    }

    /// Marks the words from `at` to the end of the line; `pairs` when they
    /// are names with values.
    fn words(&mut self, mut at: usize, pairs: bool) {
        let bytes = self.bytes();
        while at < bytes.len() {
            let start = skip_blanks(bytes, at);
            let is_name = bytes.get(start).copied().is_some_and(is_name_start);
            let name = run_end(bytes, start, |byte| {
                is_name_byte(byte) || matches!(byte, b'.' | b'-' | b'/')
            });
            if pairs && is_name && bytes.get(name) == Some(&b'=') {
                at = self.name(start) + 1;
            } else if self.text[start..name].eq_ignore_ascii_case("as") {
                self.span(start..name, TokenKind::Keyword);
                at = name;
            } else {
                at = start;
            }
            // Up to the blank behind the word, which a string can hold.
            let mut end = at;
            while end < bytes.len() && !matches!(bytes[end], b' ' | b'\t') {
                end = match bytes[end] {
                    quote @ (b'"' | b'\'') => {
                        super::scan::quoted_end(bytes, end + 1, &[quote], quote == b'"').0
                    }
                    b'\\' => (end + 2).min(bytes.len()),
                    _ => end + 1,
                };
            }
            self.word(at, end);
            at = end;
        }
    }

    /// Marks what a word from `at` to `end` holds: an option, a number,
    /// strings and variables.
    fn word(&mut self, at: usize, end: usize) {
        let bytes = self.bytes();
        let mut from = at;
        if bytes[at..end].starts_with(b"--") {
            from = run_end(&bytes[..end], at, |byte| byte != b'=');
            self.span(at..from, TokenKind::Property);
        } else if bytes.get(at).is_some_and(u8::is_ascii_digit) {
            let number = number_end(&bytes[..end], at);
            // `8080/tcp`, but no version such as `20-alpine`.
            if number == end || bytes[number] == b'/' {
                self.span(at..number, TokenKind::Number);
                from = number;
            }
        }
        let mut quote = None;
        while from < end {
            let byte = bytes[from];
            from = match byte {
                b'$' if quote != Some(b'\'') => {
                    let variable = shell::variable_end(&bytes[..end], from);
                    if variable > from + 1 {
                        self.span(from..variable, TokenKind::Property);
                    }
                    variable
                }
                b'\\' if quote == Some(b'"') => {
                    let escape = (from + escape_len(self.text, from)).min(end);
                    self.span(from..escape, TokenKind::Keyword);
                    escape
                }
                b'"' | b'\'' if quote.is_none_or(|quote| quote == byte) => {
                    let opens = quote.is_none();
                    if opens {
                        self.tokens.mark(self.base + from, TokenKind::String);
                    }
                    quote = opens.then_some(byte);
                    from + 1
                }
                _ => {
                    from += 1;
                    continue;
                }
            };
            let kind = if quote.is_some() {
                TokenKind::String
            } else {
                TokenKind::Text
            };
            self.tokens.mark(self.base + from, kind);
        }
        self.tokens.mark(self.base + end, TokenKind::Text);
    }
}
