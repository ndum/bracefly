//! The lexer of the languages whose code is made of names, numbers, strings,
//! comments and brackets: C and what came after it, the languages of scripts, SQL
//! and many more. A [`Grammar`] says what is what in each of them; the way through
//! a line is the same for all.
//!
//! The kinds are keywords; strings, with their escapes and the marks of code inside
//! them as keywords and that code in its own colours; numbers; comments; the names of
//! functions where they are defined, and where they are called; types, those of the
//! language and those that a name stands for; fields, keys, constants in capitals and
//! variables with a sign as properties; annotations, attributes and the directives of
//! a preprocessor as metadata.
//!
//! The first slot of the state keeps a string or a comment that goes on, the
//! innermost open bracket and whether a key may come next; the second one
//! the hash of the word that ends a here-document or a raw string of C++.
//! Code inside a string ends with its line.

mod grammar;
mod names;
mod strings;
mod types;

pub(crate) use grammar::*;
use strings::{long_bracket, regex_end};

use std::cell::Cell;

use super::Tokens;
use super::scan::{
    Bracket, Brackets, ahead, group_end, hash, is_name_byte, is_name_start, mark_quoted,
    number_end, run_end, skip_blanks,
};
use super::words::{Words, words};
use crate::theme::TokenKind;

/// The five bits of the mode at the start of a line: 0 for code, or the
/// place of the string that goes on in the grammar, counted from one, or one
/// of the modes below.
const MODE: u32 = 0b1_1111;
/// Inside a comment; the count is its depth.
const IN_COMMENT: u32 = 31;
/// Inside a string in long brackets; the count is that of their `=`.
const IN_LONG_STRING: u32 = 30;
/// The same for a comment.
const IN_LONG_COMMENT: u32 = 29;
/// Inside a raw string of C++.
const IN_RAW: u32 = 28;
/// Inside a string that ends with the byte that the count is.
const IN_PERCENT: u32 = 27;
/// Inside a here-document.
const IN_HERE: u32 = 26;
/// Between `=begin` and `=end`.
const IN_POD: u32 = 25;
/// Behind `__END__`.
const IN_REST: u32 = 24;
/// Where the count starts, eight bits.
const COUNT: u32 = 5;
/// The here-document holds no code.
const LITERAL: u32 = 1 << 13;
/// Where the innermost open bracket starts, two bits.
const BRACKET: u32 = 14;
/// A key may come next.
const KEY: u32 = 1 << 16;
/// Between the word `enum` of PowerShell and the end of its braces.
const LISTS: u32 = 1 << 17;

/// How deep code in strings in code is lexed.
const DEEPEST: usize = 4;

/// The operators that are words behind a dash.
static DASHED: Words = words!(
    "and as band bnot bor bxor contains eq f ge gt in is isnot join le like lt match ne not \
     notcontains notin notlike notmatch or replace shl shr split xor"
);

/// What the token before was, as far as the next one depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// Nothing yet: a line or a statement begins.
    Start,
    Other,
    /// A name, a type or a word that belongs to a declaration.
    Type,
    /// A word that the name of a type follows.
    Class,
    /// A dot or an arrow: a member follows.
    Dot,
    /// `::`; whether the name before it had a type before it.
    Scope(bool),
    /// A word that the name of a function follows.
    Definer,
    /// A word that the name of something else follows, which can have brackets behind
    /// it and is not called.
    Named,
}

/// Whether the second slot belongs to a first one with `state`: it holds the
/// hash of the word that ends what goes on.
pub(super) const fn has_word(state: u32) -> bool {
    matches!(state & MODE, IN_HERE | IN_RAW)
}

/// Lexes `text`, which starts at byte `base` of its line, and returns where
/// the code ends: at a `?>` of PHP, else at the end of the text.
pub(super) fn lex(
    text: &str,
    base: usize,
    state: &mut [u32],
    tokens: &mut Tokens,
    grammar: &'static Grammar,
) -> usize {
    let saved = state[0];
    let innermost = Bracket::from_bits(saved >> BRACKET);
    let mut line = Line::new(text, base, tokens, grammar, 0);
    line.brackets = Brackets::new(innermost);
    line.declares = !matches!(innermost, Bracket::Paren | Bracket::Square);
    line.key = saved & KEY != 0;
    line.lists = saved & LISTS != 0;
    line.word = state.get(1).copied();
    // A signature or the head of a type goes on.
    let first = &text[line.indentation..];
    line.heads = match grammar.capitals {
        // The bases of a type, or what the fields begin with that a constructor fills.
        Capitals::LikeCSharp | Capitals::LikeC => first.starts_with(':'),
        Capitals::Types if line.has(SIGNATURES) => {
            let signs = ["->", "=>", "::"];
            signs.iter().any(|sign| first.starts_with(sign))
        }
        _ => false,
    };
    let at = line.go_on(saved);
    let end = line.run(at);
    if line.mode == 0
        && let Some((word, literal)) = line.here
        && line.word.is_some()
    {
        line.mode = IN_HERE | if literal { LITERAL } else { 0 };
        line.word = Some(word);
    }
    state[0] = line.mode
        | (line.brackets.kept().bits() << BRACKET)
        | (u32::from(line.key && line.mode == 0) * KEY)
        | (u32::from(line.lists) * LISTS);
    if let Some(slot) = state.get_mut(1) {
        *slot = match line.word {
            Some(word) if has_word(line.mode) => word,
            _ => 0,
        };
    }
    end
}

/// The lexer's position in one line, or in the code of a string in it.
struct Line<'a, 't> {
    text: &'a str,
    base: usize,
    tokens: &'t mut Tokens,
    grammar: &'static Grammar,
    /// In how many strings this code lies.
    depth: usize,
    brackets: Brackets,
    before: Before,
    /// A value stands before: a `/` behind it divides.
    value: bool,
    /// Everything in the statement so far can belong to a declaration.
    declares: bool,
    /// Names follow that are a path, as after `import`.
    path: bool,
    /// A label follows, as after `case`: a name before a colon is no key.
    label: bool,
    /// The condition or the head of a statement: a `{` ends it.
    head: bool,
    /// The head of a function or of a type, or a signature, in which names of types
    /// stand; a `{` ends it.
    heads: bool,
    /// Up to where stands what a type or a function is given in `<…>`, which are types.
    given: usize,
    /// Where the last `<` stood whose `>` was looked for, and where that ends; 0 for one
    /// that closes nowhere near.
    angle: Cell<(usize, usize)>,
    /// Behind a `where`, which can say of what type something has to be.
    constrains: bool,
    /// Where the line begins behind its blanks.
    indentation: usize,
    /// A key may come next.
    key: bool,
    /// An `enum` of PowerShell, in whose braces names stand where else commands do.
    lists: bool,
    /// The mode in which the line ends, with its count.
    mode: u32,
    /// The hash in the second slot, if the lexer has one.
    word: Option<u32>,
    /// A here-document starts in the next line: the hash of the word that
    /// ends it, and whether it holds no code.
    here: Option<(u32, bool)>,
}

impl<'a, 't> Line<'a, 't> {
    fn new(
        text: &'a str,
        base: usize,
        tokens: &'t mut Tokens,
        grammar: &'static Grammar,
        depth: usize,
    ) -> Self {
        Self {
            text,
            base,
            tokens,
            grammar,
            depth,
            brackets: Brackets::new(Bracket::None),
            before: Before::Start,
            value: false,
            declares: true,
            path: false,
            label: false,
            head: false,
            heads: false,
            given: 0,
            angle: Cell::new((usize::MAX, 0)),
            constrains: false,
            indentation: skip_blanks(text.as_bytes(), 0),
            key: false,
            lists: false,
            mode: 0,
            word: None,
            here: None,
        }
    }

    const fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    const fn has(&self, bits: u64) -> bool {
        self.grammar.has & bits != 0
    }

    /// The end of the brackets that a `<` at `at` opens, if they close near. Several
    /// ask for the same ones.
    fn angle_end(&self, at: usize) -> Option<usize> {
        let (known, end) = self.angle.get();
        let end = if known == at {
            end
        } else {
            let end = group_end(self.bytes(), at, b'<', b'>').unwrap_or(0);
            self.angle.set((at, end));
            end
        };
        (end > 0).then_some(end)
    }

    fn span(&mut self, range: std::ops::Range<usize>, kind: TokenKind) {
        self.tokens
            .span(self.base + range.start..self.base + range.end, kind);
    }

    /// Lexes from `at` on, up to the end of the line, of the code, or up to
    /// what goes on in the next line; returns where that is.
    fn run(&mut self, mut at: usize) -> usize {
        while at < self.text.len() && self.mode == 0 {
            if self.has(PHP) && self.depth == 0 && self.text[at..].starts_with("?>") {
                break;
            }
            at = self.token(at);
        }
        at
    }

    /// Goes on with what the state `saved` has open, and returns where code
    /// begins again.
    fn go_on(&mut self, saved: u32) -> usize {
        let (text, bytes) = (self.text, self.bytes());
        let count = (saved >> COUNT) & 0xff;
        match saved & MODE {
            0 if self.has(RUBY | PERL) && self.ends_code() => {
                self.span(0..bytes.len(), TokenKind::Keyword);
                self.mode = IN_REST;
                bytes.len()
            }
            0 => 0,
            IN_COMMENT => self.comment_from(0, 0, count.max(1)),
            IN_LONG_STRING => self.long_from(0, 0, count, TokenKind::String),
            IN_LONG_COMMENT => self.long_from(0, 0, count, TokenKind::Comment),
            IN_RAW => self.raw_from(0, 0, self.word.unwrap_or(0)),
            // Only signs of ASCII end such a string.
            IN_PERCENT => self.percent_from(0, 0, count & 0x7f),
            IN_HERE => {
                let start = skip_blanks(bytes, 0);
                let end = run_end(bytes, start, is_name_byte);
                let is_end = self.word == Some(hash(&bytes[start..end]))
                    && (self.has(PHP) || text[end..].trim().is_empty());
                if is_end && end > start {
                    self.span(start..end, TokenKind::Keyword);
                    self.value = true;
                    self.before = Before::Other;
                    return end;
                }
                self.here_document(saved & LITERAL != 0);
                self.mode = saved & (MODE | LITERAL);
                bytes.len()
            }
            IN_POD => {
                self.span(0..bytes.len(), TokenKind::Comment);
                let end = if self.has(PERL) { "=cut" } else { "=end" };
                if !text.starts_with(end) {
                    self.mode = IN_POD;
                }
                bytes.len()
            }
            IN_REST => {
                self.span(0..bytes.len(), TokenKind::Comment);
                self.mode = IN_REST;
                bytes.len()
            }
            row => match self.grammar.strings.get(row as usize - 1) {
                Some(_) => self.string_from(0, 0, row as usize - 1),
                None => 0,
            },
        }
    }

    /// Whether the line ends the code of a file, behind which data stands.
    fn ends_code(&self) -> bool {
        let word = self.text.trim_end();
        word == "__END__" || (self.has(PERL) && word == "__DATA__")
    }

    /// Lexes the token at `at` and returns its end.
    fn token(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        // Most tokens are blanks and names, and before some strings stands a
        // letter.
        if matches!(byte, b' ' | b'\t') {
            return at + 1;
        }
        if is_name_start(byte) {
            return self
                .string(at)
                .or_else(|| self.raw(at))
                .or_else(|| self.quoted_by_word(at))
                .unwrap_or_else(|| self.word(at));
        }
        if byte.is_ascii_digit() {
            return self.number(at);
        }
        if let Some(end) = self.comment(at) {
            return end;
        }
        if let Some(end) = self.string(at).or_else(|| self.special(at)) {
            return end;
        }
        let next = bytes.get(at + 1).copied();
        if byte == b'.' && !self.value && next.is_some_and(|next| next.is_ascii_digit()) {
            return self.number(at);
        }
        // A name of R can begin with a dot.
        let is_dotted = byte == b'.' && self.grammar.in_names.contains(&byte);
        if is_dotted && next.is_some_and(is_name_start) {
            return self.word(at);
        }
        self.punctuation(at)
    }

    /// Notes that a value ends here, which declares nothing.
    const fn ends_value(&mut self) {
        self.before = Before::Other;
        self.value = true;
        self.declares = false;
        self.key = false;
    }

    /// Lexes the number at `at`.
    fn number(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let mut end = number_end(bytes, at);
        while self.has(CPP)
            && bytes.get(end) == Some(&b'\'')
            && bytes.get(end + 1).is_some_and(u8::is_ascii_alphanumeric)
        {
            end = number_end(bytes, end + 1);
        }
        self.span(at..end, TokenKind::Number);
        self.ends_value();
        end
    }

    /// Lexes the comment at `at`, if one starts there: its end.
    fn comment(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let rest = &bytes[at..];
        if let Some((open, _)) = self.grammar.block
            && rest.starts_with(open.as_bytes())
        {
            return Some(self.comment_from(at, at + open.len(), 1));
        }
        let begins_line = at == 0 && self.depth == 0;
        let is_pod = self.has(RUBY) && self.text.starts_with("=begin")
            || self.has(PERL)
                && rest[0] == b'='
                && rest.get(1).is_some_and(u8::is_ascii_alphabetic);
        if begins_line && is_pod {
            self.span(at..bytes.len(), TokenKind::Comment);
            self.mode = IN_POD;
            return Some(bytes.len());
        }
        if self.base + at == 0 && rest.starts_with(b"#!") {
            // The program that runs a script, in its first line.
            self.span(at..bytes.len(), TokenKind::Comment);
            return Some(bytes.len());
        }
        let begins = |mark: &&str| rest.starts_with(mark.as_bytes());
        let mark = self.grammar.comments.iter().find(|mark| begins(mark))?;
        if self.has(HASH_SQUARES) && rest.starts_with(b"#[") {
            return None;
        }
        if self.has(LONG_BRACKETS)
            && let Some((inside, level)) = long_bracket(bytes, at + mark.len())
        {
            return Some(self.long_from(at, inside, level, TokenKind::Comment));
        }
        // A `?>` ends a comment of PHP with its code.
        let tag = self.has(PHP).then(|| self.text[at..].find("?>")).flatten();
        let end = tag.map_or(bytes.len(), |tag| at + tag);
        self.span(at..end, TokenKind::Comment);
        Some(end)
    }

    /// Marks a comment over several lines from `start`, whose inside goes on
    /// at `from`, `depth` deep, and returns its end.
    fn comment_from(&mut self, start: usize, from: usize, mut depth: u32) -> usize {
        let bytes = self.bytes();
        let (open, close) = self.grammar.block.unwrap_or(("", "\n"));
        let nests = self.has(NESTED_COMMENTS);
        let mut at = from;
        while at < bytes.len() {
            if bytes[at..].starts_with(close.as_bytes()) {
                at += close.len();
                depth -= 1;
                if depth == 0 {
                    self.span(start..at, TokenKind::Comment);
                    return at;
                }
            } else if nests && !open.is_empty() && bytes[at..].starts_with(open.as_bytes()) {
                at += open.len();
                depth = (depth + 1).min(0xff);
            } else {
                at += 1;
            }
        }
        self.span(start..bytes.len(), TokenKind::Comment);
        self.mode = IN_COMMENT | (depth << COUNT);
        bytes.len()
    }

    /// Lexes what only some languages have, if it starts at `at`: its end.
    fn special(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let is_name = next.is_some_and(is_name_start);
        let is_first = self.before == Before::Start && self.indentation == at;
        // One annotation can stand behind another one, and behind a name. Only in
        // Python, which has no comments in blocks, the sign can multiply.
        let has_blocks = self.grammar.block.is_some() || self.grammar.keys == Keys::With(b':');
        let is_behind = || has_blocks && at > 0 && bytes[at - 1] == b' ';
        match byte {
            b'@' if is_name && self.has(ANNOTATIONS) && (!self.value || is_behind()) => {
                let in_path = |byte| is_name_byte(byte) || matches!(byte, b'.' | b':');
                let mut end = run_end(bytes, at + 1, in_path);
                while matches!(bytes[end - 1], b'.' | b':') {
                    end -= 1;
                }
                // What defines one in Java is a word of the language.
                if &self.text[at..end] == "@interface" {
                    self.span(at..end, TokenKind::Keyword);
                    self.before = Before::Class;
                } else {
                    // Zig has no annotations, but functions of its own with the sign.
                    let is_called = self.has(TEXT_LINES) && bytes.get(end) == Some(&b'(');
                    let kind = if is_called {
                        TokenKind::Call
                    } else {
                        TokenKind::Metadata
                    };
                    self.span(at..end, kind);
                }
                Some(end)
            }
            b'#' if is_first && self.has(DIRECTIVES) => Some(self.directive(at)),
            b'#' if is_name && self.has(HASH_NAMES) => {
                let end = run_end(bytes, at + 1, is_name_byte);
                self.span(at..end, TokenKind::Metadata);
                Some(end)
            }
            b'#' if next == Some(b'[') && self.has(HASH_SQUARES) => self.attribute(at, at + 1),
            // Behind a value the sign joins two texts.
            b'&' if self.has(ANY_CASE) && self.has(HASH_NAMES) && !self.value => {
                let end = number_with_base(self.text, at)?;
                self.span(at..end, TokenKind::Number);
                self.ends_value();
                Some(end)
            }
            b'[' if next == Some(b'[') && self.has(DOUBLE_SQUARES) => self.attribute(at, at),
            b'[' if is_name
                && self.has(ATTRIBUTES)
                && self.before == Before::Start
                && !matches!(self.brackets.innermost(), Bracket::Paren | Bracket::Square) =>
            {
                self.attribute(at, at)
            }
            b'[' if self.has(CALLED_ATTRIBUTES) => {
                let end = run_end(bytes, at + 1, |byte| is_name_byte(byte) || byte == b'.');
                match bytes.get(end) {
                    Some(b'(') => self.attribute(at, at),
                    Some(b']' | b'[') if is_name => self.named_type(at),
                    _ => None,
                }
            }
            b'[' if self.has(LONG_BRACKETS) => {
                let (inside, level) = long_bracket(bytes, at)?;
                let end = self.long_from(at, inside, level, TokenKind::String);
                self.ends_value();
                Some(end)
            }
            b'-' if self.has(DASH_WORDS) && next.is_some_and(|next| next.is_ascii_alphabetic()) => {
                let end = run_end(bytes, at + 1, is_name_byte);
                let word = &self.text[at + 1..end];
                // `-ceq` and `-ieq` mind the case or do not.
                let bare = word
                    .get(1..)
                    .filter(|_| word.starts_with(['c', 'i', 'C', 'I']));
                if DASHED.has(word, true) || bare.is_some_and(|word| DASHED.has(word, true)) {
                    self.span(at..end, TokenKind::Keyword);
                }
                self.before = Before::Other;
                Some(end)
            }
            b'/' if self.has(REGEX) && !self.divides(at) => {
                let end = regex_end(bytes, at)?;
                let kind = TokenKind::String;
                mark_quoted(self.text, self.base, at..end, kind, true, self.tokens);
                self.ends_value();
                Some(end)
            }
            b'%' if self.has(RUBY) && !self.divides(at) => self.percent(at),
            b':' if self.has(RUBY | SYMBOLS) && (at == 0 || bytes[at - 1] != b':') => {
                self.symbol(at)
            }
            b'~' if self.has(SIGILS) && next.is_some_and(|next| next.is_ascii_alphabetic()) => {
                self.sigil(at)
            }
            b'\\' if next == Some(b'\\') && self.has(TEXT_LINES) => {
                self.span(at..bytes.len(), TokenKind::String);
                self.ends_value();
                Some(bytes.len())
            }
            // `$#rows`, `$/` and `$@` of Perl.
            b'$' if self.has(PERL) && next.is_some_and(|next| b"#/@!,;.&\\0".contains(&next)) => {
                let end = match next {
                    Some(b'#') => run_end(bytes, at + 2, is_name_byte),
                    _ => at + 2,
                };
                self.span(at..end, TokenKind::Property);
                self.ends_value();
                Some(end)
            }
            b'<' if next == Some(b'<') => self.here(at),
            _ if self.grammar.signs.contains(&byte) && (at == 0 || bytes[at - 1] != byte) => {
                let end = self.variable_end(at)?;
                let name = self.text[at..end].trim_start_matches(['$', '@', ':']);
                let kind = if self.grammar.fixed.has(name, true) {
                    TokenKind::Keyword
                } else {
                    TokenKind::Property
                };
                self.span(at..end, kind);
                self.ends_value();
                Some(end)
            }
            _ => None,
        }
    }

    /// The end of the variable whose sign is at `at`, if a name follows it,
    /// or a number behind a `$`.
    fn variable_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        // Two signs in PHP, Ruby and SQL.
        let doubles = bytes[at] != b':' && bytes.get(at + 1) == Some(&bytes[at]);
        let start = at + 1 + usize::from(doubles);
        if bytes[at] != b'$' && !bytes.get(start).copied().is_some_and(is_name_start) {
            return None;
        }
        if bytes[at] == b'$' && bytes.get(start) == Some(&b'{') {
            let window = &bytes[start..ahead(bytes, start)];
            let close = window.iter().position(|byte| *byte == b'}')?;
            return Some(start + close + 1);
        }
        let mut end = run_end(bytes, start, is_name_byte);
        // `$env:Path` in PowerShell.
        if self.has(DASH_WORDS)
            && bytes.get(end) == Some(&b':')
            && bytes.get(end + 1).copied().is_some_and(is_name_start)
        {
            end = run_end(bytes, end + 1, is_name_byte);
        }
        (end > start).then_some(end)
    }

    /// Whether a `/` or a `%` at `at` divides: behind a value, unless a blank
    /// stands before it and none after it, as in `puts /a/`.
    fn divides(&self, at: usize) -> bool {
        let bytes = self.bytes();
        let is_blank = |at: usize| matches!(bytes.get(at), None | Some(b' ' | b'\t' | b'='));
        let is_argument = self.before == Before::Type && at > 0 && is_blank(at - 1);
        self.value && (!is_argument || is_blank(at + 1))
    }

    /// Lexes the line of the preprocessor whose `#` is at `at`, up to where
    /// code follows.
    fn directive(&mut self, at: usize) -> usize {
        let (text, bytes) = (self.text, self.bytes());
        let start = skip_blanks(bytes, at + 1);
        let end = run_end(bytes, start, is_name_byte);
        self.span(at..end, TokenKind::Metadata);
        self.before = Before::Other;
        self.declares = false;
        let after = skip_blanks(bytes, end);
        match &text[start..end] {
            "include" | "include_next" | "import" if bytes.get(after) == Some(&b'<') => {
                let close = text[after..].find('>');
                let close = close.map_or(bytes.len(), |close| after + close + 1);
                self.span(after..close, TokenKind::String);
                close
            }
            "define" => {
                let name = run_end(bytes, after, is_name_byte);
                let kind = if bytes.get(name) == Some(&b'(') {
                    TokenKind::Function
                } else {
                    TokenKind::Property
                };
                self.span(after..name, kind);
                name
            }
            // Words and no code.
            "region" | "endregion" | "error" | "warning" | "pragma" | "nullable" => bytes.len(),
            _ => end,
        }
    }

    /// Marks the attribute from `start` whose first bracket is at `open`, but
    /// for its strings, if it closes in the line: its end.
    fn attribute(&mut self, start: usize, open: usize) -> Option<usize> {
        let bytes = self.bytes();
        let end = group_end(bytes, open, b'[', b']')?;
        let before = (self.before, self.declares, self.key);
        self.tokens.mark(self.base + start, TokenKind::Metadata);
        let mut at = start;
        while at < end {
            if bytes[at].is_ascii()
                && let Some(end) = self.string(at)
            {
                at = end;
                self.tokens.mark(self.base + at, TokenKind::Metadata);
            } else {
                at += 1;
            }
        }
        self.tokens.mark(self.base + end.max(at), TokenKind::Text);
        (self.before, self.declares, self.key) = before;
        self.value = false;
        Some(end.max(at))
    }

    /// Marks the type whose name stands in the brackets from `at` on, such as `[string]`
    /// and `[int[]]`, unless they belong to a pattern such as `*.[ch]`; returns their
    /// end.
    fn named_type(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let is_pattern = |byte: &u8| is_name_byte(*byte) || matches!(byte, b'.' | b'*');
        if at > 0 && bytes.get(at - 1).is_some_and(is_pattern) {
            return None;
        }
        let end = group_end(bytes, at, b'[', b']')?;
        let mut next = at + 1;
        while next < end {
            let part = run_end(&bytes[..end], next, |byte| {
                is_name_byte(byte) || byte == b'.'
            });
            self.span(next..part, TokenKind::Type);
            next = part + 1;
        }
        self.before = Before::Other;
        self.value = true;
        Some(end)
    }

    /// Lexes the code in `range`, which stands in brackets of the head of a function, by
    /// itself.
    fn part(&mut self, range: std::ops::Range<usize>) {
        if self.depth >= DEEPEST || range.is_empty() {
            return;
        }
        let (text, base) = (&self.text[range.clone()], self.base + range.start);
        let mut line = Line::new(text, base, self.tokens, self.grammar, DEEPEST);
        line.heads = self.heads;
        line.run(0);
        self.tokens.mark(self.base + range.end, TokenKind::Text);
    }

    /// Lexes the punctuation at `at`.
    fn punctuation(&mut self, at: usize) -> usize {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let before = std::mem::replace(&mut self.before, Before::Other);
        let value = std::mem::replace(&mut self.value, false);
        self.key = false;
        let stays_type = || match before {
            Before::Type => Before::Type,
            Before::Start => Before::Start,
            _ => Before::Other,
        };
        match byte {
            b'(' | b'<' if before == Before::Definer && self.has(RECEIVERS) => {
                // A receiver or type parameters; the name comes behind them.
                let close = if byte == b'(' { b')' } else { b'>' };
                if let Some(end) = group_end(bytes, at, byte, close) {
                    self.part(at + 1..end - 1);
                    self.before = Before::Definer;
                    return end;
                }
                if byte == b'(' {
                    self.open(byte);
                }
            }
            b'(' | b'[' | b'{' => {
                if byte == b'[' && self.declares {
                    self.before = stays_type();
                }
                self.open(byte);
                if before == Before::Definer && self.has(NAMED_INSIDE) {
                    self.before = Before::Definer;
                }
            }
            b')' | b']' | b'}' => {
                self.brackets.close(Bracket::None);
                self.value = true;
                if byte == b'}' {
                    self.begins_statement();
                    self.lists = false;
                } else if byte == b']' && self.declares {
                    self.before = Before::Type;
                }
            }
            b';' => {
                self.begins_statement();
                self.path = false;
                self.key = true;
            }
            b',' => {
                self.key = true;
                self.before = stays_type();
                // Behind a block it goes on with what stands before that, as with the
                // fields that a constructor of C++ fills.
                if before == Before::Start {
                    self.declares = false;
                    self.heads |= self.has(CPP);
                }
            }
            b'.' if next == Some(b'.') => {
                return run_end(bytes, at, |byte| byte == b'.');
            }
            // `foo.ps1` and `*.ps1` are one word of a command.
            b'.' if self.has(DASH_WORDS) && (!value || before == Before::Type) => {}
            b'.' => self.before = Before::Dot,
            b'$' | b'@' if self.has(SIGNS_AS_DOTS) => self.before = Before::Dot,
            b'?' if next == Some(b'.') => {
                self.before = Before::Dot;
                return at + 2;
            }
            b'-' if next == Some(b'>') && self.has(ARROWS) => {
                // With a blank behind it, it leads to the type of a function.
                if !matches!(bytes.get(at + 2), None | Some(b' ' | b'\t')) {
                    self.before = Before::Dot;
                }
                return at + 2;
            }
            b'&' if before == Before::Definer => self.before = Before::Definer,
            b':' if next == Some(b':') => {
                let typed =
                    matches!(before, Before::Type | Before::Scope(true)) && self.is_typed(at);
                self.before = Before::Scope(typed);
                // `draw :: Harbor -> Picture`
                self.heads |= self.has(SIGNATURES);
                return at + 2;
            }
            b'&' if next == Some(b'&') => {
                self.declares = false;
                return at + 2;
            }
            b'<' if next == Some(b'<') => {
                self.declares = false;
                return at + 2;
            }
            // What stands between a type and a name.
            b'*' | b'&' | b'<' | b'>' | b'?' => self.before = stays_type(),
            b'~' => self.before = Before::Type,
            b':' => {
                self.label = false;
                if self.declares {
                    self.before = Before::Start;
                }
            }
            // An operator with a letter in it, such as `%in%`.
            _ => {
                self.declares = false;
                // `using Rows = System.Collections.Generic.List<int>;`
                self.path = self.path && matches!(byte, b'\\' | b'=');
            }
        }
        if self.path && !matches!(byte, b'.' | b',' | b'*' | b':' | b'\\' | b'{' | b'}' | b'=') {
            self.path = false;
        }
        at + 1
    }

    /// Opens the bracket `byte`.
    fn open(&mut self, byte: u8) {
        match byte {
            b'(' => {
                self.brackets.open(Bracket::Paren);
                self.declares = false;
            }
            b'[' => self.brackets.open(Bracket::Square),
            _ => {
                self.brackets.open(Bracket::Brace);
                self.begins_statement();
                self.key = true;
            }
        }
    }

    /// Notes that the next token begins a statement.
    fn begins_statement(&mut self) {
        self.label = false;
        self.head = false;
        self.heads = false;
        self.before = Before::Start;
        self.declares = !matches!(self.brackets.innermost(), Bracket::Paren | Bracket::Square);
    }
}

/// The end of the number of Visual Basic at `at` that has the letter of its base behind
/// the sign, as `&HFF`, `&O17` and `&B10` do. A sign at its end tells its size.
fn number_with_base(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let base = match bytes.get(at + 1)?.to_ascii_lowercase() {
        b'h' => 16,
        b'o' => 8,
        b'b' => 2,
        _ => return None,
    };
    let end = run_end(bytes, at + 2, is_name_byte);
    let sizes = |own: char| matches!(own.to_ascii_lowercase(), 'i' | 'l' | 's' | 'u');
    let digits = text[at + 2..end].trim_end_matches(sizes);
    let is_number = !digits.is_empty()
        && digits
            .chars()
            .all(|digit| digit == '_' || digit.is_digit(base));
    is_number.then(|| end + usize::from(bytes.get(end) == Some(&b'&')))
}

#[cfg(test)]
mod tests {
    use super::IN_REST;
    use crate::lang::{BUILT_IN, Lexer};

    #[test]
    fn every_kind_of_string_has_a_number_in_the_state() {
        let shared =
            BUILT_IN
                .into_iter()
                .filter_map(|language| match language.definition().lexer {
                    Lexer::Shared(grammar) => Some(grammar),
                    _ => None,
                });
        for grammar in shared.chain([&super::super::php::GRAMMAR]) {
            assert!(grammar.strings.len() < IN_REST as usize, "{grammar:?}");
            for quotes in grammar.strings {
                assert!(!quotes.open.is_empty() && !quotes.close.is_empty());
                assert!(quotes.prefixes.iter().all(|prefix| prefix.len() <= 3));
            }
        }
    }
}
