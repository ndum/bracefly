//! The lexer of CSS and of the two languages that are built on it, SCSS and Less:
//! selectors as metadata, property names as properties, at-rules as keywords,
//! functions and mixins as calls, numbers with their units and colours as numbers,
//! strings with their escapes, `!important` as a keyword, and comments. The state
//! keeps a comment that goes on in the next line, a value that does, and the depth
//! of open blocks.
//!
//! Inside a block, a name followed by a colon starts a declaration unless a
//! `{` comes before the next `;` or `}`, which makes it a nested selector.
//!
//! SCSS and Less have comments up to the end of the line, variables, which
//! show as properties, and code in `#{…}` and `@{…}` inside names and
//! strings, whose marks are keywords. The names that `@mixin` and `@function`
//! define are those of functions.

use super::Tokens;
use super::scan::{
    ahead, group_end, is_name_byte, is_name_start, mark_quoted, number_end, quoted_end, run_end,
    skip_blanks,
};
use super::words::{Words, words};
use crate::theme::TokenKind;

/// The flavour of the language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    Css,
    Scss,
    Less,
}

/// A comment goes on in the next line.
const COMMENT: u32 = 1;
/// A declaration's value goes on in the next line.
const VALUE: u32 = 2;
/// Where the depth of open blocks starts, eight bits.
const DEPTH: u32 = 2;

/// The state at the start of a list of declarations, as in an HTML `style`
/// attribute.
pub(super) const DECLARATIONS: u32 = 1 << DEPTH;

/// The at-rules of CSS and Less; any other name behind an `@` is a variable
/// in Less.
pub(crate) static RULES: Words = words!(
    "charset container counter-style font-face font-feature-values font-palette-values \
     import keyframes layer media namespace page plugin position-try property scope \
     starting-style supports view-transition"
);

/// The rules of SCSS that hold a condition, a loop or names, with words of
/// their own.
pub(crate) static CONTROLS: Words = words!("each else for forward if return use while");

/// Those words, and the ones of a condition in Less.
static CONTROL_WORDS: Words = words!("and as from hide if in not or show through to with");

/// The properties of CSS that are used most, and words for their values; the
/// lexer takes any name before a colon for a property.
pub(crate) static PROPERTIES: Words = words!(
    "accent-color align-content align-items align-self all animation animation-delay \
     animation-direction animation-duration animation-fill-mode animation-iteration-count \
     animation-name animation-play-state animation-timeline animation-timing-function \
     appearance aspect-ratio backdrop-filter backface-visibility background \
     background-attachment background-blend-mode background-clip background-color \
     background-image background-origin background-position background-repeat \
     background-size block-size border border-block border-block-end border-block-start \
     border-bottom border-bottom-color border-bottom-left-radius border-bottom-right-radius \
     border-bottom-style border-bottom-width border-collapse border-color border-image \
     border-inline border-inline-end border-inline-start border-left border-left-color \
     border-left-style border-left-width border-radius border-right border-right-color \
     border-right-style border-right-width border-spacing border-style border-top \
     border-top-color border-top-left-radius border-top-right-radius border-top-style \
     border-top-width border-width bottom box-decoration-break box-shadow box-sizing \
     break-after break-before break-inside caption-side caret-color clear clip-path color \
     color-scheme column-count column-fill column-gap column-rule column-span column-width \
     columns contain container container-name container-type content content-visibility \
     counter-increment counter-reset cursor direction display empty-cells filter flex \
     flex-basis flex-direction flex-flow flex-grow flex-shrink flex-wrap float font \
     font-family font-feature-settings font-kerning font-size font-size-adjust font-stretch \
     font-style font-synthesis font-variant font-variant-numeric font-variation-settings \
     font-weight gap grid grid-area grid-auto-columns grid-auto-flow grid-auto-rows \
     grid-column grid-column-end grid-column-start grid-row grid-row-end grid-row-start \
     grid-template grid-template-areas grid-template-columns grid-template-rows height \
     hyphens image-rendering inline-size inset inset-block inset-inline isolation \
     justify-content justify-items justify-self left letter-spacing line-break line-clamp \
     line-height list-style list-style-image list-style-position list-style-type margin \
     margin-block margin-block-end margin-block-start margin-bottom margin-inline \
     margin-inline-end margin-inline-start margin-left margin-right margin-top mask \
     mask-image mask-position mask-repeat mask-size max-block-size max-height \
     max-inline-size max-width min-block-size min-height min-inline-size min-width \
     mix-blend-mode object-fit object-position opacity order orphans outline outline-color \
     outline-offset outline-style outline-width overflow overflow-anchor overflow-wrap \
     overflow-x overflow-y overscroll-behavior padding padding-block padding-block-end \
     padding-block-start padding-bottom padding-inline padding-inline-end \
     padding-inline-start padding-left padding-right padding-top perspective \
     perspective-origin place-content place-items place-self pointer-events position quotes \
     resize right rotate row-gap scale scroll-behavior scroll-margin scroll-padding \
     scroll-snap-align scroll-snap-type scrollbar-color scrollbar-gutter scrollbar-width \
     shape-outside tab-size table-layout text-align text-align-last text-decoration \
     text-decoration-color text-decoration-line text-decoration-style \
     text-decoration-thickness text-emphasis text-indent text-justify text-orientation \
     text-overflow text-rendering text-shadow text-transform text-underline-offset \
     text-wrap top touch-action transform transform-origin transform-style transition \
     transition-delay transition-duration transition-property transition-timing-function \
     translate unicode-bidi user-select vertical-align view-transition-name visibility \
     white-space widows width will-change word-break word-spacing writing-mode z-index zoom"
);
pub(crate) static VALUES: Words = words!(
    "absolute auto baseline block bold border-box center column contain cover dashed \
     fit-content fixed flex-end flex-start hidden inherit initial inline inline-block \
     inline-flex max-content min-content none normal nowrap pointer relative repeat revert \
     row scroll solid space-around space-between space-evenly static sticky stretch \
     transparent unset uppercase visible wrap"
);

/// Whether `byte` may be part of a CSS name.
const fn is_css_name(byte: u8) -> bool {
    is_name_byte(byte) || byte == b'-'
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(
    text: &str,
    base: usize,
    state: &mut [u32],
    tokens: &mut Tokens,
    dialect: Dialect,
) {
    let saved = state[0];
    let mut line = Line {
        text,
        base,
        tokens,
        dialect,
        comment: false,
        value: saved & VALUE != 0,
        depth: (saved >> DEPTH) & 0xff,
        prelude: false,
        control: false,
        defines: false,
        includes: false,
        arguments: 0,
    };
    let mut at = 0;
    if saved & COMMENT != 0 {
        at = line.comment_from(0, 0);
    }
    while at < text.len() {
        at = line.token(at);
    }
    state[0] = (u32::from(line.comment) * COMMENT)
        | (u32::from(line.value) * VALUE)
        | (line.depth << DEPTH);
}

/// The lexer's position in one line.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
    dialect: Dialect,
    /// A comment goes on in the next line.
    comment: bool,
    /// Inside the value of a declaration.
    value: bool,
    /// The depth of open blocks.
    depth: u32,
    /// Inside the prelude of an at-rule, up to its `{` or `;`.
    prelude: bool,
    /// The prelude has words of its own.
    control: bool,
    /// The name of a function follows.
    defines: bool,
    /// The name of a mixin follows, which is called without brackets too.
    includes: bool,
    /// The open brackets around the arguments of a mixin of Less.
    arguments: usize,
}

impl<'a> Line<'a, '_> {
    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Lexes the token at `at` and returns its end.
    fn token(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match byte {
            b' ' | b'\t' => at + 1,
            b'/' if next == Some(b'*') => self.comment_from(at, at + 2),
            b'/' if next == Some(b'/') && self.dialect != Dialect::Css => {
                self.span(at..bytes.len(), TokenKind::Comment);
                bytes.len()
            }
            b'"' | b'\'' => self.string(at),
            b'{' => {
                self.depth = (self.depth + 1).min(0xff);
                self.ends_part();
                at + 1
            }
            b'}' => {
                self.depth = self.depth.saturating_sub(1);
                self.value = false;
                at + 1
            }
            b';' if self.arguments == 0 => {
                self.ends_part();
                at + 1
            }
            _ => {
                if let Some(end) = self.interpolation_end(at) {
                    if !self.value && !self.prelude && self.declaration_follows(at) {
                        return self.declaration(at);
                    }
                    self.interpolation(at, end);
                    end
                } else if let Some(end) = self.variable(at) {
                    end
                } else if byte == b'@'
                    && next.is_some_and(|next| is_name_start(next) || next == b'-')
                {
                    self.rule(at)
                } else if self.value || self.prelude || self.arguments > 0 {
                    self.value_token(at)
                } else if self.depth > 0
                    && (is_name_start(byte) || byte == b'-')
                    && self.declaration_follows(at)
                {
                    self.declaration(at)
                } else {
                    self.selector_token(at)
                }
            }
        }
    }

    /// Notes that a value or a prelude is over.
    const fn ends_part(&mut self) {
        self.value = false;
        self.prelude = false;
        self.control = false;
        self.defines = false;
        self.includes = false;
        self.arguments = 0;
    }

    /// Marks a comment from `start`, whose inside starts at `inside`, and
    /// returns its end.
    fn comment_from(&mut self, start: usize, inside: usize) -> usize {
        let close = self.text[inside..].find("*/");
        self.comment = close.is_none();
        let end = close.map_or(self.text.len(), |close| inside + close + 2);
        self.span(start..end, TokenKind::Comment);
        end
    }

    /// Lexes the string at `at`, with the code inside it.
    fn string(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let (end, _) = quoted_end(bytes, at + 1, &[bytes[at]], true);
        // From where on it is not marked yet, and where to look next.
        let (mut from, mut inside) = (at, at + 1);
        while inside < end {
            let code = self.interpolation_end(inside).filter(|code| *code <= end);
            if let Some(code) = code {
                self.quoted(from..inside);
                self.interpolation(inside, code);
                (from, inside) = (code, code);
            } else {
                inside += 1 + usize::from(bytes[inside] == b'\\');
            }
        }
        self.quoted(from..end);
        end
    }

    /// Marks `range` of a string.
    fn quoted(&mut self, range: std::ops::Range<usize>) {
        let kind = TokenKind::String;
        mark_quoted(self.text, self.base, range, kind, true, self.tokens);
    }

    /// The end of the code in braces at `at`, if one starts there: `#{…}` in
    /// SCSS and `@{…}` in Less.
    fn interpolation_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let sign = match self.dialect {
            Dialect::Css => return None,
            Dialect::Scss => b'#',
            Dialect::Less => b'@',
        };
        if bytes.get(at) != Some(&sign) || bytes.get(at + 1) != Some(&b'{') {
            return None;
        }
        group_end(bytes, at + 1, b'{', b'}')
    }

    /// Lexes the code in braces from `at` to `end`.
    fn interpolation(&mut self, at: usize, end: usize) {
        self.span(at..at + 2, TokenKind::Keyword);
        let is_name = self.dialect == Dialect::Less;
        if is_name {
            self.span(at + 2..end - 1, TokenKind::Property);
        } else {
            let mut code = Line {
                text: &self.text[..end - 1],
                base: self.base,
                tokens: self.tokens,
                dialect: self.dialect,
                comment: false,
                value: true,
                depth: 0,
                prelude: false,
                control: false,
                defines: false,
                includes: false,
                arguments: 0,
            };
            let mut at = at + 2;
            while at < code.text.len() {
                at = code.token(at);
            }
        }
        self.span(end - 1..end, TokenKind::Keyword);
    }

    /// Lexes the variable at `at`, if one starts there: `$name` in SCSS, and
    /// `@name` in Less when it is no rule. A colon behind it starts its value.
    fn variable(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let start = match (self.dialect, bytes[at]) {
            (Dialect::Scss, b'$') => at + 1,
            (Dialect::Less, b'@') => run_end(bytes, at, |byte| byte == b'@'),
            _ => return None,
        };
        let end = run_end(bytes, start, is_css_name);
        let is_inside = self.value || self.arguments > 0;
        let name = &self.text[start..end];
        // `@@name` is the variable that another one names.
        let is_alone = start == at + 1;
        let is_rule = is_alone && !is_inside && (RULES.has(name, false) || name.starts_with('-'));
        if end == start {
            // Signs without a name.
            return Some(start);
        }
        if self.dialect == Dialect::Less && is_rule {
            return None;
        }
        self.span(at..end, TokenKind::Property);
        let colon = skip_blanks(bytes, end);
        if !is_inside && !self.prelude && bytes.get(colon) == Some(&b':') {
            self.value = true;
            return Some(colon + 1);
        }
        Some(end)
    }

    /// Lexes the name of the at-rule at `at`.
    fn rule(&mut self, at: usize) -> usize {
        let end = run_end(self.bytes(), at + 1, is_css_name);
        self.span(at..end, TokenKind::Keyword);
        self.prelude = true;
        if self.dialect == Dialect::Scss {
            let name = &self.text[at + 1..end];
            self.control = CONTROLS.has(name, false);
            self.defines = matches!(name, "function" | "mixin");
            self.includes = name == "include";
        }
        end
    }

    /// The end of the name at `at`, with the code inside it, as far as the
    /// look-ahead goes.
    fn name_end(&self, at: usize) -> usize {
        let (bytes, limit) = (self.bytes(), ahead(self.bytes(), at));
        let mut end = run_end(bytes, at, is_css_name);
        while end < limit
            && let Some(code) = self.interpolation_end(end)
        {
            end = run_end(bytes, code, is_css_name);
        }
        end
    }

    /// Where the colon stands behind the name of a declaration that ends at
    /// `end`. In Less `+` and `+_` can stand before it, which add a value.
    fn colon_after(&self, end: usize) -> usize {
        let bytes = self.bytes();
        let adds = self.dialect == Dialect::Less && bytes.get(end) == Some(&b'+');
        let end = end + usize::from(adds);
        let end = end + usize::from(adds && bytes.get(end) == Some(&b'_'));
        skip_blanks(bytes, end)
    }

    /// Whether the name at `at` starts a declaration: a colon follows it,
    /// and no `{` comes before the next `;` or `}` or the end of the line (or
    /// of the look-ahead).
    fn declaration_follows(&self, at: usize) -> bool {
        let bytes = self.bytes();
        let colon = self.colon_after(self.name_end(at));
        if bytes.get(colon) != Some(&b':') {
            return false;
        }
        let limit = ahead(bytes, colon);
        let mut index = colon;
        while index < limit {
            if let Some(code) = self.interpolation_end(index) {
                index = code;
                continue;
            }
            match bytes[index] {
                b'{' => return false,
                b';' | b'}' => return true,
                quote @ (b'"' | b'\'') => {
                    index = quoted_end(&bytes[..limit], index + 1, &[quote], true).0;
                }
                _ => index += 1,
            }
        }
        true
    }

    /// Lexes the name of the declaration at `at` and the colon behind it,
    /// which starts the value.
    fn declaration(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let end = self.name_end(at);
        let mut at = at;
        while at < end {
            if let Some(code) = self.interpolation_end(at) {
                self.interpolation(at, code);
                at = code;
            } else {
                let part = run_end(bytes, at, is_css_name);
                self.span(at..part, TokenKind::Property);
                at = part;
            }
        }
        self.value = true;
        self.colon_after(end) + 1
    }

    /// The end of the flag behind the `!` at `at`, such as `!important`, if
    /// one is there.
    fn flag_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let start = skip_blanks(bytes, at + 1);
        let end = run_end(bytes, start, is_css_name);
        let flag = &self.text[start..end];
        let is_flag = flag.eq_ignore_ascii_case("important")
            || (self.dialect == Dialect::Scss && matches!(flag, "default" | "global" | "optional"));
        is_flag.then_some(end)
    }

    /// Marks the token of a value or an at-rule's prelude at `at` and returns
    /// its end.
    fn value_token(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        if self.arguments > 0 && matches!(byte, b'(' | b')') {
            if byte == b'(' {
                self.arguments += 1;
            } else {
                self.arguments -= 1;
            }
            return at + 1;
        }
        let starts_number = |from: usize| {
            bytes.get(from).is_some_and(u8::is_ascii_digit)
                || (bytes.get(from) == Some(&b'.')
                    && bytes.get(from + 1).is_some_and(u8::is_ascii_digit))
        };
        if starts_number(at) || (matches!(byte, b'+' | b'-') && starts_number(at + 1)) {
            let start = if starts_number(at) { at } else { at + 1 };
            let mut end = number_end(bytes, start);
            // The unit: letters, or a percent sign.
            end = run_end(bytes, end, |byte| byte.is_ascii_alphabetic());
            if bytes.get(end) == Some(&b'%') {
                end += 1;
            }
            self.span(at..end, TokenKind::Number);
            return end;
        }
        if byte == b'#' && next.is_some_and(|next| next.is_ascii_alphanumeric()) {
            let end = run_end(bytes, at + 1, |byte| byte.is_ascii_alphanumeric());
            self.span(at..end, TokenKind::Number);
            return end;
        }
        if byte == b'!' {
            let Some(end) = self.flag_end(at) else {
                return at + 1;
            };
            self.span(at..end, TokenKind::Keyword);
            return end;
        }
        if is_name_start(byte) || byte == b'-' || byte == b'\\' {
            return self.value_name(at);
        }
        at + 1
    }

    /// Marks the name at `at` in a value or an at-rule's prelude and returns
    /// its end.
    fn value_name(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let end = run_end(bytes, at, |byte| is_css_name(byte) || byte == b'\\');
        if end == at {
            return at + 1;
        }
        let name = &self.text[at..end];
        let colon = bytes.get(skip_blanks(bytes, end)) == Some(&b':');
        let extends = self.dialect != Dialect::Css;
        let is_called = bytes.get(end) == Some(&b'(');
        // `@include harbor.tide;`, where the name stands behind that of a module
        let is_included = self.includes && bytes.get(end) != Some(&b'.');
        self.includes &= !is_included;
        if std::mem::take(&mut self.defines) {
            self.span(at..end, TokenKind::Function);
        } else if name.starts_with("--") || ((self.prelude || extends) && colon) {
            self.span(at..end, TokenKind::Property);
        } else if (self.control && CONTROL_WORDS.has(name, false))
            || (extends && matches!(name, "true" | "false" | "null"))
        {
            self.span(at..end, TokenKind::Keyword);
        } else if is_called || is_included {
            self.span(at..end, TokenKind::Call);
        }
        if is_called && name.eq_ignore_ascii_case("url") {
            // An address without quotes is a string up to the bracket.
            let inside = skip_blanks(bytes, end + 1);
            if !matches!(bytes.get(inside), Some(b'"' | b'\'')) {
                let close = bytes[inside..]
                    .iter()
                    .position(|byte| *byte == b')')
                    .map_or(bytes.len(), |close| inside + close);
                self.span(inside..close, TokenKind::String);
                return close;
            }
        }
        end
    }

    /// Marks the token of a selector at `at` and returns its end: names,
    /// classes, ids, pseudo-classes and attribute names as metadata.
    fn selector_token(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let start = match byte {
            b'.' | b'#' | b'%' => at + 1,
            b':' => run_end(bytes, at, |byte| byte == b':'),
            b'&' | b'*' => {
                self.span(at..at + 1, TokenKind::Metadata);
                return at + 1;
            }
            // Behind a mixin of Less.
            b'!' if self.dialect == Dialect::Less => return self.value_token(at),
            _ if is_css_name(byte) || byte >= 0x80 => at,
            _ => return at + 1,
        };
        let end = run_end(bytes, start, |byte| is_css_name(byte) || byte == b'%');
        if end == start && start > at && byte != b':' {
            if self.interpolation_end(start).is_some() {
                self.span(at..start, TokenKind::Metadata);
            }
            return start;
        }
        if self.dialect == Dialect::Less {
            if &self.text[at..end] == "when" {
                // The condition of a mixin.
                self.span(at..end, TokenKind::Keyword);
                self.prelude = true;
                self.control = true;
                return end;
            }
            if matches!(byte, b'.' | b'#') && bytes.get(end) == Some(&b'(') {
                self.span(at..end, TokenKind::Metadata);
                self.arguments = 1;
                return end + 1;
            }
        }
        self.span(at..end.max(start), TokenKind::Metadata);
        end.max(at + 1)
    }
}
