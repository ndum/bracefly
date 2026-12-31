//! The names of the shared lexer: which of them are keywords, keys, fields and
//! constants, and which one is that of a function defined there. What is a type and
//! what is called stands in [`super::types`].

use super::{
    ANY_CASE, ASSIGNED, BLOCKS, Before, CPP, Capitals, DASH_WORDS, DIRECTIVES, EQUATIONS, FIELDS,
    Keys, Line, METHODS, NO_CONSTANTS, RECEIVERS, RUBY, SIGNATURES, SYMBOLS, TRAILING_BLOCKS,
    TYPED,
};
use crate::lex::scan::{
    Bracket, ahead, before_blanks, group_end, is_constant, is_name_byte, is_name_start, run_end,
    skip_blanks,
};
use crate::lex::words::{Words, words};
use crate::theme::TokenKind;

/// The words after which nothing is declared in the languages with
/// [`TYPED`].
static STATEMENTS: Words = words!(
    "alignof as assert await break case catch checked co_await co_return co_yield continue \
     default delete do else false finally fixed for foreach goto if import in instanceof is \
     lock namespace new null nullptr package rethrow return sizeof stackalloc super switch \
     synchronized this throw true try typeof using while with yield"
);

/// The keywords that stand for a value, so that a `/` behind them divides.
static VALUES: Words = words!("end false nil null self super this true");

/// The words that the name of a type follows, so that `record Point(…)`
/// defines no function.
static CLASSES: Words = words!("class concept enum interface mixin record struct trait union");

/// The words whose statement has a head without brackets around it, up to its
/// block, as a type has behind those of [`CLASSES`].
static HEADS: Words = words!("for guard if in switch when while");

/// The words of SQL behind which no function stands but a table, an index or what
/// else has its columns in brackets behind its name.
static NAMING: Words =
    words!("constraint exists index into key on references table update view with");

impl Line<'_, '_> {
    /// Lexes the name or keyword at `at`.
    pub(super) fn word(&mut self, at: usize) -> usize {
        let (in_names, bytes) = (self.grammar.in_names, self.bytes());
        let in_name = |byte: u8| is_name_byte(byte) || in_names.contains(&byte);
        let mut end = run_end(bytes, at, in_name);
        while in_names.contains(&bytes[end - 1]) {
            end -= 1;
        }
        let word = &self.text[at..end];
        let before = std::mem::replace(&mut self.before, Before::Type);
        let key = std::mem::take(&mut self.key);
        let behind_value = std::mem::replace(&mut self.value, true);
        if before == Before::Definer
            && let Some(end) = self.defined(at, end)
        {
            return end;
        }
        // The sign belongs to the name of a function in Ruby and Elixir.
        let is_sign = |byte: &u8| matches!(byte, b'?' | b'!');
        let has_sign = self.has(RUBY | SYMBOLS)
            && bytes.get(end).is_some_and(is_sign)
            && bytes.get(end + 1) != Some(&b'=');
        let after = skip_blanks(bytes, end + usize::from(has_sign));
        let is_signature = self.has(SIGNATURES) && at + self.base == 0 && {
            let behind = &bytes[after..];
            behind.starts_with(b"::") && behind.get(2) != Some(&b':')
        };
        let is_defined = is_signature
            || (self.has(ASSIGNED) && self.is_assigned_function(after))
            || (self.has(METHODS) && self.is_method(at))
            || (self.has(EQUATIONS) && self.is_equation(after));
        let kind = if is_defined {
            Some(TokenKind::Function)
        } else if before == Before::Dot {
            self.member(at..end, after)
        } else if before == Before::Class && self.says_more(word, after) {
            self.before = Before::Class;
            Some(TokenKind::Property)
        } else if self.is_key(word, end, after, key) {
            self.before = Before::Other;
            Some(TokenKind::Property)
        } else if self.is_keyword(at..end, after, before) {
            // The comment of Visual Basic that begins with a word.
            if self.has(ANY_CASE) && word.eq_ignore_ascii_case("rem") {
                self.span(at..bytes.len(), TokenKind::Comment);
                return bytes.len();
            }
            self.keyword(word);
            if self.has(DASH_WORDS) && before == Before::Start {
                self.heads = CLASSES.has(word, true);
                self.lists |= word.eq_ignore_ascii_case("enum");
            }
            Some(if self.is_own_type(word) {
                TokenKind::Type
            } else {
                TokenKind::Keyword
            })
        } else {
            self.name(at..end, after, before, behind_value)
        };
        match kind {
            Some(TokenKind::Call) if has_sign => end += 1,
            Some(TokenKind::Function) => self.heads |= self.grammar.capitals == Capitals::LikeC,
            // A function that an interface of Go asks for: `Load(Context) error`.
            Some(TokenKind::Call) if before == Before::Start => {
                self.heads |= self.grammar.capitals == Capitals::LikeGo && self.gives(after);
            }
            _ => {}
        }
        if let Some(kind) = kind {
            self.span(at..end, kind);
        }
        let is_given = bytes.get(end) == Some(&b'<')
            && matches!(
                self.grammar.capitals,
                Capitals::LikeC | Capitals::LikeCSharp
            )
            && matches!(
                kind,
                Some(TokenKind::Call | TokenKind::Keyword | TokenKind::Type)
            );
        if is_given && end >= self.given {
            self.given = self.angle_end(end).unwrap_or(0);
        }
        end
    }

    /// Whether `word` is a macro of C that says more of the type whose name follows at
    /// `after`, as in `class EXPORT Harbor`.
    fn says_more(&self, word: &str, after: usize) -> bool {
        let bytes = self.bytes();
        let next = &self.text[after..run_end(bytes, after, is_name_byte)];
        self.grammar.capitals == Capitals::LikeC
            && is_constant(word)
            && next.starts_with(|own: char| own.is_alphabetic() || own == '_')
            && !self.grammar.keywords.has(next, false)
    }

    /// Whether behind the brackets at `at` stands what a function gives.
    fn gives(&self, at: usize) -> bool {
        let bytes = self.bytes();
        group_end(bytes, at, b'(', b')').is_some_and(|end| {
            let next = bytes.get(skip_blanks(bytes, end));
            next.is_some_and(|next| is_name_start(*next) || matches!(next, b'(' | b'*' | b'['))
                && bytes.get(end) == Some(&b' ')
        })
    }

    /// Whether `word` is a constant in capitals.
    fn is_constant(&self, word: &str) -> bool {
        !self.has(NO_CONSTANTS) && is_constant(word)
    }

    /// The kind of the name in `range` behind a dot; `after` is what follows it.
    fn member(&mut self, range: std::ops::Range<usize>, after: usize) -> Option<TokenKind> {
        let word = &self.text[range.clone()];
        if self.has(DASH_WORDS) {
            self.before = Before::Other;
        }
        if self.path {
            return self.is_type_of_path(range).then_some(TokenKind::Type);
        }
        // `Name.class` in Java, `Name.self` in Swift.
        let is_own = matches!(word, "class" | "new" | "self" | "super" | "this")
            && self.has(FIELDS)
            && !self.has(ANY_CASE);
        if is_own && self.grammar.keywords.has(word, false) {
            return Some(TokenKind::Keyword);
        }
        if self.is_constant(word) {
            Some(self.constant(range, after, Before::Dot))
        } else if self.is_type_of_member(range.clone(), after) {
            Some(TokenKind::Type)
        } else if self.has(RUBY) || self.is_call(range, after, Before::Dot, false) {
            // Behind a dot stand only functions in Ruby.
            Some(TokenKind::Call)
        } else {
            self.has(FIELDS).then_some(TokenKind::Property)
        }
    }

    /// Whether the word in `range` is a keyword behind `before`; `after` is
    /// what follows it.
    fn is_keyword(&self, range: std::ops::Range<usize>, after: usize, before: Before) -> bool {
        let (word, any_case) = (&self.text[range.clone()], self.has(ANY_CASE));
        let start = range.start;
        let is_one = self.grammar.keywords.has(word, any_case)
            || (self.grammar.contextual.has(word, any_case)
                && self.declaration_follows(range, after, before));
        is_one && !self.is_marked(start)
    }

    /// Whether the `@` before the name at `start` says that it is no word of the
    /// language, as in `new { @class = "wide" }` of C#.
    pub(super) fn is_marked(&self, start: usize) -> bool {
        self.grammar.capitals == Capitals::LikeCSharp && self.text[..start].ends_with('@')
    }

    /// The kind of the name in `range` behind `before` that is no keyword;
    /// `after` is what follows it, and `behind_value` whether a value stands before it.
    fn name(
        &self,
        range: std::ops::Range<usize>,
        after: usize,
        before: Before,
        behind_value: bool,
    ) -> Option<TokenKind> {
        if self.path {
            return self.is_type_of_path(range).then_some(TokenKind::Type);
        }
        if before == Before::Class {
            return Some(TokenKind::Type);
        }
        if self.lists && self.brackets.innermost() == Bracket::Brace {
            return Some(TokenKind::Property);
        }
        let next = self.bytes().get(after);
        let has_label = after > range.end && matches!(next, Some(b'"' | b'a'..=b'z'));
        let is_block = self.has(BLOCKS) && (next == Some(&b'{') || has_label);
        let is_constant = self.is_constant(&self.text[range.clone()]);
        if is_block && before == Before::Start {
            Some(TokenKind::Keyword)
        } else if is_constant && before != Before::Type {
            Some(self.constant(range, after, before))
        } else if self.defines(range.start, after, before) {
            Some(TokenKind::Function)
        } else if is_constant {
            Some(self.constant(range, after, before))
        } else if self.is_type(range.clone(), after, before) {
            Some(TokenKind::Type)
        } else {
            let is_call = self.is_call(range, after, before, behind_value);
            is_call.then_some(TokenKind::Call)
        }
    }

    /// Notes what the keyword `word` says of what follows it.
    fn keyword(&mut self, word: &str) {
        let (grammar, any_case) = (self.grammar, self.has(ANY_CASE));
        self.value = VALUES.has(word, false);
        // `using var file = File.OpenRead(path)`
        self.path &= word != "var";
        if !self.path && grammar.definers.has(word, any_case) {
            self.before = Before::Definer;
        } else if self.path || grammar.paths.has(word, any_case) {
            self.path = true;
            self.before = Before::Other;
        } else if STATEMENTS.has(word, false) {
            self.declares = false;
            self.before = Before::Other;
        } else if CLASSES.has(word, any_case) {
            self.before = Before::Class;
        }
        if any_case && self.has(NO_CONSTANTS) && !self.has(FIELDS) && NAMING.has(word, true) {
            self.before = Before::Named;
        }
        if grammar.before_types.has(word, any_case) {
            self.before = Before::Class;
        }
        self.heads |= match grammar.capitals {
            Capitals::LikeCSharp => CLASSES.has(word, false),
            Capitals::LikeGo => grammar.definers.has(word, false),
            _ => false,
        };
        self.constrains |= word == "where";
        self.label = self.label || word == "case";
        self.head = self.head || HEADS.has(word, false) || CLASSES.has(word, false);
    }

    /// Whether the name `word` that ends at `end`, with `after` behind the
    /// blanks that follow it, is a key; `key` is whether one may come here.
    fn is_key(&self, word: &str, end: usize, after: usize, key: bool) -> bool {
        let bytes = self.bytes();
        // Ruby has no labels.
        if (self.label || word == "default") && !self.has(RUBY) {
            return false;
        }
        let sign = match self.grammar.keys {
            Keys::Nowhere => return false,
            Keys::With(sign) => sign,
            Keys::InBraces(sign) | Keys::First(sign) => {
                let is_first = key || matches!(self.grammar.keys, Keys::InBraces(_));
                if !is_first || self.brackets.innermost() != Bracket::Brace {
                    return false;
                }
                sign
            }
        };
        // A colon belongs to the name, and an equals sign stands alone.
        let at = if sign == b':' { end } else { after };
        bytes.get(at) == Some(&sign)
            && !matches!(bytes.get(at + 1), Some(b'=' | b':' | b'>' | b'~'))
    }

    /// Whether the word in `range` that is a keyword only at times is one
    /// here; `after` is what follows the blanks behind it.
    fn declaration_follows(
        &self,
        range: std::ops::Range<usize>,
        after: usize,
        before: Before,
    ) -> bool {
        let bytes = self.bytes();
        let word = &self.text[range.clone()];
        match bytes.get(after) {
            Some(b'{') => true,
            // `extension (own: String)` of Scala
            Some(b'(') if word == "extension" => after > range.end,
            // `get() = field` and `set(value) {` in a property of Kotlin.
            Some(b'(')
                if matches!(word, "get" | "set")
                    && matches!(before, Before::Start | Before::Type) =>
            {
                let behind = group_end(bytes, after, b'(', b')');
                let behind = behind.map(|end| skip_blanks(bytes, end));
                matches!(behind.and_then(|at| bytes.get(at)), Some(b'=' | b'{'))
            }
            // `get;`, `private set;` and `get => …` in a property of C#.
            Some(b';') => {
                let words = before_blanks(&self.text[..range.start]);
                let modifiers = ["internal", "private", "protected"];
                before == Before::Start || modifiers.iter().any(|word| words.ends_with(word))
            }
            Some(b'=') => before == Before::Start && bytes.get(after + 1) == Some(&b'>'),
            Some(&byte) if after > range.end => {
                is_name_start(byte)
                    || byte.is_ascii_digit()
                    || matches!(byte, b'"' | b'\'' | b'[' | b'@' | b'$' | b'&' | b'`')
            }
            _ => false,
        }
    }

    /// Lexes the name from `at` to `end` behind a word that defines a
    /// function, and returns its end. In front of the last dot it is that of a
    /// receiver; `None` when it is no name of a function, as the type that a
    /// function without a name returns in Go.
    fn defined(&mut self, at: usize, mut end: usize) -> Option<usize> {
        let bytes = self.bytes();
        let word = &self.text[at..end];
        let is_keyword = self.grammar.keywords.has(word, self.has(ANY_CASE));
        // `RETURNS TRIGGER AS` in SQL.
        if is_keyword && self.has(NO_CONSTANTS) {
            return None;
        }
        let is_separator = |byte: Option<&u8>| matches!(byte, Some(b'.' | b':'));
        let mut next = end;
        if self.has(RECEIVERS) {
            // `List<T>.name` and `String?.name`.
            if bytes.get(next) == Some(&b'<') {
                next = self.angle_end(next).unwrap_or(next);
            }
            next += usize::from(bytes.get(next) == Some(&b'?'));
        }
        if is_separator(bytes.get(next)) && bytes.get(next + 1).copied().is_some_and(is_name_start)
        {
            if self.is_own_type(word) || self.looks_like_type(word) {
                self.span(at..end, TokenKind::Type);
            } else if is_keyword {
                self.span(at..end, TokenKind::Keyword);
            }
            if bytes.get(end) == Some(&b'<') {
                self.part(end + 1..next);
            }
            self.before = Before::Definer;
            return Some(next + 1);
        }
        if self.has(RECEIVERS)
            && !matches!(bytes.get(skip_blanks(bytes, end)), Some(b'(' | b'<' | b'['))
        {
            return None;
        }
        let is_sign = |byte: &u8| match byte {
            b'?' | b'!' => self.has(RUBY | SYMBOLS) || self.grammar.in_names.contains(byte),
            b'=' => self.has(RUBY),
            _ => false,
        };
        if bytes.get(end).is_some_and(is_sign) {
            end += 1;
        }
        self.span(at..end, TokenKind::Function);
        self.before = Before::Other;
        Some(end)
    }

    /// Whether a function is assigned to the name in front of `after`, as with
    /// `name <- function(x)`.
    fn is_assigned_function(&self, after: usize) -> bool {
        let rest = &self.bytes()[after..];
        let Some(sign) = [&b"<-"[..], b"="]
            .into_iter()
            .find(|sign| rest.starts_with(sign))
        else {
            return false;
        };
        let value = &rest[skip_blanks(rest, sign.len())..];
        value.starts_with(b"function") || value.starts_with(b"\\(")
    }

    /// Whether the name at `at` is the first one of a method, as in
    /// `- (void)draw:(Tide *)tide`.
    fn is_method(&self, at: usize) -> bool {
        let bytes = self.bytes();
        let sign = self.indentation;
        let is_sign = matches!(bytes.get(sign), Some(b'-' | b'+'));
        if self.base > 0 || !is_sign || at > ahead(bytes, sign) {
            return false;
        }
        let open = skip_blanks(bytes, sign + 1);
        let close = match bytes.get(open) {
            Some(b'(') => group_end(bytes, open, b'(', b')'),
            _ => return false,
        };
        close.is_some_and(|close| skip_blanks(bytes, close) == at)
    }

    /// Whether the name with `after` behind it is that of a function which an equation
    /// defines, as in `square(x::Int)::Int = x * x`.
    fn is_equation(&self, after: usize) -> bool {
        let bytes = self.bytes();
        if bytes.get(after) != Some(&b'(') {
            return false;
        }
        let Some(mut next) = group_end(bytes, after, b'(', b')') else {
            return false;
        };
        // What it gives, and what its types have to be.
        for word in [&b"::"[..], b"where"] {
            let begin = skip_blanks(bytes, next);
            if !bytes[begin..].starts_with(word) {
                continue;
            }
            next = skip_blanks(bytes, begin + word.len());
            next = run_end(bytes, next, |byte| is_name_byte(byte) || byte == b'.');
            if bytes.get(next) == Some(&b'{') {
                let Some(end) = group_end(bytes, next, b'{', b'}') else {
                    return false;
                };
                next = end;
            }
        }
        let sign = skip_blanks(bytes, next);
        bytes.get(sign) == Some(&b'=') && !matches!(bytes.get(sign + 1), Some(b'=' | b'>'))
    }

    /// Whether the name at `at` is that of a function that its type before it
    /// or its body behind it defines; `after` is what follows it.
    fn defines(&self, at: usize, after: usize, before: Before) -> bool {
        let bytes = self.bytes();
        if !self.has(TYPED) || !self.declares {
            return false;
        }
        // Type parameters can stand before the brackets.
        let open = match bytes.get(after) {
            Some(b'<') => match self.angle_end(after) {
                Some(end) => end,
                None => return false,
            },
            _ => after,
        };
        if bytes.get(open) != Some(&b'(') {
            return false;
        }
        let close = group_end(bytes, open, b'(', b')');
        let has_body = || {
            close.is_some_and(|close| {
                let next = skip_blanks(bytes, close);
                match bytes.get(next) {
                    Some(b'{') => !self.has(TRAILING_BLOCKS),
                    Some(b':') => bytes.get(next + 1) != Some(&b':'),
                    // In C the type can stand in the line before.
                    None => at + self.base == 0 && self.has(DIRECTIVES),
                    _ => false,
                }
            })
        };
        match before {
            // A call without brackets takes a name before it in Groovy.
            Before::Type if self.has(TRAILING_BLOCKS) => self.is_type_before(at),
            Before::Type => {
                let holds_values =
                    || close.is_some_and(|close| self.holds_values(open + 1..close - 1));
                !(self.has(CPP) && holds_values())
            }
            // The constructor `Name::Name` has no type.
            Before::Scope(typed) => {
                let own = &self.text[at..run_end(bytes, at, is_name_byte)];
                let scope = self.text[..at].trim_end_matches(['~', ':']);
                typed || scope.ends_with(own) || has_body()
            }
            Before::Start => has_body(),
            Before::Other | Before::Class | Before::Dot | Before::Definer | Before::Named => false,
        }
    }

    /// Whether what stands before `at` is a type and no name: a keyword, a
    /// word that begins with a capital, or what closes its brackets.
    fn is_type_before(&self, at: usize) -> bool {
        let before = before_blanks(&self.text[..at]);
        let is_letter = |character: char| character.is_alphanumeric() || character == '_';
        let word = &before[before.trim_end_matches(is_letter).len()..];
        before.ends_with(['>', ']'])
            || word.starts_with(char::is_uppercase)
            || self.grammar.keywords.has(word, false)
    }

    /// Whether the brackets behind a name of C++ hold the values of a
    /// variable, such as `lock(mutex)`, and not the parameters of a function:
    /// something in them, and nowhere a type with a name behind it.
    fn holds_values(&self, range: std::ops::Range<usize>) -> bool {
        let inside = self.text[range].trim();
        if inside.is_empty() {
            return false;
        }
        let first = inside.split(',').next().unwrap_or("").trim();
        let is_type = first
            .split(|character: char| !character.is_alphanumeric() && character != '_')
            .any(|word| self.grammar.keywords.has(word, false));
        let mut words = first.split([' ', '*', '&']).filter(|word| !word.is_empty());
        let has_name = words.nth(1).is_some();
        let is_value = first.starts_with(|character: char| {
            character.is_ascii_digit() || matches!(character, '"' | '\'' | '-' | '{')
        });
        is_value || !(is_type || has_name || first.ends_with(['*', '&', '.']))
    }

    /// Whether a type stands before the path of names that ends at `at` with
    /// a `::`, as in `void Name::`; one before a longer path is not seen.
    pub(super) fn is_typed(&self, at: usize) -> bool {
        const LONGEST: usize = 256;
        let from = self.text.floor_char_boundary(at.saturating_sub(LONGEST));
        let is_path =
            |character: char| character.is_alphanumeric() || matches!(character, '_' | ':');
        let before = self.text[from..at].trim_end_matches(is_path);
        let before = before_blanks(before);
        before.ends_with(|character: char| {
            character.is_alphanumeric() || matches!(character, '_' | '*' | '&' | '>')
        })
    }
}
