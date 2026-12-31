//! The lexer of HTML and XML: tags as keywords, attribute names as properties,
//! attribute values as strings, entities as escapes (keywords), and comments.
//! In HTML it hands `<style>` and `style` attributes to the CSS lexer, and
//! `<script>` without a type, with a JavaScript type or with `module`, and
//! `on…` attributes, to the JavaScript lexer. The type of a script or the
//! `lang` of a component can name another language; one that is not known stays
//! plain. XML has none of that, but instructions with attributes, such as
//! `<?xml version="1.0"?>`, and parts that hold text as it stands, between
//! `<![CDATA[` and `]]>`.
//!
//! The components of Vue and Svelte are pages with code between their tags: `{{ …
//! }}` and the attributes with a sign or `v-` before their names in Vue, `{…}` in
//! Svelte. A tag that names another component is a type there.
//!
//! Its own state fills the first slot; the lexer it hands over to keeps its
//! state in the slots after it.

use super::Tokens;
use super::scan::{entity_end, is_name_start, mark_tag, run_end, skip_blanks};
use super::words::{Words, words};
use crate::lang::Language;
use crate::theme::TokenKind;

/// The flavour of the language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    Html,
    Xml,
    Vue,
    Svelte,
}

impl Dialect {
    const fn language(self) -> Language {
        match self {
            Self::Html => Language::Html,
            Self::Xml => Language::Xml,
            Self::Vue => Language::Vue,
            Self::Svelte => Language::Svelte,
        }
    }
}

/// The tags of HTML with three letters or more, and the attributes that are used
/// most; the lexer takes any name in their places for one.
pub(crate) static TAGS: Words = words!(
    "abbr address area article aside audio base blockquote body button canvas caption cite \
     code colgroup data datalist del details dfn dialog div embed fieldset figcaption \
     figure footer form head header hgroup html iframe img input ins kbd label legend link \
     main map mark menu meta meter nav noscript object optgroup option output picture pre \
     progress ruby samp script search section select slot small source span strong style \
     sub summary sup svg table tbody template textarea tfoot thead time title track var \
     video wbr"
);
pub(crate) static ATTRIBUTES: Words = words!(
    "action alt aria-describedby aria-expanded aria-hidden aria-label aria-labelledby async \
     autocomplete autofocus autoplay charset checked class colspan content contenteditable \
     controls crossorigin datetime defer dir disabled download draggable enctype for height \
     hidden href hreflang http-equiv id inert integrity lang loading loop max maxlength \
     media method min minlength multiple muted name novalidate pattern placeholder popover \
     popovertarget poster preload readonly referrerpolicy rel required role rows rowspan \
     sandbox scope selected sizes spellcheck src srcdoc srcset step tabindex target \
     translate type value width wrap"
);

/// The three bits of the mode at the start of a line.
const MODE: u32 = 0b111;
/// Text between tags.
const TEXT: u32 = 0;
/// Inside a comment.
const COMMENT: u32 = 1;
/// Inside a tag, among its attributes.
const TAG: u32 = 2;
/// Inside a quoted attribute value.
const VALUE: u32 = 3;
/// Inside a script.
const SCRIPT: u32 = 4;
/// Inside the code between the tags of a component.
const CODE: u32 = 5;
/// Inside a style sheet.
const STYLE: u32 = 6;
/// Inside text that stands for itself, up to `]]>`.
const CDATA: u32 = 7;
/// Where the kind of the tag starts, two bits: other, script, style.
const KIND: u32 = 3;
/// The quoted value's quote is `'`, else `"`.
const SINGLE: u32 = 1 << 5;
/// Where what the value holds starts, two bits: plain text, CSS, code, or what
/// names the language of a script or a style sheet.
const HOLDS: u32 = 6;
/// Where what the last attribute waits for starts, two bits: nothing, its
/// `=`, its value.
const AWAITS: u32 = 8;
/// Where the language of a script or a style sheet starts, three bits: its place
/// in [`LANGUAGES`], or 7 for one that is not known.
const LANGUAGE: u32 = 10;
/// Where the number of braces starts that are open in the code of a component,
/// four bits.
const BRACES: u32 = 13;
/// Whether that code stands in a tag.
const IN_TAG: u32 = 1 << 17;

/// What a script or a style sheet can be written in; the first one is what it is
/// in when nothing says so.
const LANGUAGES: [(Language, Language); 4] = [
    (Language::JavaScript, Language::Css),
    (Language::TypeScript, Language::Scss),
    (Language::Tsx, Language::Less),
    (Language::Json, Language::Css),
];
/// One that is not known.
const UNKNOWN: u32 = 7;

/// The kind of a tag, as far as what follows it depends on it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Other,
    Script,
    Style,
}

/// What an attribute's value holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Plain,
    Css,
    Code,
    /// What names the language of a script or a style sheet.
    Type,
}

/// What the attribute whose name was read last waits for; blanks and the end
/// of the line may stand before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Awaits {
    Nothing,
    Equals,
    Value,
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(
    text: &str,
    base: usize,
    state: &mut [u32],
    tokens: &mut Tokens,
    dialect: Dialect,
) {
    let Some((first, inner)) = state.split_first_mut() else {
        return;
    };
    let saved = *first;
    let mut line = Line {
        text,
        base,
        tokens,
        dialect,
        mode: saved & MODE,
        kind: match (saved >> KIND) & 3 {
            1 => Kind::Script,
            2 => Kind::Style,
            _ => Kind::Other,
        },
        language: (saved >> LANGUAGE) & 7,
        braces: (saved >> BRACES) & 15,
        in_tag: saved & IN_TAG != 0,
        single: saved & SINGLE != 0,
        value: match (saved >> HOLDS) & 3 {
            1 => Value::Css,
            2 => Value::Code,
            3 => Value::Type,
            _ => Value::Plain,
        },
        awaits: match (saved >> AWAITS) & 3 {
            1 => Awaits::Equals,
            2 => Awaits::Value,
            _ => Awaits::Nothing,
        },
        inner,
    };
    let mut at = 0;
    while at < text.len() {
        at = match line.mode {
            COMMENT => line.comment(at),
            TAG => line.tag(at),
            VALUE => line.value(at),
            SCRIPT | STYLE => line.embedded(at),
            CODE => line.code(at, at),
            CDATA => line.cdata(at),
            _ => line.text(at),
        };
    }
    let kind = match line.kind {
        Kind::Other => 0,
        Kind::Script => 1,
        Kind::Style => 2,
    };
    let awaits = match line.awaits {
        _ if line.mode != TAG => 0,
        Awaits::Nothing => 0,
        Awaits::Equals => 1,
        Awaits::Value => 2,
    };
    // What an attribute held that is over makes no other state.
    let value = match line.value {
        _ if line.mode != VALUE && awaits == 0 => 0,
        Value::Plain => 0,
        Value::Css => 1,
        Value::Code => 2,
        Value::Type => 3,
    };
    let is_code = u32::from(line.mode == CODE);
    *first = line.mode
        | (kind << KIND)
        | (u32::from(line.single) * SINGLE)
        | (value << HOLDS)
        | (awaits << AWAITS)
        | (line.language << LANGUAGE)
        | ((line.braces * is_code) << BRACES)
        | (u32::from(line.in_tag) * is_code * IN_TAG);
}

/// Where `needle`, in small letters, starts in `haystack` from `from` on,
/// without regard to case.
fn find_ignoring_case(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|at| from + at)
}

/// The place in [`LANGUAGES`] of what `value` names, the type of a script or the
/// `lang` of a part of a component: none, empty, `module`, or a JavaScript or
/// ECMAScript type is JavaScript.
fn language_of(value: &str) -> u32 {
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "" | "module" | "text/jscript" | "text/livescript" | "text/babel" | "js" | "jsx"
        | "css" | "postcss" | "text/css" => 0,
        _ if value.ends_with("javascript") || value.starts_with("text/javascript") => 0,
        _ if value.ends_with("ecmascript") => 0,
        "ts" | "scss" | "sass" => 1,
        _ if value.ends_with("typescript") => 1,
        "tsx" | "less" => 2,
        "importmap" | "speculationrules" => 3,
        _ if value.ends_with("json") => 3,
        _ => UNKNOWN,
    }
}

/// Whether `byte` may be part of a tag's or an attribute's name. Letters
/// outside ASCII are part of it in XML, and do no harm in HTML.
const fn is_tag_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':' | b'_' | b'.') || byte >= 0x80
}

/// Whether the attribute `name` of Vue holds code.
fn is_of_vue(name: &str) -> bool {
    name.starts_with([':', '@', '#']) || (name.starts_with("v-") && name != "v-cloak")
}

/// Where the brace lies in `bytes` from `at` on that closes the last of `open` ones, and
/// how many are open at the end; strings count for nothing.
fn braces_end(bytes: &[u8], mut at: usize, mut open: u32) -> (usize, u32) {
    let mut quote = None;
    while let Some(&byte) = bytes.get(at) {
        match (quote, byte) {
            (_, b'\\') => at += 1,
            (Some(own), _) if own == byte => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'' | b'`') => quote = Some(byte),
            (None, b'{') => open += 1,
            (None, b'}') => {
                open -= 1;
                if open == 0 {
                    return (at, 0);
                }
            }
            _ => {}
        }
        at += 1;
    }
    (bytes.len(), open)
}

/// The lexer's position in one line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
    dialect: Dialect,
    mode: u32,
    kind: Kind,
    /// The language of a script or a style sheet, as in the state.
    language: u32,
    /// How many braces are open in the code of a component, and whether that
    /// stands in a tag.
    braces: u32,
    in_tag: bool,
    single: bool,
    /// What the value holds that is read or waited for.
    value: Value,
    awaits: Awaits,
    /// The slots of the lexer that this one hands over to.
    inner: &'t mut [u32],
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Hands `range` to the lexer of `language`, or marks it as a string
    /// when no slot is left for it.
    fn hand_over(&mut self, language: Language, range: std::ops::Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.tokens.region(self.base + range.start, language, false);
        if self.inner.is_empty() {
            self.span(range.clone(), TokenKind::String);
        } else {
            let text = self.text;
            super::lex_part(
                language,
                &text[range.clone()],
                self.base + range.start,
                self.inner,
                self.tokens,
            );
            // What the inner lexer leaves open does not reach beyond its part.
            self.tokens.mark(self.base + range.end, TokenKind::Text);
        }
        let outer = self.dialect.language();
        self.tokens.region(self.base + range.end, outer, false);
    }

    /// Sets the inner lexer's state for a new part: `first` in its first
    /// slot.
    fn reset_inner(&mut self, first: u32) {
        for (index, slot) in self.inner.iter_mut().enumerate() {
            *slot = if index == 0 { first } else { 0 };
        }
    }

    /// Lexes the text between tags at `at`.
    fn text(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        if bytes[at..].starts_with(b"<!--") {
            self.mode = COMMENT;
            return self.comment_from(at, at + 4);
        }
        let is_xml = self.dialect == Dialect::Xml;
        if is_xml && bytes[at..].starts_with(b"<![CDATA[") {
            self.span(at..at + 9, TokenKind::Keyword);
            self.mode = CDATA;
            return at + 9;
        }
        match (bytes[at], bytes.get(at + 1).copied()) {
            (b'<', Some(b'?')) if is_xml => {
                // An instruction with attributes.
                let end = run_end(bytes, at + 2, is_tag_name);
                self.span(at..end, TokenKind::Keyword);
                self.mode = TAG;
                self.kind = Kind::Other;
                end
            }
            (b'<', Some(b'!' | b'?')) => {
                // A doctype or another declaration, up to its `>`.
                let end = bytes[at..]
                    .iter()
                    .position(|byte| *byte == b'>')
                    .map_or(bytes.len(), |close| at + close + 1);
                self.span(at..end, TokenKind::Keyword);
                end
            }
            (b'<', Some(b'/')) => {
                let end = run_end(bytes, at + 2, is_tag_name);
                self.tag_name(at, at + 2..end);
                self.mode = TAG;
                self.kind = Kind::Other;
                end
            }
            (b'<', Some(next)) if next.is_ascii_alphabetic() || (is_xml && is_name_start(next)) => {
                let end = run_end(bytes, at + 1, is_tag_name);
                self.tag_name(at, at + 1..end);
                let name = &self.text[at + 1..end];
                self.mode = TAG;
                self.language = 0;
                self.kind = if is_xml {
                    Kind::Other
                } else if name.eq_ignore_ascii_case("script") {
                    Kind::Script
                } else if name.eq_ignore_ascii_case("style") {
                    Kind::Style
                } else {
                    Kind::Other
                };
                end
            }
            (b'{', next) if self.begins_code(next) => self.code_from(at, false),
            (b'&', _) => {
                let entity = entity_end(bytes, at);
                if let Some(end) = entity {
                    self.span(at..end, TokenKind::Keyword);
                }
                entity.unwrap_or(at + 1)
            }
            _ => run_end(bytes, at + 1, |byte| !matches!(byte, b'<' | b'&' | b'{')),
        }
    }

    /// Marks the signs of a tag from `at` on and its name in `name`. In Vue and Svelte
    /// that can be the one of a component.
    fn tag_name(&mut self, at: usize, name: std::ops::Range<usize>) {
        if matches!(self.dialect, Dialect::Vue | Dialect::Svelte) {
            mark_tag(self.text, self.base, at, name, self.tokens);
        } else {
            self.span(at..name.end, TokenKind::Keyword);
        }
    }

    /// Marks a comment from `start`, whose inside starts at `inside`; the
    /// mode becomes text where it closes.
    fn comment_from(&mut self, start: usize, inside: usize) -> usize {
        let bytes = self.bytes();
        match self.text[inside..].find("-->") {
            Some(close) => {
                let end = inside + close + 3;
                self.span(start..end, TokenKind::Comment);
                self.mode = TEXT;
                end
            }
            None => {
                self.span(start..bytes.len(), TokenKind::Comment);
                bytes.len()
            }
        }
    }

    /// Leaves the text that stands for itself at `at` plain, up to the `]]>`
    /// that ends it.
    fn cdata(&mut self, at: usize) -> usize {
        let Some(close) = self.text[at..].find("]]>") else {
            return self.text.len();
        };
        self.span(at + close..at + close + 3, TokenKind::Keyword);
        self.mode = TEXT;
        at + close + 3
    }

    /// Lexes the rest of a comment that started in a line before.
    fn comment(&mut self, at: usize) -> usize {
        self.comment_from(at, at)
    }

    /// Lexes the attributes of a tag at `at`.
    fn tag(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        if matches!(byte, b' ' | b'\t') {
            return skip_blanks(bytes, at);
        }
        match std::mem::replace(&mut self.awaits, Awaits::Nothing) {
            Awaits::Equals if byte == b'=' => {
                self.awaits = Awaits::Value;
                return at + 1;
            }
            Awaits::Value => return self.attribute_value(at),
            _ => {}
        }
        let is_xml = self.dialect == Dialect::Xml;
        let is_last = bytes.get(at + 1) == Some(&b'>');
        match byte {
            b'>' | b'/' | b'?' if byte == b'>' || (is_last && (byte == b'/' || is_xml)) => {
                let end = if byte == b'>' { at + 1 } else { at + 2 };
                self.span(at..end, TokenKind::Keyword);
                self.mode = match self.kind {
                    Kind::Script => SCRIPT,
                    Kind::Style => STYLE,
                    Kind::Other => TEXT,
                };
                self.reset_inner(0);
                end
            }
            b'"' | b'\'' | b'=' | b'/' | b'<' => at + 1,
            b'{' if self.dialect == Dialect::Svelte => self.code_from(at, true),
            _ => {
                let end = run_end(bytes, at, |byte| {
                    !(matches!(byte, b' ' | b'\t' | b'"' | b'\'' | b'>' | b'/' | b'=')
                        || is_xml && byte == b'?')
                });
                // A question mark that ends nothing.
                let end = end.max(at + 1);
                self.span(at..end, TokenKind::Property);
                let name = &self.text[at..end];
                self.value = if is_xml {
                    Value::Plain
                } else if name.eq_ignore_ascii_case("style") {
                    Value::Css
                } else if (name.len() > 2 && name.as_bytes()[..2].eq_ignore_ascii_case(b"on"))
                    || (self.dialect == Dialect::Vue && is_of_vue(name))
                {
                    Value::Code
                } else if (name.eq_ignore_ascii_case("type") && self.kind == Kind::Script)
                    || (name.eq_ignore_ascii_case("lang") && self.kind != Kind::Other)
                {
                    Value::Type
                } else {
                    Value::Plain
                };
                self.awaits = Awaits::Equals;
                end
            }
        }
    }

    /// Lexes the value of an attribute that starts at `at`: up to its closing
    /// quote, or without quotes up to a blank or the end of the tag, where it
    /// may be empty.
    fn attribute_value(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        self.reset_inner(match self.value {
            Value::Css => super::css::DECLARATIONS,
            Value::Plain | Value::Code | Value::Type => 0,
        });
        let quote = bytes[at];
        if quote == b'{' && self.dialect == Dialect::Svelte {
            return self.code_from(at, true);
        }
        if matches!(quote, b'"' | b'\'') {
            self.span(at..at + 1, TokenKind::String);
            self.single = quote == b'\'';
            self.mode = VALUE;
            return at + 1;
        }
        let end = run_end(bytes, at, |byte| !matches!(byte, b' ' | b'\t' | b'>'));
        self.content(at..end);
        self.reset_inner(0);
        end
    }

    /// Lexes `range` of an attribute's value.
    fn content(&mut self, range: std::ops::Range<usize>) {
        match self.value {
            Value::Css => self.hand_over(Language::Css, range),
            Value::Code => self.hand_over(self.of_code(), range),
            Value::Type => {
                let part = &self.text[range.clone()];
                // Blanks around the type do not count, nor do empty lines.
                if !part.trim().is_empty() {
                    self.language = language_of(part);
                }
                self.span(range, TokenKind::String);
            }
            Value::Plain => self.plain_value(range),
        }
    }

    /// Marks `range` of a value as a string, but for the code that it holds in
    /// braces in Svelte.
    fn plain_value(&mut self, range: std::ops::Range<usize>) {
        let bytes = self.bytes();
        let mut at = range.start;
        while self.dialect == Dialect::Svelte
            && let Some(open) = self.text[at..range.end].find('{').map(|open| at + open)
            && let (close, 0) = braces_end(&bytes[..range.end], open + 1, 1)
        {
            self.span(at..open, TokenKind::String);
            self.span(open..open + 1, TokenKind::Keyword);
            self.reset_inner(0);
            self.hand_over(self.of_code(), open + 1..close);
            self.span(close..close + 1, TokenKind::Keyword);
            at = close + 1;
        }
        self.span(at..range.end, TokenKind::String);
    }

    /// The language of the code between the tags and in the attributes. Nothing there
    /// says whether a component is written in TypeScript, which has all of
    /// JavaScript.
    const fn of_code(&self) -> Language {
        match self.dialect {
            Dialect::Vue | Dialect::Svelte => Language::TypeScript,
            Dialect::Html | Dialect::Xml => Language::JavaScript,
        }
    }

    /// Whether the brace with `next` behind it begins code between the tags of a
    /// component.
    fn begins_code(&self, next: Option<u8>) -> bool {
        match self.dialect {
            Dialect::Vue => next == Some(b'{'),
            Dialect::Svelte => true,
            Dialect::Html | Dialect::Xml => false,
        }
    }

    /// Lexes the code of a component whose brace is at `at`, in a tag or between
    /// two; returns where it ends in the line.
    fn code_from(&mut self, at: usize, in_tag: bool) -> usize {
        let bytes = self.bytes();
        self.in_tag = in_tag;
        self.braces = if self.dialect == Dialect::Vue { 2 } else { 1 };
        self.mode = CODE;
        self.reset_inner(0);
        let mut from = at + self.braces as usize;
        // `{#if …}`, `{:else if …}`, `{/each}` and `{@html …}`
        if self.dialect == Dialect::Svelte
            && matches!(bytes.get(from), Some(b'#' | b':' | b'/' | b'@'))
        {
            from = run_end(bytes, from + 1, |byte| byte.is_ascii_alphabetic());
            if self.text[from..].starts_with(" if ") && self.text[..from].ends_with(":else") {
                from += 3;
            }
        }
        self.span(at..from, TokenKind::Keyword);
        self.code(from, from)
    }

    /// Lexes the code of a component from `at` on, up to the braces that close it,
    /// looked for from `from` on, or to the end of the line.
    fn code(&mut self, at: usize, from: usize) -> usize {
        let bytes = self.bytes();
        let (close, open) = if self.dialect == Dialect::Vue {
            match self.text[from..].find("}}") {
                Some(close) => (from + close, 0),
                None => (bytes.len(), 2),
            }
        } else {
            braces_end(bytes, from, self.braces.max(1))
        };
        self.hand_over(self.of_code(), at..close);
        self.braces = open.min(15);
        if open > 0 {
            return bytes.len();
        }
        let end = close + if self.dialect == Dialect::Vue { 2 } else { 1 };
        self.span(close..end, TokenKind::Keyword);
        self.mode = if self.in_tag { TAG } else { TEXT };
        self.reset_inner(0);
        end
    }

    /// Lexes the inside of a quoted attribute value at `at`, up to its
    /// closing quote.
    fn value(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let quote = if self.single { b'\'' } else { b'"' };
        let close = bytes[at..]
            .iter()
            .position(|byte| *byte == quote)
            .map(|close| at + close);
        self.content(at..close.unwrap_or(bytes.len()));
        match close {
            Some(close) => {
                self.span(close..close + 1, TokenKind::String);
                self.mode = TAG;
                self.reset_inner(0);
                close + 1
            }
            None => bytes.len(),
        }
    }

    /// Lexes the inside of a script or a style sheet at `at`, up to its
    /// closing tag.
    fn embedded(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let closing: &[u8] = if self.mode == STYLE {
            b"</style"
        } else {
            b"</script"
        };
        let close = find_ignoring_case(bytes, at, closing);
        let end = close.unwrap_or(bytes.len());
        let is_style = self.mode == STYLE;
        if let Some((script, style)) = LANGUAGES.get(self.language as usize) {
            self.hand_over(if is_style { *style } else { *script }, at..end);
        }
        if close.is_some() {
            self.mode = TEXT;
            self.reset_inner(0);
        }
        end
    }
}
