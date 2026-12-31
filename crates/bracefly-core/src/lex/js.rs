//! The lexer of JavaScript and TypeScript, with JSX in JavaScript and TSX:
//! keywords, strings, template strings and regular expressions with their
//! escapes, numbers, comments, decorators as metadata, the names of functions
//! at their definition as functions and where they are called as calls, types
//! and what else begins with a capital, such as classes, as types, keys, fields
//! and constants in capitals as properties, and JSX tags as keywords, or as
//! types when they name a component, with their attributes as properties.
//!
//! Template strings, JSX and the expressions inside them nest: the state
//! keeps a stack of what is open (frames), the innermost bracket, whether a
//! `/` divides or starts a regular expression (which also tells whether `<`
//! may open a JSX tag), whether a key may come next, and a block comment that
//! goes on. The frames fill the first slot and, when the lexer has it, the
//! second.

use super::Tokens;
use super::scan::{
    Bracket, Brackets, ahead, entity_end, escape_len, few, group_end, is_constant, is_name_start,
    mark_quoted, mark_tag, number_end, quoted_end, run_end, skip_blanks,
};
use super::words::known_words;
use crate::lang::Language;
use crate::theme::TokenKind;

/// The flavour of the language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// JavaScript, with JSX.
    JavaScript,
    /// TypeScript without JSX, as in `.ts` files.
    TypeScript,
    /// TypeScript with JSX, as in `.tsx` files.
    Tsx,
}

impl Dialect {
    const fn typescript(self) -> bool {
        matches!(self, Self::TypeScript | Self::Tsx)
    }

    const fn jsx(self) -> bool {
        matches!(self, Self::JavaScript | Self::Tsx)
    }

    /// The language of the dialect.
    const fn language(self) -> Language {
        match self {
            Self::JavaScript => Language::JavaScript,
            Self::TypeScript => Language::TypeScript,
            Self::Tsx => Language::Tsx,
        }
    }
}

/// A block comment goes on in the next line.
const COMMENT: u32 = 1;
/// A `/` divides here; else it starts a regular expression, and `<` may
/// open a JSX tag.
const DIVIDE: u32 = 1 << 1;
/// A key may come next.
const KEY: u32 = 1 << 2;
/// Where the innermost open bracket starts, two bits.
const BRACKET: u32 = 3;
/// Where the number of frames kept starts, four bits.
const COUNT: u32 = 5;
/// Where the frames start in the first slot, six bits each.
const FRAMES: u32 = 9;
/// How many frames fit into the first slot and into the second.
const IN_FIRST: usize = 3;
const IN_SECOND: usize = 5;

/// What is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// Code inside `${…}` or JSX braces, with its own open braces.
    Code(u32),
    /// The text of a template string.
    Template,
    /// The attributes of a JSX tag.
    Tag,
    /// The children of JSX elements, with the number of elements open.
    Children(u32),
}

impl Frame {
    fn bits(self) -> u32 {
        match self {
            Self::Code(braces) => braces.min(15) << 2,
            Self::Template => 1,
            Self::Tag => 2,
            Self::Children(open) => 3 | (open.min(15) << 2),
        }
    }

    const fn from_bits(bits: u32) -> Self {
        match bits & 3 {
            0 => Self::Code((bits >> 2) & 15),
            1 => Self::Template,
            2 => Self::Tag,
            _ => Self::Children((bits >> 2) & 15),
        }
    }
}

/// What the token before was, as far as the next one depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    Other,
    /// `.` or `?.`: a member follows.
    Dot,
    /// `function`: the function's name follows.
    Function,
    /// A modifier such as `static` or `private`: a member's name follows.
    Modifier,
    /// A word that the name of a type follows, such as `new` or `class`.
    Type,
}

/// Whether `byte` may continue a name, `$` included.
const fn is_js_name(byte: u8) -> bool {
    super::scan::is_name_byte(byte) || byte == b'$'
}

/// Whether `byte` may start a name, `$` included.
const fn is_js_name_start(byte: u8) -> bool {
    is_name_start(byte) || byte == b'$'
}

/// In which slot of the state the frame `index` lies, and how far up.
const fn place_of(index: usize) -> (usize, u32) {
    if index < IN_FIRST {
        (0, FRAMES + 6 * few(index))
    } else {
        (1, 6 * few(index - IN_FIRST))
    }
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(
    text: &str,
    base: usize,
    state: &mut [u32],
    tokens: &mut Tokens,
    dialect: Dialect,
) {
    let first = state[0];
    // The frames that fit into the slots this lexer has.
    let room = IN_FIRST + if state.len() > 1 { IN_SECOND } else { 0 };
    let count = (((first >> COUNT) & 15) as usize).min(room);
    let mut stack = Vec::with_capacity(count);
    for index in 0..count {
        let (slot, shift) = place_of(index);
        let bits = state.get(slot).map_or(0, |bits| bits >> shift);
        stack.push(Frame::from_bits(bits & 63));
    }
    let mut line = Line {
        text,
        base,
        indentation: skip_blanks(text.as_bytes(), 0),
        tokens,
        dialect,
        stack,
        brackets: Brackets::new(Bracket::from_bits(first >> BRACKET)),
        divide: first & DIVIDE != 0,
        key: first & KEY != 0,
        before: Before::Other,
        comment: false,
    };
    let bytes = text.as_bytes();
    let mut at = 0;
    if first & COMMENT != 0 {
        at = line.comment_from(0, 0);
    }
    while at < bytes.len() && !line.comment {
        at = match line.stack.last() {
            Some(Frame::Template) => line.template(at),
            Some(Frame::Tag) => line.tag(at),
            Some(Frame::Children(_)) => line.children(at),
            _ => line.code(at),
        };
    }
    // The innermost frames are kept when there are too many.
    let kept = &line.stack[line.stack.len().saturating_sub(room)..];
    let mut next = (u32::from(line.comment) * COMMENT)
        | (u32::from(line.divide) * DIVIDE)
        | (u32::from(line.key) * KEY)
        | (line.brackets.kept().bits() << BRACKET)
        | (few(kept.len()) << COUNT);
    let mut second = 0;
    for (index, frame) in kept.iter().enumerate() {
        let (slot, shift) = place_of(index);
        let own = if slot == 0 { &mut next } else { &mut second };
        *own |= frame.bits() << shift;
    }
    state[0] = next;
    if let Some(slot) = state.get_mut(1) {
        *slot = second;
    }
}

known_words! {
    /// The words that are always keywords.
    RESERVED, is_reserved:
    "await" "break" "case" "catch" "class" "const" "continue" "debugger" "default"
    "delete" "do" "else" "enum" "export" "extends" "false" "finally" "for" "function"
    "if" "import" "in" "instanceof" "new" "null" "return" "super" "switch" "this"
    "throw" "true" "try" "typeof" "undefined" "var" "void" "while" "with" "yield"
}

known_words! {
    /// Those that are keywords only where a declaration goes on after them.
    CONTEXTUAL, is_contextual_in_both:
    "accessor" "as" "async" "from" "get" "let" "of" "set" "static"
}

known_words! {
    /// Those that only TypeScript has.
    OF_TYPES, is_contextual_of_types:
    "abstract" "asserts" "declare" "global" "implements" "infer" "interface" "is"
    "keyof" "module" "namespace" "out" "override" "private" "protected" "public"
    "readonly" "satisfies" "type" "unique"
}

known_words! {
    /// The types of TypeScript's own.
    TYPES, is_type_name:
    "any" "bigint" "boolean" "never" "number" "object" "string" "symbol" "unknown"
}

/// Whether `word` is a keyword only where a declaration goes on after it.
fn is_contextual(word: &str, typescript: bool) -> bool {
    is_contextual_in_both(word) || (typescript && is_contextual_of_types(word))
}

/// Whether `word` is a modifier of a class member, after which the member's
/// name follows.
fn is_modifier(word: &str) -> bool {
    matches!(
        word,
        "static"
            | "accessor"
            | "public"
            | "private"
            | "protected"
            | "readonly"
            | "abstract"
            | "override"
            | "declare"
    )
}

/// Whether the name of a type follows `word`.
fn names_type(word: &str) -> bool {
    matches!(
        word,
        "class" | "enum" | "extends" | "implements" | "instanceof" | "interface" | "new" | "type"
    )
}

/// Whether `name` begins with a capital, as that of a class or a type does.
fn has_capital(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

/// Whether an arrow `=>` follows `at`, perhaps after a return type.
fn arrow_follows(bytes: &[u8], at: usize) -> bool {
    let at = skip_blanks(bytes, at);
    if bytes[at..].starts_with(b"=>") {
        return true;
    }
    if bytes.get(at) != Some(&b':') {
        return false;
    }
    // A return type, up to the arrow.
    let mut index = at + 1;
    while index < ahead(bytes, at) {
        match bytes[index] {
            b'=' if bytes.get(index + 1) == Some(&b'>') => return true,
            b';' | b'{' | b'=' => return false,
            _ => index += 1,
        }
    }
    false
}

/// Whether a body `{` follows the closing bracket of a parameter list that
/// ends at `at`, perhaps after a return type.
fn body_follows(bytes: &[u8], at: usize) -> bool {
    let at = skip_blanks(bytes, at);
    match bytes.get(at) {
        Some(b'{') => true,
        Some(b':') => {
            let mut index = at + 1;
            while index < ahead(bytes, at) {
                match bytes[index] {
                    b'{' => return true,
                    b';' | b'=' => return false,
                    _ => index += 1,
                }
            }
            false
        }
        _ => false,
    }
}

/// The lexer's position in one line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    /// Where the line begins behind its blanks.
    indentation: usize,
    tokens: &'t mut Tokens,
    dialect: Dialect,
    stack: Vec<Frame>,
    brackets: Brackets,
    /// A `/` divides here.
    divide: bool,
    /// A key may come next.
    key: bool,
    before: Before,
    /// The line ends inside a block comment.
    comment: bool,
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Marks a block comment from `start`, whose inside starts at `inside`,
    /// and returns its end.
    fn comment_from(&mut self, start: usize, inside: usize) -> usize {
        let bytes = self.bytes();
        match self.text[inside..].find("*/") {
            Some(close) => {
                let end = inside + close + 2;
                self.span(start..end, TokenKind::Comment);
                end
            }
            None => {
                self.span(start..bytes.len(), TokenKind::Comment);
                self.comment = true;
                bytes.len()
            }
        }
    }

    /// Lexes code at `at`.
    fn code(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match byte {
            b' ' | b'\t' => return at + 1,
            b'/' if next == Some(b'/') => {
                self.span(at..bytes.len(), TokenKind::Comment);
                return bytes.len();
            }
            b'/' if next == Some(b'*') => return self.comment_from(at, at + 2),
            b'#' if at == 0 && self.base == 0 && next == Some(b'!') => {
                self.span(at..bytes.len(), TokenKind::Comment);
                return bytes.len();
            }
            _ => {}
        }
        let before = self.before;
        self.before = Before::Other;
        let key = self.key;
        self.key = false;
        match byte {
            b'#' if next.is_some_and(is_js_name_start) => {
                let end = run_end(bytes, at + 1, is_js_name);
                self.span(at..end, TokenKind::Property);
                self.divide = true;
                end
            }
            b'@' if next.is_some_and(is_js_name_start) => {
                let end = run_end(bytes, at + 1, |byte| is_js_name(byte) || byte == b'.');
                self.span(at..end, TokenKind::Metadata);
                self.divide = false;
                end
            }
            b'\'' | b'"' => {
                let (end, _) = quoted_end(bytes, at + 1, &[byte], true);
                let colon = skip_blanks(bytes, end);
                let kind = if key
                    && self.brackets.innermost() == Bracket::Brace
                    && bytes.get(colon) == Some(&b':')
                {
                    TokenKind::Property
                } else {
                    TokenKind::String
                };
                mark_quoted(self.text, self.base, at..end, kind, true, self.tokens);
                self.divide = true;
                end
            }
            b'`' => {
                self.span(at..at + 1, TokenKind::String);
                self.stack.push(Frame::Template);
                at + 1
            }
            b'0'..=b'9' => self.number(at),
            b'.' if next.is_some_and(|next| next.is_ascii_digit()) => self.number(at),
            _ if is_js_name_start(byte) => self.word(at, before, key),
            b'/' => {
                if !self.divide
                    && let Some(end) = self.regex_end(at)
                {
                    mark_quoted(
                        self.text,
                        self.base,
                        at..end,
                        TokenKind::String,
                        true,
                        self.tokens,
                    );
                    self.divide = true;
                    return end;
                }
                self.divide = false;
                at + 1
            }
            b'<' if self.dialect.jsx() && !self.divide && self.opens_tag(at) => {
                let end = self.tag_name(at, at + 1);
                self.stack.push(Frame::Tag);
                end
            }
            b'{' => {
                if let Some(Frame::Code(braces)) = self.stack.last_mut() {
                    *braces += 1;
                }
                self.brackets.open(Bracket::Brace);
                self.key = true;
                self.divide = false;
                at + 1
            }
            b'}' => {
                match self.stack.last_mut() {
                    Some(Frame::Code(0)) => {
                        // The end of `${…}` or of braces in JSX.
                        self.stack.pop();
                        self.brackets.close(Bracket::None);
                        if self.stack.last() == Some(&Frame::Template) {
                            self.span(at..at + 1, TokenKind::Keyword);
                        }
                        self.divide = true;
                        return at + 1;
                    }
                    Some(Frame::Code(braces)) => *braces -= 1,
                    _ => {}
                }
                self.brackets.close(Bracket::Brace);
                self.divide = false;
                at + 1
            }
            b'(' | b'[' => {
                self.brackets.open(if byte == b'(' {
                    Bracket::Paren
                } else {
                    Bracket::Square
                });
                self.divide = false;
                at + 1
            }
            b')' | b']' => {
                self.brackets.close(if byte == b')' {
                    Bracket::Paren
                } else {
                    Bracket::Square
                });
                self.divide = true;
                at + 1
            }
            b',' | b';' => {
                self.key = self.brackets.innermost() == Bracket::Brace;
                self.divide = false;
                at + 1
            }
            b'.' if bytes[at..].starts_with(b"...") => {
                self.divide = false;
                at + 3
            }
            b'.' => {
                self.before = Before::Dot;
                self.divide = false;
                at + 1
            }
            b'?' if next == Some(b'.') && !bytes.get(at + 2).is_some_and(u8::is_ascii_digit) => {
                self.before = Before::Dot;
                self.divide = false;
                at + 2
            }
            b'+' | b'-' if next == Some(byte) => {
                self.divide = true;
                at + 2
            }
            b'*' if before == Before::Function => {
                // `function*`: the name still follows.
                self.before = Before::Function;
                at + 1
            }
            _ => {
                self.divide = false;
                at + 1
            }
        }
    }

    /// Lexes the number at `at`.
    fn number(&mut self, at: usize) -> usize {
        let end = number_end(self.bytes(), at);
        self.span(at..end, TokenKind::Number);
        self.divide = true;
        end
    }

    /// The end of the regular expression whose `/` is at `at`, with its
    /// flags, if it closes in the line.
    fn regex_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let mut index = at + 1;
        let mut class = false;
        while index < ahead(bytes, at) {
            match bytes[index] {
                b'\\' => index += 2,
                b'[' => {
                    class = true;
                    index += 1;
                }
                b']' => {
                    class = false;
                    index += 1;
                }
                b'/' if !class => return Some(run_end(bytes, index + 1, is_js_name)),
                _ => index += 1,
            }
        }
        None
    }

    /// Whether the `<` at `at` opens a JSX tag: a name or `>` follows, and
    /// not the type parameters of a generic arrow function (`<T,>`, `<T
    /// extends U>`).
    fn opens_tag(&self, at: usize) -> bool {
        let bytes = self.bytes();
        match bytes.get(at + 1) {
            Some(b'>') => true,
            Some(&byte) if is_js_name_start(byte) => {
                let end = run_end(bytes, at + 1, is_js_name);
                let after = skip_blanks(bytes, end);
                if bytes.get(after) == Some(&b',') {
                    return false;
                }
                let word = run_end(bytes, after, is_js_name);
                !(&self.text[after..word] == "extends"
                    && bytes.get(skip_blanks(bytes, word)) != Some(&b'='))
            }
            _ => false,
        }
    }

    /// Lexes the name or keyword at `at`.
    fn word(&mut self, at: usize, before: Before, key: bool) -> usize {
        let bytes = self.bytes();
        let text = self.text;
        let end = run_end(bytes, at, is_js_name);
        let word = &text[at..end];
        let after = skip_blanks(bytes, end);
        let next = bytes.get(after).copied();
        self.divide = true;
        if before == Before::Dot {
            // `React.Component`, but also `sizes.MAX`
            let kind = if has_capital(word) && !is_constant(word) {
                TokenKind::Type
            } else if self.is_called(at..end, after) {
                TokenKind::Call
            } else {
                TokenKind::Property
            };
            self.span(at..end, kind);
            return end;
        }
        if before == Before::Function {
            self.span(at..end, TokenKind::Function);
            return end;
        }
        let colon =
            next == Some(b':') || (next == Some(b'?') && bytes.get(after + 1) == Some(&b':'));
        if key
            && colon
            && self.brackets.innermost() == Bracket::Brace
            && !matches!(word, "case" | "default")
        {
            self.span(at..end, TokenKind::Property);
            return end;
        }
        let typescript = self.dialect.typescript();
        let keyword = is_reserved(word)
            || (is_contextual(word, typescript) && self.declaration_follows(after, word))
            || (typescript && is_type_name(word) && !matches!(next, Some(b':' | b'.' | b'(')));
        if keyword {
            let is_type = typescript && is_type_name(word);
            let kind = if is_type {
                TokenKind::Type
            } else {
                TokenKind::Keyword
            };
            self.span(at..end, kind);
            self.divide = matches!(
                word,
                "this" | "super" | "null" | "true" | "false" | "undefined"
            ) || is_type;
            if word == "function" {
                self.before = Before::Function;
            } else if names_type(word) {
                self.before = Before::Type;
            } else if is_modifier(word) {
                // A member follows, a field unless it is a method.
                self.before = Before::Modifier;
                self.key = key;
            }
            return end;
        }
        // What stands before a dot holds the type: `new three.Mesh()`.
        let is_type = before == Before::Type && next != Some(b'.');
        let kind = if is_type {
            TokenKind::Type
        } else if is_constant(word) {
            TokenKind::Property
        } else if self.defines(end) {
            TokenKind::Function
        } else if before == Before::Modifier && next != Some(b'(') {
            TokenKind::Property
        } else if has_capital(word) {
            TokenKind::Type
        } else if self.is_called(at..end, after) {
            TokenKind::Call
        } else {
            return end;
        };
        self.span(at..end, kind);
        end
    }

    /// Whether the name in `range` is called, with `after` behind the blanks that
    /// follow it.
    fn is_called(&self, range: std::ops::Range<usize>, after: usize) -> bool {
        let bytes = self.bytes();
        let is_attached = after == range.end;
        match bytes.get(after) {
            // With a blank before its brackets a method begins that takes something in
            // the next lines, and Svelte has a key behind a name.
            Some(b'(') => is_attached || range.start == self.indentation,
            Some(b'?') => bytes[after..].starts_with(b"?.("),
            // A template string is given to the function before it.
            Some(b'`') => is_attached,
            // `useState<Tide[]>([])`
            Some(b'<') if is_attached && self.dialect.typescript() => {
                group_end(bytes, after, b'<', b'>')
                    .is_some_and(|close| bytes.get(close) == Some(&b'('))
            }
            _ => false,
        }
    }

    /// Marks the signs of a tag from `at` on and its name, which begins at `from`: a
    /// component has a capital or is a member of something. Returns the end.
    fn tag_name(&mut self, at: usize, from: usize) -> usize {
        let end = run_end(self.bytes(), from, |byte| {
            is_js_name(byte) || matches!(byte, b'.' | b':' | b'-')
        });
        mark_tag(self.text, self.base, at, from..end, self.tokens);
        end
    }

    /// Whether a contextual keyword `word` is one here: a declaration goes
    /// on at `after`.
    fn declaration_follows(&self, after: usize, word: &str) -> bool {
        match self.bytes().get(after) {
            Some(b'(') => word == "async",
            Some(&byte) => {
                is_js_name_start(byte)
                    || matches!(byte, b'{' | b'[' | b'*' | b'"' | b'\'' | b'`' | b'#' | b'@')
            }
            None => false,
        }
    }

    /// Whether the name that ends at `end` is defined here as a function: a
    /// method with its body, or a name assigned a function or an arrow
    /// function.
    fn defines(&self, end: usize) -> bool {
        let bytes = self.bytes();
        let at = skip_blanks(bytes, end);
        // Type parameters of a method; a type alias has them too, but no
        // brackets after them.
        if bytes.get(at) == Some(&b'<') {
            return group_end(bytes, at, b'<', b'>').is_some_and(|close| {
                let open = skip_blanks(bytes, close);
                bytes.get(open) == Some(&b'(')
                    && group_end(bytes, open, b'(', b')')
                        .is_some_and(|close| body_follows(bytes, close))
            });
        }
        match bytes.get(at) {
            Some(b'(') => {
                group_end(bytes, at, b'(', b')').is_some_and(|close| body_follows(bytes, close))
            }
            Some(b'=') if !matches!(bytes.get(at + 1), Some(b'=' | b'>')) => {
                let mut value = skip_blanks(bytes, at + 1);
                if bytes[value..].starts_with(b"async")
                    && !bytes.get(value + 5).is_some_and(|byte| is_js_name(*byte))
                {
                    value = skip_blanks(bytes, value + 5);
                }
                if bytes[value..].starts_with(b"function")
                    && !bytes.get(value + 8).is_some_and(|byte| is_js_name(*byte))
                {
                    return true;
                }
                if bytes.get(value) == Some(&b'<') {
                    match group_end(bytes, value, b'<', b'>') {
                        Some(close) => value = skip_blanks(bytes, close),
                        None => return false,
                    }
                }
                match bytes.get(value) {
                    Some(b'(') => group_end(bytes, value, b'(', b')')
                        .is_some_and(|close| arrow_follows(bytes, close)),
                    Some(&byte) if is_js_name_start(byte) => {
                        arrow_follows(bytes, run_end(bytes, value, is_js_name))
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Lexes the text of a template string at `at`.
    fn template(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        match bytes[at] {
            b'`' => {
                self.span(at..at + 1, TokenKind::String);
                self.stack.pop();
                self.divide = true;
                at + 1
            }
            b'\\' => {
                let end = (at + escape_len(self.text, at)).min(bytes.len());
                self.span(at..end, TokenKind::Keyword);
                end
            }
            b'$' if bytes.get(at + 1) == Some(&b'{') => {
                self.span(at..at + 2, TokenKind::Keyword);
                self.push_code();
                at + 2
            }
            _ => {
                let end = run_end(bytes, at + 1, |byte| !matches!(byte, b'`' | b'\\' | b'$'));
                self.span(at..end, TokenKind::String);
                end
            }
        }
    }

    /// Opens code inside braces of a template string or of JSX.
    fn push_code(&mut self) {
        self.stack.push(Frame::Code(0));
        self.brackets.open(Bracket::None);
        self.divide = false;
        self.key = false;
    }

    /// Lexes the attributes of a JSX tag at `at`.
    fn tag(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match byte {
            b'/' if next == Some(b'>') => {
                self.span(at..at + 2, TokenKind::Keyword);
                self.stack.pop();
                if !matches!(self.stack.last(), Some(Frame::Children(_))) {
                    self.divide = true;
                }
                at + 2
            }
            b'/' if next == Some(b'/') => {
                self.span(at..bytes.len(), TokenKind::Comment);
                bytes.len()
            }
            b'/' if next == Some(b'*') => self.comment_from(at, at + 2),
            // `<List<Tide> rows={rows} />`
            b'<' if at > 0
                && !matches!(bytes[at - 1], b' ' | b'\t')
                && let Some(end) = group_end(bytes, at, b'<', b'>') =>
            {
                end
            }
            b'>' => {
                self.span(at..at + 1, TokenKind::Keyword);
                self.stack.pop();
                match self.stack.last_mut() {
                    Some(Frame::Children(open)) => *open += 1,
                    _ => self.stack.push(Frame::Children(1)),
                }
                at + 1
            }
            b'{' => {
                self.push_code();
                at + 1
            }
            b'"' | b'\'' => {
                let (end, _) = quoted_end(bytes, at + 1, &[byte], false);
                self.span(at..end, TokenKind::String);
                end
            }
            _ if is_js_name_start(byte) => {
                let end = run_end(bytes, at, |byte| {
                    is_js_name(byte) || matches!(byte, b'-' | b':' | b'.')
                });
                self.span(at..end, TokenKind::Property);
                end
            }
            _ => at + 1,
        }
    }

    /// Lexes the children of JSX elements at `at`: text, entities, tags and
    /// braces.
    fn children(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match byte {
            b'{' => {
                self.push_code();
                at + 1
            }
            b'<' if next == Some(b'/') => {
                let end = bytes[at..]
                    .iter()
                    .position(|byte| *byte == b'>')
                    .map_or(bytes.len(), |close| at + close + 1);
                let named = self.tag_name(at, at + 2);
                self.span(named..end.max(named), TokenKind::Keyword);
                if let Some(Frame::Children(open)) = self.stack.last_mut() {
                    *open = open.saturating_sub(1);
                    if *open == 0 {
                        self.stack.pop();
                        self.divide = true;
                    }
                }
                end
            }
            b'<' if next.is_some_and(|next| next == b'>' || is_js_name_start(next)) => {
                let end = self.tag_name(at, at + 1);
                self.stack.push(Frame::Tag);
                end
            }
            b'&' => {
                let entity = entity_end(bytes, at);
                if let Some(end) = entity {
                    self.span(at..end, TokenKind::Keyword);
                }
                entity.unwrap_or(at + 1)
            }
            _ => {
                // Text between tags, where comments are `{/* */}`.
                let end = run_end(bytes, at + 1, |byte| !matches!(byte, b'{' | b'<' | b'&'));
                let language = self.dialect.language();
                self.tokens.region(self.base + at, language, true);
                self.tokens.region(self.base + end, language, false);
                end
            }
        }
    }
}
