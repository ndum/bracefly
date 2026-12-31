//! Which names of the shared lexer are those of types, and which are called. What
//! the way of writing of a language says counts first: a capital, or the brackets
//! behind a name. Where that is not enough, the place of the name does: what stands
//! before it and behind it in its line.

use std::ops::Range;

use super::{
    ANY_CASE, BARE_CALLS, Before, CAPITAL_TYPES, CPP, Capitals, DASH_WORDS, DIRECTIVES, HASH_NAMES,
    Keys, LONG_BRACKETS, Line, METHODS, NO_CONSTANTS, PERL, PHP, REGEX, RUBY, SIGILS, SYMBOLS,
    TRAILING_BLOCKS, TYPED,
};
use crate::lex::scan::{
    Bracket, before_blanks, group_end, is_constant, is_name_byte, is_name_start, run_end,
    skip_blanks,
};
use crate::lex::words::{Words, words};
use crate::theme::TokenKind;

/// The types of the library of C++ whose names begin with a small letter, which
/// count behind `std::`.
static STANDARD: Words = words!(
    "allocator any array atomic basic_string basic_string_view bitset byte condition_variable deque \
     exception expected filesystem_error forward_list fstream function future hash ifstream \
     initializer_list invalid_argument istream istringstream jthread less list lock_guard \
     logic_error map monostate multimap multiset mutex nullopt_t nullptr_t ofstream optional \
     ostream ostringstream out_of_range pair priority_queue promise ptrdiff_t queue random_device \
     ratio regex runtime_error scoped_lock set shared_lock shared_mutex shared_ptr size_t \
     source_location span stack stop_token streambuf string string_view stringstream thread \
     time_point tuple type_index u16string u32string u8string unique_lock unique_ptr \
     unordered_map unordered_multimap unordered_multiset unordered_set variant vector weak_ptr \
     wstring wstring_view"
);

/// The keywords with which a value can begin; behind other ones a name was given
/// nothing.
static STARTS_VALUE: Words =
    words!("__FILE__ __LINE__ false fn lambda new nil not null self super this true");

/// How far back the beginning of a path of names is looked for, in bytes.
const LONGEST_PATH: usize = 256;

/// The word that ends `text`, which can be none.
fn last_word(text: &str) -> &str {
    let is_letter = |own: char| own.is_alphanumeric() || own == '_';
    &text[text.trim_end_matches(is_letter).len()..]
}

impl Line<'_, '_> {
    /// Whether `word` stands at the beginning of the line.
    fn begins_with(&self, word: &str) -> bool {
        self.text[self.indentation..].starts_with(word)
    }

    /// Whether `word` names a type of the language itself.
    pub(super) fn is_own_type(&self, word: &str) -> bool {
        self.grammar.types.has(word, self.has(ANY_CASE))
    }

    /// Whether `word` is written as the name of a type is.
    pub(super) fn looks_like_type(&self, word: &str) -> bool {
        // Most names begin so.
        if word.as_bytes().first().is_some_and(u8::is_ascii_lowercase) {
            return false;
        }
        // The signs before it say that it is private, as in `_State`; in C they say
        // that the name belongs to the compiler, whatever it stands for.
        let bare = match self.grammar.capitals {
            Capitals::LikeC => word,
            _ => word.trim_start_matches('_'),
        };
        // `_MAX_ROWS` is a value.
        let has_capital = bare.starts_with(char::is_uppercase)
            && (bare.len() == word.len() || !is_constant(bare));
        match self.grammar.capitals {
            Capitals::Nothing => false,
            Capitals::Words => has_capital && bare.len() > 1 && !bare.contains('_'),
            _ => has_capital,
        }
    }

    /// Whether the name in `range` that follows a word such as `import` is that of a
    /// type and not that of what holds it.
    pub(super) fn is_type_of_path(&self, range: Range<usize>) -> bool {
        let is_one = match self.grammar.capitals {
            // What holds types has a capital there as well.
            Capitals::LikeCSharp => false,
            _ if self.has(PHP) => {
                self.bytes().get(range.end) != Some(&b'\\') && !self.begins_with("namespace")
            }
            _ => true,
        };
        is_one && self.looks_like_type(&self.text[range])
    }

    /// Whether the name in `range` is that of a type; `after` is what follows it.
    pub(super) fn is_type(&self, range: Range<usize>, after: usize, before: Before) -> bool {
        let word = &self.text[range.clone()];
        if self.is_own_type(word) {
            return !self.is_marked(range.start);
        }
        match self.grammar.capitals {
            Capitals::LikeC => self.is_type_of_c(range, after, before),
            Capitals::LikeCSharp => {
                self.looks_like_type(word) && self.is_type_of_csharp(range, before)
            }
            Capitals::LikeGo => self.is_type_of_go(range),
            // `class Harbor : Place, System.IDisposable {` of PowerShell
            Capitals::Nothing => self.heads,
            _ => self.looks_like_type(word),
        }
    }

    /// The kind of the name in `range` that is written in capitals: a constant, unless
    /// it is called or stands where a type does.
    pub(super) fn constant(&self, range: Range<usize>, after: usize, before: Before) -> TokenKind {
        let is_called = self.is_called(after);
        match self.grammar.capitals {
            // The one of Kotlin that is no type.
            _ if is_called && &self.text[range.clone()] == "TODO" => TokenKind::Call,
            // `URL(string: text)`, but not `HIGH(3.5)` among the values of an `enum`.
            Capitals::Types | Capitals::Words if is_called && before != Before::Start => {
                TokenKind::Type
            }
            // `HWND window` and `URL url`
            Capitals::LikeC | Capitals::Types
                if self.has(TYPED) && !is_called && self.is_of_type(range.end, before) =>
            {
                TokenKind::Type
            }
            // The constants of Swift have small letters, so that this is one such as `URL`.
            Capitals::Types if self.has(HASH_NAMES) && !self.begins_with("#") => TokenKind::Type,
            // `val url: URL`, where nothing else has a colon.
            Capitals::Types
                if self.grammar.keys == Keys::Nowhere
                    && !self.has(TYPED | PHP | PERL)
                    && self.text[..range.start].ends_with(": ") =>
            {
                TokenKind::Type
            }
            Capitals::Types | Capitals::Words => TokenKind::Property,
            Capitals::LikeCSharp
                if !is_called && self.is_type_of_csharp(range.clone(), Before::Dot) =>
            {
                TokenKind::Type
            }
            Capitals::LikeGo if !is_called && self.is_type_of_go(range) => TokenKind::Type,
            _ if is_called => TokenKind::Call,
            _ => TokenKind::Property,
        }
    }

    /// Whether the name in `range` is that of a type in C or a language built on it.
    fn is_type_of_c(&self, range: Range<usize>, after: usize, before: Before) -> bool {
        let word = &self.text[range.clone()];
        let is_standard = matches!(before, Before::Scope(_))
            && self.text[..range.start].ends_with("std::")
            && STANDARD.has(word, false);
        if is_standard || word.ends_with("_t") {
            return true;
        }
        let looks_like_type = self.looks_like_type(word);
        if self.is_called(after) || word == "defined" {
            // `Window::Window(Widget *parent) : Base(parent)`
            return looks_like_type && self.heads && self.brackets.innermost() != Bracket::Paren;
        }
        // `map<string, tide>`
        if range.start < self.given && self.bytes().get(range.end) != Some(&b':') {
            return true;
        }
        // `Actor *Owner` names what it is of by a capital as well.
        let is_of_other = || {
            let signs = |own: char| matches!(own, ' ' | '*' | '&');
            let other = last_word(self.text[..range.start].trim_end_matches(signs));
            !other.is_empty()
                && !is_constant(other)
                && (self.is_own_type(other) || !self.grammar.keywords.has(other, false))
        };
        // The other name that a type gets.
        let is_renamed = || {
            self.bytes().get(after) == Some(&b';')
                && before == Before::Type
                && self.brackets.innermost() != Bracket::Brace
                && self.begins_with("typedef ")
        };
        self.is_of_type(range.end, before)
            || is_renamed()
            || (looks_like_type && !(before == Before::Type && is_of_other()))
    }

    /// Whether what stands behind the name that ends at `end` is of the type which that
    /// names, as in `tide next`, `tide *next` and `list<int> rows`.
    fn is_of_type(&self, end: usize, before: Before) -> bool {
        let bytes = self.bytes();
        // Most names have something else behind them.
        if !matches!(bytes.get(end), Some(b' ' | b'\t' | b'<' | b'*' | b'&')) {
            return false;
        }
        // Two names stand beside each other in a message of Objective-C as well.
        if self.has(METHODS) && self.brackets.innermost() == Bracket::Square {
            return false;
        }
        let mut next = end;
        if self.has(CPP) && bytes.get(next) == Some(&b'<') {
            match self.angle_end(next) {
                Some(end) => next = end,
                None => return false,
            }
        }
        let first = skip_blanks(bytes, next);
        let signs = run_end(bytes, first, |byte| matches!(byte, b'*' | b'&'));
        let behind = skip_blanks(bytes, signs);
        if signs > first {
            // `f(tide *)` and `(tide *)x`
            if matches!(bytes.get(behind), Some(b')' | b',' | b'>')) {
                return true;
            }
            // The sign stands at one of the two names; with the same on both sides it
            // counts with values.
            let is_declared = matches!(before, Before::Start | Before::Type)
                || (matches!(before, Before::Scope(_)) && self.declares)
                || self.heads;
            if (first == next) == (behind == signs) || !is_declared {
                return false;
            }
        } else if behind == next {
            return false;
        }
        if !bytes.get(behind).copied().is_some_and(is_name_start) {
            return false;
        }
        let stop = run_end(bytes, behind, is_name_byte);
        let word = &self.text[behind..stop];
        // `initWithName:(NSString *)name days:(int)days`
        if self.has(METHODS) && bytes.get(stop) == Some(&b':') {
            return false;
        }
        // Before a type stands something that says more of it.
        let is_type = signs == first
            && (is_constant(word) || word.ends_with("_t") || word.starts_with(char::is_uppercase));
        !self.grammar.keywords.has(word, false) && !is_type
    }

    /// Whether the name in `range` with a capital is that of a type in C#, where fields
    /// have one too.
    fn is_type_of_csharp(&self, range: Range<usize>, before: Before) -> bool {
        let bytes = self.bytes();
        let (earlier, mut next) = (&self.text[..range.start], range.end);
        if bytes.get(next) == Some(&b'<') {
            match self.angle_end(next) {
                Some(end) => next = end,
                None => return false,
            }
        }
        // `Harbor.Load()`, but not what a value has.
        if before != Before::Dot && bytes.get(next) == Some(&b'.') {
            return true;
        }
        // One that can be missing, and a list of them.
        loop {
            let is_list =
                bytes.get(next) == Some(&b'[') && matches!(bytes.get(next + 1), Some(b']' | b','));
            match bytes.get(next) {
                Some(b'?') => next += 1,
                Some(b'[') if is_list => {
                    next = group_end(bytes, next, b'[', b']').unwrap_or(next + 1);
                }
                _ => break,
            }
        }
        let behind = skip_blanks(bytes, next);
        let word = &self.text[behind..run_end(bytes, behind, is_name_byte)];
        let is_of_type = behind > next
            && word.as_bytes().first().copied().is_some_and(is_name_start)
            && (matches!(word, "operator" | "this")
                || !(self.grammar.keywords.has(word, false)
                    || self.grammar.contextual.has(word, false)));
        let is_given = range.start < self.given
            || earlier.ends_with('<')
            || (bytes.get(next) == Some(&b'>') && bytes.get(next + 1) != Some(&b'='));
        let is_cast = earlier.ends_with('(')
            && bytes.get(next) == Some(&b')')
            && bytes
                .get(next + 1)
                .is_some_and(|byte| is_name_byte(*byte) || matches!(byte, b'(' | b'"'));
        is_of_type
            || is_given
            || is_cast
            || (self.heads && self.brackets.innermost() != Bracket::Paren)
            // `where T : Harbor`
            || (self.constrains && earlier.ends_with(": "))
            || (earlier.ends_with("where ") && bytes.get(behind) == Some(&b':'))
            || ["typeof(", "catch ("]
                .iter()
                .any(|word| earlier.ends_with(word))
    }

    /// Whether the name in `range` behind a dot is that of a type; `after` is what
    /// follows it.
    pub(super) fn is_type_of_member(&self, range: Range<usize>, after: usize) -> bool {
        let word = &self.text[range.clone()];
        match self.grammar.capitals {
            _ if self.has(CAPITAL_TYPES) => self.looks_like_type(word),
            Capitals::LikeCSharp => {
                self.looks_like_type(word)
                    && !self.is_called(after)
                    && self.is_type_of_csharp(range, Before::Dot)
            }
            Capitals::LikeGo => !self.is_called(after) && self.is_type_of_go(range),
            _ => false,
        }
    }

    /// Whether the name in `range`, which can be the end of a path, is that of a type
    /// in Go.
    fn is_type_of_go(&self, range: Range<usize>) -> bool {
        let bytes = self.bytes();
        let next = bytes.get(range.end);
        // What stands before a dot holds the type.
        if next == Some(&b'.') {
            return false;
        }
        let mut start = range.start;
        if start > 0 && bytes[start - 1] == b'.' {
            let from = self
                .text
                .floor_char_boundary(start.saturating_sub(LONGEST_PATH));
            let is_of_path = |byte: &&u8| is_name_byte(**byte) || **byte == b'.';
            let path = bytes[from..start].iter().rev();
            start -= path.take_while(is_of_path).count();
            // `rows[0].Kind` is a field.
            if bytes[start] == b'.' {
                return false;
            }
        }
        // The stars of a pointer belong to the type.
        let earlier = &self.text[..start];
        let bare = earlier.trim_end_matches('*');
        let words = before_blanks(bare);
        let word = last_word(words);
        // `rows Tide` and `) Tide`: nothing else stands beside a name.
        let is_behind_name = words.len() < bare.len()
            && (words.ends_with(')')
                || word == "chan"
                || (!word.is_empty() && !self.grammar.keywords.has(word, false)));
        let is_opened = words.ends_with(".(")
            || ["chan<-", "make(", "map[", "new("].iter().any(|open| {
                let before = words.strip_suffix(open);
                before.is_some_and(|before| last_word(before).is_empty())
            });
        let is_other_name = || earlier.ends_with("= ") && self.begins_with("type ");
        if next == Some(&b'{')
            || bare.ends_with(']')
            || is_behind_name
            || is_opened
            || is_other_name()
            || (self.heads
                && (bare.is_empty() || bare.ends_with('('))
                && matches!(next, None | Some(b')')))
        {
            return true;
        }
        // `x*Tide` counts with values, and `x = *tide` takes one.
        let is_pointer = bare.len() < earlier.len()
            && (words.ends_with(['(', ',', '[', ']', '|']) || word == "case");
        if !self.looks_like_type(&self.text[range.clone()]) {
            return self.heads && is_pointer;
        }
        // One of another package that a type holds without a name stands alone.
        let is_alone = || {
            let rest = self.text[range.end..].trim_start();
            (start < range.start || bare.len() < earlier.len())
                && words.is_empty()
                && (rest.is_empty() || rest.starts_with(['/', '`']))
        };
        self.heads || is_pointer || is_alone()
    }

    /// Whether what stands behind a name at `after` calls it.
    pub(super) fn is_called(&self, after: usize) -> bool {
        let bytes = self.bytes();
        match bytes.get(after) {
            Some(b'(') => true,
            // The `{` behind a condition begins the block of its statement.
            Some(b'{') => {
                let is_head = self.head && self.brackets.innermost() != Bracket::Paren;
                self.has(TRAILING_BLOCKS) && !is_head
            }
            Some(b'<') => self
                .angle_end(after)
                .is_some_and(|end| bytes.get(end) == Some(&b'(')),
            _ => false,
        }
    }

    /// Whether the name in `range` is called where it stands; `after` is what follows
    /// it, and `behind_value` whether a value stands before it.
    pub(super) fn is_call(
        &self,
        range: Range<usize>,
        after: usize,
        before: Before,
        behind_value: bool,
    ) -> bool {
        // Most names have nothing behind them that calls them.
        let is_begun = matches!(self.bytes().get(after), Some(b'(' | b'<' | b'{'));
        if !is_begun && !self.has(BARE_CALLS | DASH_WORDS | METHODS) {
            return false;
        }
        let is_attached = after == range.end;
        let is_haskell = self.has(BARE_CALLS) && self.has(NO_CONSTANTS);
        // `insert into tides (height)` names a table, and `defined(DEBUG)` asks for one.
        let word = &self.text[range.clone()];
        if before == Before::Named || (self.has(DIRECTIVES) && word == "defined") {
            return false;
        }
        // A name without a sign stands for a function in Perl, but for a text before a
        // `=>` and alone in braces.
        if self.has(PERL) {
            let rest = &self.text[after..];
            let is_key = self.text[..range.start].ends_with('{') && rest.starts_with('}');
            return !is_key && !rest.starts_with("=>") && !rest.starts_with(':');
        }
        // `Tide next(3);` makes a value.
        if self.has(CPP) && self.has(TYPED) && before == Before::Type && self.declares {
            return false;
        }
        // `Harbor(int days) : days_(days), rows_(3) {` says what the fields begin with.
        let is_of_head = self.heads
            && self.grammar.capitals == Capitals::LikeC
            && self.brackets.innermost() != Bracket::Paren;
        if is_of_head {
            return false;
        }
        // With a blank before them, brackets are no part of a call where a list of
        // columns or a condition can stand there.
        let is_loose = !(self.has(NO_CONSTANTS) && self.has(ANY_CASE));
        if self.is_called(after) && (is_attached || is_loose) && !is_haskell {
            return true;
        }
        if self.has(METHODS) && self.brackets.innermost() == Bracket::Square {
            // `[harbor tides]` and `[harbor tidesFrom:day to:end]`
            return behind_value || self.bytes().get(range.end) == Some(&b':');
        }
        if self.has(DASH_WORDS) {
            return before != Before::Dot
                && self.bytes().get(after) != Some(&b'=')
                && self.begins_command(range.start, before);
        }
        // A block and the head of a statement are no values. In a signature stand types.
        let earlier = before_blanks(&self.text[..range.start]);
        let is_begun = earlier.ends_with('}') || (self.head && earlier.ends_with(')'));
        // `putStrLn $ show tide`; what a `.` between blanks joins is called as a whole.
        let is_applied = || {
            let is_joined = earlier.ends_with('.') && earlier.len() < range.start;
            let rest = &self.text[after..];
            let signs = ["$ ", "$! "];
            !is_joined && (rest == "$" || signs.iter().any(|sign| rest.starts_with(sign)))
        };
        self.has(BARE_CALLS)
            && (!behind_value || is_begun)
            && !self.heads
            && (self.is_given(range.end, after)
                || (is_haskell && (self.is_called(after) || is_applied())))
    }

    /// Whether a command of PowerShell begins at `at`: at the start of a statement, or
    /// behind what takes its result.
    fn begins_command(&self, at: usize, before: Before) -> bool {
        let earlier = before_blanks(&self.text[..at]);
        let word = last_word(earlier);
        let is_behind = ["in", "return"]
            .iter()
            .any(|own| word.eq_ignore_ascii_case(own))
            && !earlier[..earlier.len() - word.len()].ends_with(['-', '$', '.']);
        (before == Before::Start && !earlier.ends_with([':', '>']))
            || earlier.ends_with(['|', '=', '(', '{', '&', ';'])
            || is_behind
    }

    /// Whether behind the name that ends at `end` something begins that it is given
    /// without brackets; `after` is what follows the blanks behind it.
    fn is_given(&self, end: usize, after: usize) -> bool {
        let bytes = self.bytes();
        let Some(&first) = bytes.get(after) else {
            return false;
        };
        let next = bytes.get(after + 1).copied();
        let is_attached = next.is_some_and(|next| !matches!(next, b' ' | b'\t' | b'='));
        if self.has(LONG_BRACKETS) {
            // Only a text or a table alone.
            return matches!(first, b'"' | b'\'' | b'{')
                || (first == b'[' && matches!(next, Some(b'[' | b'=')));
        }
        let is_haskell = self.has(NO_CONSTANTS);
        if after == end {
            // `x `elem` rows`
            return is_haskell && first == b'`';
        }
        match first {
            _ if is_name_start(first) => {
                let word = &self.text[after..run_end(bytes, after, is_name_byte)];
                let is_word = self.grammar.keywords.has(word, false)
                    || self.grammar.contextual.has(word, false);
                !is_word || STARTS_VALUE.has(word, false)
            }
            b'"' | b'\'' | b'0'..=b'9' | b'(' | b'[' => true,
            b'`' => self.has(RUBY | PERL),
            b'{' => self.has(RUBY | PERL | SYMBOLS),
            b'\\' => is_attached && (is_haskell || self.has(PERL)),
            // A comment begins with two of them.
            b'/' => is_attached && self.has(REGEX) && !matches!(next, Some(b'/' | b'*')),
            b':' => {
                self.has(RUBY | SYMBOLS)
                    && next.is_some_and(|next| is_name_start(next) || next == b'"')
            }
            b'&' => is_attached && self.has(RUBY | SYMBOLS) && next != Some(b'&'),
            b'%' if self.has(SYMBOLS) => {
                next.is_some_and(|next| next == b'{' || next.is_ascii_uppercase())
            }
            b'~' => self.has(SIGILS) && next.is_some_and(|next| next.is_ascii_alphabetic()),
            b'<' => self.has(RUBY) && self.text[after..].starts_with("<<~"),
            _ => is_attached && self.grammar.signs.contains(&first),
        }
    }
}
