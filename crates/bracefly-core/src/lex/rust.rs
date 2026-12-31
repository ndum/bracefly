//! The lexer of Rust: keywords, strings and characters with their escapes, raw
//! strings, numbers with their suffixes, comments (block comments nest),
//! attributes as metadata, macros and the names of functions at their definition
//! as functions, those of functions that are called as calls, types and the values
//! of an `enum` as types, fields and constants in capitals as properties.
//! Lifetimes and labels stay plain.
//!
//! The state keeps a block comment with its depth, a string or raw string
//! that goes on, an attribute with the depth of its brackets, the innermost
//! open bracket, whether a field name may come next, and a `where` clause.

use super::Tokens;
use super::scan::{
    Bracket, Brackets, ahead, escape_len, first, group_end, is_constant, is_name_start,
    mark_quoted, name_end, number_end, quoted_end, run_end, skip_blanks,
};
use super::words::known_words;
use crate::theme::TokenKind;

/// The two bits of the mode at the start of a line.
const MODE: u32 = 0b11;
/// Inside a block comment.
const IN_COMMENT: u32 = 1;
/// Inside a string.
const IN_STRING: u32 = 2;
/// Inside a raw string.
const IN_RAW: u32 = 3;
/// Where the depth of a block comment or the hashes of a raw string start,
/// eight bits.
const COUNT: u32 = 2;
/// Inside an attribute.
const ATTRIBUTE: u32 = 1 << 10;
/// Where the depth of an attribute's brackets starts, five bits.
const ATTRIBUTE_DEPTH: u32 = 11;
/// Where the innermost open bracket starts, two bits.
const BRACKET: u32 = 16;
/// A field name may come next: after `{` or `,`.
const KEY: u32 = 1 << 18;
/// Inside a `where` clause, whose bounds are no fields.
const WHERE: u32 = 1 << 19;

/// What the token before was, as far as the next one depends on it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Other,
    /// `fn`: a function's name follows.
    Fn,
    /// `macro_rules!`: a macro's name follows.
    MacroRules,
    /// `.`: a field or method follows.
    Dot,
    /// A name or `::`: `<` opens generic arguments.
    Path,
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let bytes = text.as_bytes();
    let saved = state[0];
    let mut at = 0;
    match saved & MODE {
        IN_COMMENT => {
            let (end, depth) = comment_end(bytes, 0, (saved >> COUNT) & 0xff);
            tokens.span(base..base + end, TokenKind::Comment);
            if depth > 0 {
                state[0] = (saved & !(0xff << COUNT)) | (depth << COUNT);
                return;
            }
            at = end;
        }
        IN_STRING => {
            let (end, closed) = quoted_end(bytes, 0, b"\"", true);
            mark_quoted(text, base, 0..end, TokenKind::String, true, tokens);
            if !closed {
                return;
            }
            at = end;
        }
        IN_RAW => {
            let (end, closed) = raw_end(bytes, 0, (saved >> COUNT) & 0xff);
            tokens.span(base..base + end, TokenKind::String);
            if !closed {
                return;
            }
            at = end;
        }
        _ => {}
    }
    let mut line = Line {
        text,
        base,
        tokens,
        brackets: Brackets::new(Bracket::from_bits(saved >> BRACKET)),
        key: saved & KEY != 0,
        clause: saved & WHERE != 0,
        attribute: (saved & ATTRIBUTE != 0).then_some((saved >> ATTRIBUTE_DEPTH) & 31),
        before: Before::Other,
        mode: 0,
    };
    while at < bytes.len() {
        at = if line.attribute.is_some() {
            line.attribute_token(at)
        } else {
            line.token(at)
        };
        if line.mode != 0 {
            break;
        }
    }
    let mut next = line.mode
        | (u32::from(line.key) * KEY)
        | (u32::from(line.clause) * WHERE)
        | (line.brackets.kept().bits() << BRACKET);
    if let Some(depth) = line.attribute {
        next |= ATTRIBUTE | (depth.min(31) << ATTRIBUTE_DEPTH);
    }
    state[0] = next;
}

/// The end of a block comment whose inside starts at `from`, `depth` deep,
/// and the depth left at that point: after the `*/` that closes it, or the
/// end of the line.
fn comment_end(bytes: &[u8], from: usize, mut depth: u32) -> (usize, u32) {
    let mut at = from;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            depth = (depth + 1).min(0xff);
            at += 2;
        } else if bytes[at..].starts_with(b"*/") {
            depth = depth.saturating_sub(1);
            at += 2;
            if depth == 0 {
                return (at, 0);
            }
        } else {
            at += 1;
        }
    }
    (bytes.len(), depth)
}

/// The end of a raw string whose inside starts at `from` and that `hashes`
/// hashes close, and whether they closed it.
fn raw_end(bytes: &[u8], from: usize, hashes: u32) -> (usize, bool) {
    let mut at = from;
    while let Some(quote) = bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|byte| *byte == b'"'))
    {
        let after = at + quote + 1;
        let count = run_end(bytes, after, |byte| byte == b'#') - after;
        if count >= hashes as usize {
            return (after + hashes as usize, true);
        }
        at = after;
    }
    (bytes.len(), false)
}

known_words! {
    /// The keywords of Rust 2024.
    KEYWORDS, is_in_use:
    "Self" "as" "async" "await" "break" "const" "continue" "crate" "dyn" "else" "enum"
    "extern" "false" "fn" "for" "if" "impl" "in" "let" "loop" "match" "mod" "move" "mut"
    "pub" "ref" "return" "self" "static" "struct" "super" "trait" "true" "type" "unsafe"
    "use" "where" "while"
}

/// Whether `word` is a keyword of Rust 2024, or one that it keeps for itself
/// without a use for it.
fn is_keyword(word: &str) -> bool {
    is_in_use(word)
        || matches!(
            word,
            "abstract"
                | "become"
                | "box"
                | "do"
                | "final"
                | "gen"
                | "macro"
                | "override"
                | "priv"
                | "try"
                | "typeof"
                | "unsized"
                | "virtual"
                | "yield"
        )
}

/// Whether `word` names a type that the language has of its own.
fn is_own_type(word: &str) -> bool {
    matches!(
        word,
        "bool"
            | "char"
            | "f32"
            | "f64"
            | "i128"
            | "i16"
            | "i32"
            | "i64"
            | "i8"
            | "isize"
            | "str"
            | "u128"
            | "u16"
            | "u32"
            | "u64"
            | "u8"
            | "usize"
    )
}

/// The lexer's position in one line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
    brackets: Brackets,
    /// A field name may come next.
    key: bool,
    /// Inside a `where` clause.
    clause: bool,
    /// Inside an attribute, with the depth of its brackets.
    attribute: Option<u32>,
    before: Before,
    /// The mode the line ends in, with its count: a comment, a string or a
    /// raw string that goes on in the next line.
    mode: u32,
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Lexes a comment, string or character at `at`, if one starts there:
    /// its end.
    fn literal(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match byte {
            b'/' if next == Some(b'/') => {
                self.span(at..bytes.len(), TokenKind::Comment);
                Some(bytes.len())
            }
            b'/' if next == Some(b'*') => {
                let (end, depth) = comment_end(bytes, at + 2, 1);
                self.span(at..end, TokenKind::Comment);
                if depth > 0 {
                    self.mode = IN_COMMENT | (depth << COUNT);
                }
                Some(end)
            }
            b'"' => Some(self.string(at, at + 1)),
            b'b' | b'c' if next == Some(b'"') => Some(self.string(at, at + 2)),
            b'b' if next == Some(b'\'') => self.character(at, at + 1),
            b'r' | b'b' | b'c' => {
                // A raw string: `r`, `br` or `cr`, hashes, a quote.
                let r = if byte == b'r' { at } else { at + 1 };
                if bytes.get(r) != Some(&b'r') {
                    return None;
                }
                let hashes = run_end(bytes, r + 1, |byte| byte == b'#') - (r + 1);
                if bytes.get(r + 1 + hashes) != Some(&b'"') {
                    return None;
                }
                let hashes = u32::try_from(hashes).unwrap_or(0xff).min(0xff);
                let (end, closed) = raw_end(bytes, r + 2 + hashes as usize, hashes);
                self.span(at..end, TokenKind::String);
                if !closed {
                    self.mode = IN_RAW | (hashes << COUNT);
                }
                Some(end)
            }
            b'\'' => Some(self.character(at, at).unwrap_or_else(|| {
                // A lifetime or a label, which stays plain.
                name_end(bytes, at + 1).max(at + 1)
            })),
            _ => None,
        }
    }

    /// Lexes a character from `at` whose quote is at `quote`, after a `b`
    /// for a byte: its end, or `None` if no character follows the quote.
    fn character(&mut self, at: usize, quote: usize) -> Option<usize> {
        let bytes = self.bytes();
        let text = self.text;
        let inside = quote + 1;
        let end = if bytes.get(inside) == Some(&b'\\') {
            inside + escape_len(text, inside)
        } else {
            inside + text[inside..].chars().next().map_or(0, char::len_utf8)
        };
        if end > inside && bytes.get(end) == Some(&b'\'') {
            mark_quoted(
                text,
                self.base,
                at..end + 1,
                TokenKind::String,
                true,
                self.tokens,
            );
            return Some(end + 1);
        }
        None
    }

    /// Lexes a string with escapes from `at`, whose inside starts at
    /// `inside`.
    fn string(&mut self, at: usize, inside: usize) -> usize {
        let bytes = self.bytes();
        let (end, closed) = quoted_end(bytes, inside, b"\"", true);
        mark_quoted(
            self.text,
            self.base,
            at..end,
            TokenKind::String,
            true,
            self.tokens,
        );
        if !closed {
            self.mode = IN_STRING;
        }
        end
    }

    /// Lexes the token of an attribute at `at`: metadata, but for its
    /// strings and comments.
    fn attribute_token(&mut self, at: usize) -> usize {
        if let Some(end) = self.literal(at) {
            return end;
        }
        let bytes = self.bytes();
        let depth = self.attribute.unwrap_or(0);
        self.tokens.mark(self.base + at, TokenKind::Metadata);
        match bytes[at] {
            b'[' => self.attribute = Some(depth + 1),
            b']' if depth <= 1 => {
                self.attribute = None;
                self.tokens.mark(self.base + at + 1, TokenKind::Text);
            }
            b']' => self.attribute = Some(depth - 1),
            _ => {}
        }
        at + 1
    }

    /// Lexes the token at `at` and returns its end.
    fn token(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        if matches!(byte, b' ' | b'\t') {
            return at + 1;
        }
        if let Some(end) = self.literal(at) {
            self.key = false;
            self.before = Before::Other;
            return end;
        }
        let next = bytes.get(at + 1).copied();
        if byte == b'#'
            && (next == Some(b'[') || (next == Some(b'!') && bytes.get(at + 2) == Some(&b'[')))
        {
            let open = if next == Some(b'[') { at + 1 } else { at + 2 };
            self.span(at..open + 1, TokenKind::Metadata);
            self.attribute = Some(1);
            return open + 1;
        }
        if byte.is_ascii_digit() {
            let end = if self.before == Before::Dot {
                run_end(bytes, at, |byte| byte.is_ascii_digit())
            } else {
                number_end(bytes, at)
            };
            self.span(at..end, TokenKind::Number);
            self.key = false;
            self.before = Before::Other;
            return end;
        }
        if is_name_start(byte) {
            return self.word(at);
        }
        self.punctuation(at)
    }

    /// Lexes the name or keyword at `at`.
    fn word(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let text = self.text;
        // A raw identifier, `r#name`, is a name like any other.
        let start = if bytes[at..].starts_with(b"r#")
            && bytes.get(at + 2).is_some_and(|byte| is_name_start(*byte))
        {
            at + 2
        } else {
            at
        };
        let end = name_end(bytes, start);
        let word = &text[start..end];
        let before = self.before;
        let key = self.key;
        self.key = false;
        self.before = Before::Path;
        let after = skip_blanks(bytes, end);
        let next = bytes.get(end).copied();
        if before == Before::Dot {
            let kind = if word == "await" {
                TokenKind::Keyword
            } else if self.is_called(after) {
                TokenKind::Call
            } else {
                TokenKind::Property
            };
            self.span(at..end, kind);
            return end;
        }
        if before == Before::Fn || before == Before::MacroRules {
            self.span(at..end, TokenKind::Function);
            return end;
        }
        if next == Some(b'!') && bytes.get(end + 1) != Some(&b'=') && start == at {
            // A macro: its name with the `!`.
            self.span(at..end + 1, TokenKind::Function);
            self.before = if word == "macro_rules" {
                Before::MacroRules
            } else {
                Before::Other
            };
            return end + 1;
        }
        if start == at && is_keyword(word) {
            // `pub(crate)` is one, with what stands in its brackets.
            let is_open = word == "pub" && next == Some(b'(');
            let close = is_open
                .then(|| first(bytes, end..ahead(bytes, end), b')'))
                .flatten();
            let end = close.map_or(end, |close| close + 1);
            self.span(at..end, TokenKind::Keyword);
            match word {
                "fn" => self.before = Before::Fn,
                // It keeps the place of a field name.
                "pub" => self.key = key,
                "where" => self.clause = true,
                // `impl<T>` and `for<'a>` open generic arguments.
                "impl" | "for" => {}
                _ => self.before = Before::Other,
            }
            return end;
        }
        let field = key
            && self.brackets.innermost() == Bracket::Brace
            && bytes.get(after) == Some(&b':')
            && bytes.get(after + 1) != Some(&b':');
        let kind = if is_constant(word) || field {
            TokenKind::Property
        } else if is_own_type(word) || word.starts_with(char::is_uppercase) {
            TokenKind::Type
        } else if self.is_called(after) {
            TokenKind::Call
        } else {
            return end;
        };
        self.span(at..end, kind);
        end
    }

    /// Whether what stands at `after`, behind a name, calls it: brackets, before which
    /// types can stand, as in `parse::<u32>()`.
    fn is_called(&self, after: usize) -> bool {
        let bytes = self.bytes();
        let open = if bytes[after..].starts_with(b"::<") {
            group_end(bytes, after + 2, b'<', b'>')
        } else {
            Some(after)
        };
        open.is_some_and(|open| bytes.get(open) == Some(&b'('))
    }

    /// Lexes the punctuation at `at`.
    fn punctuation(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let before = self.before;
        self.before = Before::Other;
        self.key = false;
        match byte {
            b'{' => {
                self.brackets.drop_angles();
                self.brackets.open(Bracket::Brace);
                self.key = true;
                self.clause = false;
            }
            b'(' => self.brackets.open(Bracket::Paren),
            b'[' => self.brackets.open(Bracket::Square),
            b'}' => self.brackets.close(Bracket::Brace),
            b')' => self.brackets.close(Bracket::Paren),
            b']' => self.brackets.close(Bracket::Square),
            b',' => self.key = !self.clause,
            b';' => {
                self.brackets.drop_angles();
                self.clause = false;
            }
            b'.' if bytes.get(at + 1) != Some(&b'.') => self.before = Before::Dot,
            b':' if bytes.get(at + 1) == Some(&b':') => {
                self.before = Before::Path;
                return at + 2;
            }
            b'<' if before == Before::Path && bytes.get(at + 1) != Some(&b'=') => {
                self.brackets.open(Bracket::Angle);
            }
            b'>' if at > 0 && matches!(bytes[at - 1], b'-' | b'=') => {}
            b'>' => {
                self.brackets.close_angle();
                // `>` after generic arguments: `<` may follow only after a path.
                self.before = Before::Path;
            }
            _ => {}
        }
        at + 1
    }
}
