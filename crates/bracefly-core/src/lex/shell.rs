//! The lexer of shell scripts: sh, bash, zsh and ksh. Keywords where a command
//! starts, every other command as a call, because a function is called as a
//! program is, variables and assigned names as properties, strings with their
//! escapes, here-documents as strings, numbers, function names at their
//! definition, and comments.
//!
//! Strings in double quotes, command substitutions, backquotes, arithmetic and
//! lists nest. The state keeps what is open at the end of a line, a
//! single-quoted string that goes on, a line ending in a backslash, and a
//! here-document with a hash of the word that ends it in the second slot.

use super::Tokens;
use super::scan::{
    few, hash, is_name_byte, is_name_start, mark_quoted, quoted_end, run_end, skip_blanks,
};
use super::words::{Words, words};
use crate::theme::TokenKind;

/// Inside a single-quoted string.
const SINGLE: u32 = 1;
/// Inside a here-document.
const HEREDOC: u32 = 1 << 1;
/// The here-document strips leading tabs (`<<-`).
const STRIP: u32 = 1 << 2;
/// The word of the here-document was quoted: no expansions inside.
const LITERAL: u32 = 1 << 3;
/// The line before ended with a backslash.
const CONTINUED: u32 = 1 << 4;
/// Where the number of frames kept starts, three bits.
const COUNT: u32 = 5;
/// Where the frames start, four bits each.
const FRAMES: u32 = 8;
/// How many frames the state keeps.
const KEPT: usize = 6;

/// What is open: a string in double quotes, a command substitution, a
/// backquote, arithmetic, or the list of values that a name gets, as in
/// `files=(one two)`. A substitution and arithmetic have the depth of the round
/// brackets inside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    Quote,
    Command(u32),
    Backquote,
    Arithmetic(u32),
    List,
}

/// The bits of [`Frame::List`]: those of a string with a depth, which it has not.
const LIST: u32 = 1 << 2;

impl Frame {
    fn bits(self) -> u32 {
        match self {
            Self::Quote => 0,
            Self::Command(depth) => 1 | (depth.min(3) << 2),
            Self::Backquote => 2,
            Self::Arithmetic(depth) => 3 | (depth.min(3) << 2),
            Self::List => LIST,
        }
    }

    const fn from_bits(bits: u32) -> Self {
        match bits & 3 {
            0 if bits & LIST != 0 => Self::List,
            0 => Self::Quote,
            1 => Self::Command((bits >> 2) & 3),
            2 => Self::Backquote,
            _ => Self::Arithmetic((bits >> 2) & 3),
        }
    }
}

/// The words that are keywords where a command or a list begins.
pub(crate) static KEYWORDS: Words = words!(
    "break case continue coproc declare do done elif else esac exit export false fi for function \
     if in local readonly return select then time true typeset until while"
);

/// Whether `byte` ends a word.
const fn ends_word(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t'
            | b';'
            | b'&'
            | b'|'
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'"'
            | b'\''
            | b'$'
            | b'`'
            | b'\\'
    )
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let flags = state[0];
    if flags & HEREDOC != 0 && state.len() > 1 {
        let body = if flags & STRIP != 0 {
            text.trim_start_matches('\t')
        } else {
            text
        };
        if hash(body.as_bytes()) == state[1] {
            tokens.span(base..base + bytes.len(), TokenKind::Keyword);
            state[0] &= !(HEREDOC | STRIP | LITERAL);
            state[1] = 0;
        } else if flags & LITERAL != 0 {
            tokens.span(base..base + bytes.len(), TokenKind::String);
        } else {
            heredoc_body(text, base, tokens);
        }
        return;
    }
    let count = (((flags >> COUNT) & 7) as usize).min(KEPT);
    let mut stack: Vec<Frame> = (0..count)
        .map(|index| Frame::from_bits(flags >> (FRAMES + 4 * few(index))))
        .collect();
    let mut at = 0;
    if flags & SINGLE != 0 {
        match bytes.iter().position(|byte| *byte == b'\'') {
            Some(close) => {
                tokens.span(base..base + close + 1, TokenKind::String);
                at = close + 1;
            }
            None => {
                tokens.span(base..base + bytes.len(), TokenKind::String);
                return;
            }
        }
    }
    let mut lexer = Line {
        text,
        base,
        tokens,
        command: flags & CONTINUED == 0 && at == 0 && stack.last() != Some(&Frame::List),
        patterns: if stack.is_empty() { None } else { Some(0) },
        stack: &mut stack,
        testing: None,
        opened: false,
        word_start: true,
        declaring: false,
        expect_name: false,
        expect_in: false,
        function_name: false,
        single: false,
        continued: false,
        heredoc: None,
    };
    while at < bytes.len() {
        at = match lexer.stack.last() {
            Some(Frame::Quote) => lexer.quoted(at),
            Some(Frame::Arithmetic(_)) => lexer.arithmetic(at),
            _ => lexer.code(at),
        };
    }
    let mut flags = (u32::from(lexer.single) * SINGLE) | (u32::from(lexer.continued) * CONTINUED);
    if let Some((word, strip, literal)) = lexer.heredoc
        && state.len() > 1
    {
        flags |= HEREDOC | (u32::from(strip) * STRIP) | (u32::from(literal) * LITERAL);
        state[1] = word;
    }
    let kept = &stack[stack.len().saturating_sub(KEPT)..];
    flags |= few(kept.len()) << COUNT;
    for (index, frame) in kept.iter().enumerate() {
        flags |= frame.bits() << (FRAMES + 4 * few(index));
    }
    state[0] = flags;
}

/// The body of a here-document whose word was not quoted: a string with
/// its variables and escapes.
fn heredoc_body(text: &str, base: usize, tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    tokens.mark(base, TokenKind::String);
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if matches!(bytes.get(at + 1), Some(b'$' | b'`' | b'\\')) => {
                tokens.span(base + at..base + at + 2, TokenKind::Keyword);
                at += 2;
            }
            b'$' => {
                let end = variable_end(bytes, at);
                if end > at + 1 {
                    tokens.span(base + at..base + end, TokenKind::Property);
                }
                at = end.max(at + 1);
            }
            _ => {
                at += 1;
                continue;
            }
        }
        tokens.mark(base + at, TokenKind::String);
    }
    tokens.mark(base + bytes.len(), TokenKind::Text);
}

/// Where the patterns end with which a part of a `case` begins, such as
/// `start | stop)`; 0 when `text` begins with none.
fn patterns_end(text: &str) -> usize {
    let close = text.find(')').unwrap_or(0);
    let is_pattern = |part: &str| {
        let part = part.trim();
        !part.is_empty() && !part.contains([' ', '\t', '(', '`', '#', ';', '&', '='])
    };
    if text[..close].split('|').all(is_pattern) {
        close
    } else {
        0
    }
}

/// Whether something goes on in the next line after one with the end `state`
/// that no backslash holds: a string, a here-document or a substitution.
pub(super) const fn is_open(state: u32) -> bool {
    state & !CONTINUED != 0
}

/// The end of a variable after the `$` at `at`: a name, a digit or a
/// special character, or braces; `at + 1` if none follows.
pub(super) fn variable_end(bytes: &[u8], at: usize) -> usize {
    match bytes.get(at + 1) {
        Some(b'{') => {
            let mut depth = 0;
            for (index, byte) in bytes
                .iter()
                .enumerate()
                .take(super::scan::ahead(bytes, at))
                .skip(at + 1)
            {
                match byte {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            return index + 1;
                        }
                    }
                    _ => {}
                }
            }
            bytes.len()
        }
        Some(&byte) if is_name_start(byte) => run_end(bytes, at + 1, is_name_byte),
        Some(&byte) if byte.is_ascii_digit() || b"@*#?$!-".contains(&byte) => at + 2,
        _ => at + 1,
    }
}

/// The lexer's position in one line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
    stack: &'t mut Vec<Frame>,
    /// A command starts at the next word.
    command: bool,
    /// Up to where no word is a command, but a pattern of `case`, once somebody asked;
    /// none stand behind what goes on from the line before.
    patterns: Option<usize>,
    /// A bracket was opened on the line that belongs to no `$(`.
    opened: bool,
    /// Between `[[` and `]]`, where `&&` begins no command, but `$(` does: how much is
    /// open there.
    testing: Option<usize>,
    /// The next byte starts a word.
    word_start: bool,
    /// The words of `local`, `export` and the like assign names.
    declaring: bool,
    /// The next word is a name, as after `for`.
    expect_name: bool,
    /// The word after the next is `in`, as after `for` and `case`.
    expect_in: bool,
    /// The next word names a function, as after `function`.
    function_name: bool,
    /// A single-quoted string goes on in the next line.
    single: bool,
    /// The line ends in a backslash.
    continued: bool,
    /// A here-document starts in the next line: the hash of its word,
    /// whether it strips tabs and whether its word was quoted.
    heredoc: Option<(u32, bool, bool)>,
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// A command starts next, unless something is tested.
    fn command_starts(&mut self) {
        self.command = self.testing != Some(self.stack.len());
        self.declaring = false;
        self.expect_name = false;
        self.expect_in = false;
        self.function_name = false;
    }

    /// Lexes the code at `at` and returns where the next token starts.
    fn code(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let word_start = self.word_start;
        self.word_start = false;
        match byte {
            b' ' | b'\t' => {
                self.word_start = true;
                at + 1
            }
            b'#' if word_start => {
                self.span(at..bytes.len(), TokenKind::Comment);
                bytes.len()
            }
            b'\\' => {
                if next.is_none() {
                    self.continued = true;
                    return at + 1;
                }
                let text = self.text;
                let end = at + 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
                self.span(at..end, TokenKind::Keyword);
                self.command = false;
                end
            }
            b'\'' => {
                self.command = false;
                if let Some(close) = bytes[at + 1..].iter().position(|byte| *byte == b'\'') {
                    self.span(at..at + close + 2, TokenKind::String);
                    at + close + 2
                } else {
                    self.span(at..bytes.len(), TokenKind::String);
                    self.single = true;
                    bytes.len()
                }
            }
            b'"' => {
                self.stack.push(Frame::Quote);
                self.span(at..at + 1, TokenKind::String);
                self.command = false;
                at + 1
            }
            b'$' => self.dollar(at, false),
            b'`' => {
                if self.stack.last() == Some(&Frame::Backquote) {
                    self.stack.pop();
                    self.command = false;
                } else {
                    self.stack.push(Frame::Backquote);
                    self.command_starts();
                    self.word_start = true;
                }
                at + 1
            }
            b'(' => {
                if next == Some(b'(') && self.command {
                    self.stack.push(Frame::Arithmetic(0));
                    return at + 2;
                }
                if at > 0 && bytes[at - 1] == b'=' {
                    self.stack.push(Frame::List);
                    self.command = false;
                    self.word_start = true;
                    return at + 1;
                }
                if let Some(Frame::Command(depth)) = self.stack.last_mut() {
                    *depth += 1;
                }
                self.opened = true;
                self.command_starts();
                self.word_start = true;
                at + 1
            }
            b')' => {
                match self.stack.last_mut() {
                    Some(Frame::Command(0) | Frame::List) => {
                        self.stack.pop();
                        self.command = false;
                    }
                    Some(Frame::Command(depth)) => {
                        *depth -= 1;
                        self.command_starts();
                    }
                    _ => self.command_starts(),
                }
                self.word_start = true;
                at + 1
            }
            b';' | b'&' | b'|' => {
                self.command_starts();
                self.word_start = true;
                at + 1
            }
            b'<' if next == Some(b'<') => self.heredoc_operator(at),
            b'<' | b'>' => {
                // A redirection: `>&`, `>>`, `<&`, `>|` belong to it.
                self.word_start = true;
                let end = at + 1;
                if matches!(bytes.get(end), Some(b'&' | b'>' | b'|')) {
                    end + 1
                } else {
                    end
                }
            }
            _ => self.word(at, word_start),
        }
    }

    /// Lexes the word at `at`.
    fn word(&mut self, at: usize, word_start: bool) -> usize {
        let bytes = self.bytes();
        let end = run_end(bytes, at, |byte| !ends_word(byte));
        let end = end.max(at + 1);
        let text = self.text;
        let word = &text[at..end];
        if !word_start {
            return end;
        }
        if self.function_name {
            // The body follows the name: its `{` is a keyword.
            self.span(at..end, TokenKind::Function);
            self.command_starts();
            return end;
        }
        if self.expect_name {
            // The name after `for` or `select`.
            self.expect_name = false;
            self.command = false;
            return end;
        }
        if self.expect_in && word == "in" {
            self.span(at..end, TokenKind::Keyword);
            self.expect_in = false;
            self.command = false;
            return end;
        }
        if let Some(name) = assignment(word)
            && (self.command || self.declaring)
        {
            self.span(at..at + name, TokenKind::Property);
            let value = &word[name..];
            let value = value.trim_start_matches(['+', '=']);
            if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                self.span(end - value.len()..end, TokenKind::Number);
            }
            return end;
        }
        if self.command {
            let after = skip_blanks(bytes, end);
            if bytes.get(after) == Some(&b'(')
                && bytes.get(skip_blanks(bytes, after + 1)) == Some(&b')')
            {
                // A function definition: `name() { … }`.
                self.span(at..end, TokenKind::Function);
                self.command = false;
                return end;
            }
            match word {
                "if" | "then" | "else" | "elif" | "do" | "while" | "until" | "time" | "!" | "{"
                | "coproc" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command_starts();
                    return end;
                }
                "fi" | "done" | "esac" | "}" | "[[" | "return" | "exit" | "break" | "continue"
                | "true" | "false" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command = false;
                    if word == "[[" {
                        self.testing = Some(self.stack.len());
                    }
                    return end;
                }
                "for" | "select" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command = false;
                    self.expect_name = true;
                    self.expect_in = true;
                    return end;
                }
                "case" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command = false;
                    self.expect_in = true;
                    return end;
                }
                "function" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command = false;
                    self.function_name = true;
                    return end;
                }
                "local" | "export" | "readonly" | "declare" | "typeset" => {
                    self.span(at..end, TokenKind::Keyword);
                    self.command = false;
                    self.declaring = true;
                    return end;
                }
                _ => {
                    self.command = false;
                    // `[ -f x ]` and `: "$x"` have no name.
                    let is_letter = |byte: u8| byte.is_ascii_alphabetic() || byte >= 0x80;
                    let has_name = word.bytes().any(is_letter) && !word.starts_with('-');
                    // `start | stop) …` and `;; stop) …`
                    let is_pattern = match bytes.get(after) {
                        Some(b')') => self.stack.is_empty() && !self.opened,
                        Some(b'|') => at < *self.patterns.get_or_insert_with(|| patterns_end(text)),
                        _ => false,
                    };
                    if has_name && !is_pattern {
                        self.span(at..end, TokenKind::Call);
                    }
                    return end;
                }
            }
        }
        if word == "]]" {
            self.span(at..end, TokenKind::Keyword);
            self.testing = None;
        } else if word.bytes().all(|byte| byte.is_ascii_digit()) {
            self.span(at..end, TokenKind::Number);
        }
        end
    }

    /// Lexes what starts with the `$` at `at`; `quoted` inside double quotes.
    fn dollar(&mut self, at: usize, quoted: bool) -> usize {
        let bytes = self.bytes();
        self.command = false;
        match bytes.get(at + 1) {
            Some(b'\'') if !quoted => {
                let (end, _) = quoted_end(bytes, at + 2, b"'", true);
                mark_quoted(
                    self.text,
                    self.base,
                    at..end,
                    TokenKind::String,
                    true,
                    self.tokens,
                );
                end
            }
            Some(b'"') if !quoted => {
                self.stack.push(Frame::Quote);
                self.span(at..at + 2, TokenKind::String);
                at + 2
            }
            Some(b'(') if bytes.get(at + 2) == Some(&b'(') => {
                self.stack.push(Frame::Arithmetic(0));
                at + 3
            }
            Some(b'(') => {
                self.stack.push(Frame::Command(0));
                self.command_starts();
                self.word_start = true;
                at + 2
            }
            _ => {
                let end = variable_end(bytes, at);
                if end > at + 1 {
                    self.span(at..end, TokenKind::Property);
                }
                end
            }
        }
    }

    /// Lexes the inside of a string in double quotes at `at`.
    fn quoted(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        match bytes[at] {
            b'"' => {
                self.stack.pop();
                self.span(at..at + 1, TokenKind::String);
                at + 1
            }
            b'\\' if matches!(bytes.get(at + 1), Some(b'$' | b'`' | b'"' | b'\\')) => {
                self.span(at..at + 2, TokenKind::Keyword);
                at + 2
            }
            b'$' => self.dollar(at, true),
            b'`' => {
                self.stack.push(Frame::Backquote);
                self.command_starts();
                self.word_start = true;
                at + 1
            }
            _ => {
                let end = run_end(bytes, at + 1, |byte| {
                    !matches!(byte, b'"' | b'\\' | b'$' | b'`')
                });
                self.span(at..end, TokenKind::String);
                end
            }
        }
    }

    /// Lexes arithmetic at `at`: numbers, and names as variables.
    fn arithmetic(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        match byte {
            b')' => {
                if let Some(Frame::Arithmetic(depth)) = self.stack.last_mut()
                    && *depth > 0
                {
                    *depth -= 1;
                    return at + 1;
                }
                self.stack.pop();
                self.command = false;
                if bytes.get(at + 1) == Some(&b')') {
                    at + 2
                } else {
                    at + 1
                }
            }
            b'(' => {
                if let Some(Frame::Arithmetic(depth)) = self.stack.last_mut() {
                    *depth += 1;
                }
                at + 1
            }
            b'$' => self.dollar(at, true),
            _ if byte.is_ascii_digit() => {
                let end = super::scan::number_end(bytes, at);
                self.span(at..end, TokenKind::Number);
                end
            }
            _ if is_name_start(byte) => {
                let end = run_end(bytes, at, is_name_byte);
                self.span(at..end, TokenKind::Property);
                end
            }
            _ => at + 1,
        }
    }

    /// Lexes the `<<` at `at`: a here-string with `<<<`, else a here-document
    /// whose word follows.
    fn heredoc_operator(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        if bytes.get(at + 2) == Some(&b'<') {
            self.word_start = true;
            return at + 3;
        }
        let mut start = at + 2;
        let strip = bytes.get(start) == Some(&b'-');
        if strip {
            start += 1;
        }
        start = skip_blanks(bytes, start);
        let text = self.text;
        let (word, literal, end) = match bytes.get(start) {
            Some(&quote @ (b'\'' | b'"')) => {
                let close = bytes[start + 1..]
                    .iter()
                    .position(|byte| *byte == quote)
                    .map_or(bytes.len(), |close| start + 1 + close);
                (
                    text[start + 1..close].to_owned(),
                    true,
                    (close + 1).min(bytes.len()),
                )
            }
            _ => {
                let end = run_end(bytes, start, |byte| {
                    !matches!(
                        byte,
                        b' ' | b'\t' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>'
                    )
                });
                let raw = &text[start..end];
                let word: String = raw
                    .chars()
                    .filter(|character| !matches!(character, '\\' | '\'' | '"'))
                    .collect();
                (word, raw.contains(['\\', '\'', '"']), end)
            }
        };
        if word.is_empty() {
            return at + 2;
        }
        self.span(at..end, TokenKind::Keyword);
        self.heredoc = Some((hash(word.as_bytes()), strip, literal));
        self.word_start = true;
        end
    }
}

/// If `word` assigns a variable (`name=`, `name+=`, `name[index]=`), the
/// length of its name with the index.
fn assignment(word: &str) -> Option<usize> {
    let bytes = word.as_bytes();
    if !bytes
        .first()
        .is_some_and(|byte| is_name_start(*byte) && *byte < 0x80)
    {
        return None;
    }
    let mut end = run_end(bytes, 0, |byte| {
        byte.is_ascii_alphanumeric() || byte == b'_'
    });
    if bytes.get(end) == Some(&b'[') {
        end = bytes[end..]
            .iter()
            .position(|byte| *byte == b']')
            .map(|close| end + close + 1)?;
    }
    match bytes.get(end) {
        Some(b'=') => Some(end),
        Some(b'+') if bytes.get(end + 1) == Some(&b'=') => Some(end),
        _ => None,
    }
}
