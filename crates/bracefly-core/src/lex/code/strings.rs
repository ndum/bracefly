//! The strings of the shared lexer, of every kind that a [`Grammar`] has, with
//! their escapes and the code inside them; and what ends as a string does: raw
//! strings, long brackets, symbols and here-documents.
//!
//! [`Grammar`]: super::Grammar

use super::{
    Before, COUNT, CPP, DEEPEST, Escape, HERE_DOCUMENTS, IN_LONG_COMMENT, IN_LONG_STRING,
    IN_PERCENT, IN_RAW, Inside, LONG_BRACKETS, Line, PERL, PHP, Quotes, RUBY,
};
use crate::lex::scan::{
    ahead, escape_len, first, hash, is_name_byte, is_name_start, quoted_end, run_end, skip_blanks,
};
use crate::theme::TokenKind;

impl Line<'_, '_> {
    /// Lexes the string at `at`, if one starts there: its end.
    pub(super) fn string(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        // At most three characters stand before the quote.
        let window = &bytes[at..bytes.len().min(at + 4)];
        let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'' | b'`');
        let quote = at + window.iter().position(is_quote)?;
        let prefix = &self.text[at..quote];
        let fits = |quotes: &Quotes| {
            bytes[quote..].starts_with(quotes.open.as_bytes())
                && quotes
                    .prefixes
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(prefix))
                && (!quotes.at_ends || is_blank(&self.text[quote + 1..]))
                && (!quotes.is_short || holds_one(&self.text[quote..]))
        };
        let row = self.grammar.strings.iter().position(fits)?;
        let quotes = &self.grammar.strings[row];
        let before = self.before;
        let end = self.string_from(at, quote + quotes.open.len(), row);
        if quotes.kind == TokenKind::Text {
            // A name in quotes is one like any other.
            self.value = true;
            self.before = match before {
                Before::Definer => Before::Other,
                _ => Before::Type,
            };
            if before == Before::Definer {
                self.span(at..end, TokenKind::Function);
            }
        } else {
            self.ends_value();
        }
        Some(end)
    }

    /// Marks the string of the kind `row` from `start`, whose inside goes on
    /// at `from`, and returns its end.
    pub(super) fn string_from(&mut self, start: usize, from: usize, row: usize) -> usize {
        let grammar = self.grammar;
        let quotes = &grammar.strings[row];
        let (end, closed) = self.inside(start, from, quotes, Some(quotes.close.as_bytes()));
        // A backslash at the end of the line has it go on in any language, and
        // in Lua `\z`, which skips the blanks behind it.
        let rest = &self.bytes()[from..];
        let goes_on = || {
            quotes.over_lines
                || (quotes.escape == Escape::Backslash && ends_in_backslash(rest))
                || (self.has(LONG_BRACKETS) && rest.ends_with(b"\\z"))
        };
        if !closed && goes_on() {
            self.mode = u32::try_from(row + 1).unwrap_or(0);
        }
        end
    }

    /// Marks what a string of the kind `quotes` holds from `start`, looking
    /// at it from `from` on, up to `close` or the end of the line; returns
    /// where that is, and whether it was `close`.
    fn inside(
        &mut self,
        start: usize,
        from: usize,
        quotes: &'static Quotes,
        close: Option<&[u8]>,
    ) -> (usize, bool) {
        let bytes = self.bytes();
        self.tokens.mark(self.base + start, quotes.kind);
        let mut at = from;
        while at < bytes.len() {
            if let Some(close) = close
                && bytes[at..].starts_with(close)
                && (!quotes.at_ends || at == 0)
            {
                let after = at + close.len();
                let doubles = matches!(quotes.escape, Escape::Doubled | Escape::Backquote);
                if doubles && !quotes.at_ends && bytes[after..].starts_with(close) {
                    at = after + close.len();
                    continue;
                }
                // Behind three quotes more of them belong to the string.
                let quote = close[0];
                let is_long = close.len() >= 3 && close.iter().all(|byte| *byte == quote);
                let end = if is_long {
                    run_end(bytes, after, |byte| byte == quote)
                } else {
                    after
                };
                self.tokens.mark(self.base + end, TokenKind::Text);
                return (end, true);
            }
            if let Some(end) = self.escape_end(at, quotes) {
                self.span(at..end, TokenKind::Keyword);
                self.tokens.mark(self.base + end, quotes.kind);
                at = end;
            } else if let Some(end) = self.code_inside(at, quotes.inside) {
                self.tokens.mark(self.base + end, quotes.kind);
                at = end;
            } else if quotes.escape == Escape::Kept && bytes[at] == b'\\' {
                at += 2;
            } else {
                // On to the next byte that can mean something.
                at = run_end(bytes, at + 1, |byte| {
                    !matches!(
                        byte,
                        b'"' | b'\'' | b'`' | b'\\' | b'$' | b'{' | b'}' | b'#' | b'%'
                    ) && close.is_none_or(|close| byte != close[0])
                });
            }
        }
        self.tokens.mark(self.base + bytes.len(), TokenKind::Text);
        (bytes.len(), false)
    }

    /// The end of the escape at `at` in a string of the kind `quotes`, if one
    /// is there.
    fn escape_end(&self, at: usize, quotes: &Quotes) -> Option<usize> {
        let bytes = self.bytes();
        let sign = match quotes.escape {
            Escape::Backslash | Escape::BeforeQuote => b'\\',
            Escape::Backquote => b'`',
            Escape::None | Escape::Doubled | Escape::Kept => return None,
        };
        if bytes[at] != sign {
            return None;
        }
        let next = bytes.get(at + 1).copied();
        match next {
            Some(b'(') if quotes.inside == Inside::Swift => return None,
            Some(next) if quotes.escape == Escape::BeforeQuote => {
                let counts = next == b'\\' || quotes.close.as_bytes()[0] == next;
                return counts.then_some(at + 2);
            }
            // Up to three octal digits.
            Some(b'0'..=b'7') if sign == b'\\' => {
                let most = bytes.len().min(at + 4);
                return Some(run_end(&bytes[..most], at + 1, |byte| {
                    matches!(byte, b'0'..=b'7')
                }));
            }
            Some(b'N') if sign == b'\\' && bytes.get(at + 2) == Some(&b'{') => {
                return Some(
                    first(bytes, at..ahead(bytes, at), b'}').map_or(at + 2, |close| close + 1),
                );
            }
            _ => {}
        }
        Some(if sign == b'\\' {
            at + escape_len(self.text, at)
        } else {
            let after = self.text[at + 1..].chars().next();
            at + 1 + after.map_or(0, char::len_utf8)
        })
    }

    /// Lexes the code or the variable at `at` in a string that holds
    /// `inside`, if one starts there: its end.
    fn code_inside(&mut self, at: usize, inside: Inside) -> Option<usize> {
        let bytes = self.bytes();
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        match (inside, byte) {
            (Inside::Dollar | Inside::Php, b'$') if next == Some(b'{') => {
                self.code(at, at + 2, (b'{', b'}'), 1)
            }
            (Inside::PowerShell, b'$') if next == Some(b'(') => {
                self.code(at, at + 2, (b'(', b')'), 1)
            }
            (Inside::Php, b'{') if next == Some(b'$') => self.code(at, at + 1, (b'{', b'}'), 1),
            // `$${` stands for `${`.
            (Inside::Hcl, b'$' | b'%')
                if next == Some(byte) && bytes.get(at + 2) == Some(&b'{') =>
            {
                self.span(at..at + 3, TokenKind::Keyword);
                Some(at + 3)
            }
            (Inside::Hcl, b'$' | b'%') if next == Some(b'{') => {
                self.code(at, at + 2, (b'{', b'}'), 1)
            }
            (Inside::Ruby, b'#') if next == Some(b'{') => self.code(at, at + 2, (b'{', b'}'), 1),
            (Inside::Swift, b'\\') if next == Some(b'(') => self.code(at, at + 2, (b'(', b')'), 1),
            (Inside::Dollar | Inside::Php | Inside::PowerShell, b'$')
                if next.is_some_and(|next| is_name_start(next) || next == b'{') =>
            {
                let end = self.variable_end(at)?;
                self.span(at..end, TokenKind::Property);
                Some(end)
            }
            (Inside::Braces(braces), b'{') => {
                let run = run_end(bytes, at, |byte| byte == b'{') - at;
                // In pairs they stand for themselves.
                let literal = if run % (2 * braces) < braces {
                    run
                } else {
                    run - braces
                };
                if literal > 0 {
                    if braces == 1 {
                        self.span(at..at + literal, TokenKind::Keyword);
                    }
                    return Some(at + literal);
                }
                self.code(at, at + braces, (b'{', b'}'), braces)
            }
            (Inside::Braces(1), b'}') if next == Some(b'}') => {
                self.span(at..at + 2, TokenKind::Keyword);
                Some(at + 2)
            }
            _ => None,
        }
    }

    /// Lexes the code in a string from `from` on, whose mark starts at `at`,
    /// up to the closing one of `brackets`, of which there are `count`;
    /// returns its end, or `None` when it does not close in the line.
    fn code(&mut self, at: usize, from: usize, brackets: (u8, u8), count: usize) -> Option<usize> {
        let end = self.code_end(from, brackets)?;
        self.span(at..from, TokenKind::Keyword);
        if self.depth < DEEPEST {
            let (text, base) = (&self.text[from..end], self.base + from);
            let depth = self.depth + 1;
            Line::new(text, base, self.tokens, self.grammar, depth).run(0);
            self.tokens.mark(self.base + end, TokenKind::Text);
        }
        // Fewer can stand there while it is typed.
        let behind = self.bytes()[end..].iter().take(count);
        let close = end + behind.take_while(|byte| **byte == brackets.1).count();
        self.span(end..close, TokenKind::Keyword);
        Some(close)
    }

    /// Where the code in a string that starts at `from` ends: at the closing
    /// bracket that no opening one before it matches, if it is in the line
    /// and not too far.
    fn code_end(&self, from: usize, (open, close): (u8, u8)) -> Option<usize> {
        let limit = ahead(self.bytes(), from);
        let bytes = &self.bytes()[..limit];
        let mut depth = 0_usize;
        let mut at = from;
        // The quotes that nothing closes any more, so that each is looked for
        // once.
        let mut open_quotes = [false; 2];
        while at < bytes.len() {
            let byte = bytes[at];
            let is_open = &mut open_quotes[usize::from(byte == b'"')];
            if matches!(byte, b'"' | b'\'') && !*is_open {
                let (end, closed) = quoted_end(bytes, at + 1, &[byte], true);
                *is_open = !closed;
                at = if closed { end } else { at + 1 };
                continue;
            }
            if byte == close {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            } else if byte == open {
                depth += 1;
            }
            at += 1;
        }
        None
    }

    /// Marks a string or a comment in long brackets from `start`, whose
    /// inside goes on at `from`, and returns its end; `level` is the number
    /// of `=` in its brackets.
    pub(super) fn long_from(
        &mut self,
        start: usize,
        from: usize,
        level: u32,
        kind: TokenKind,
    ) -> usize {
        let bytes = self.bytes();
        let mut at = from;
        while let Some(found) = self.text[at..].find(']') {
            let signs = at + found + 1;
            let end = run_end(bytes, signs, |byte| byte == b'=');
            if end - signs == level as usize && bytes.get(end) == Some(&b']') {
                self.span(start..end + 1, kind);
                return end + 1;
            }
            at = signs;
        }
        self.span(start..bytes.len(), kind);
        let mode = match kind {
            TokenKind::Comment => IN_LONG_COMMENT,
            _ => IN_LONG_STRING,
        };
        self.mode = mode | (level.min(0xff) << COUNT);
        bytes.len()
    }

    /// Lexes the raw string of C++ at `at`, if one starts there: its end.
    pub(super) fn raw(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        if !self.has(CPP) || !matches!(bytes[at], b'u' | b'U' | b'L' | b'R') {
            return None;
        }
        let mark = ["R\"", "LR\"", "uR\"", "UR\"", "u8R\""]
            .into_iter()
            .find(|mark| bytes[at..].starts_with(mark.as_bytes()))?;
        let word = at + mark.len();
        // At most sixteen characters stand before the bracket.
        let window = &bytes[word..bytes.len().min(word + 17)];
        let open = word + window.iter().position(|byte| *byte == b'(')?;
        let end = self.raw_from(at, open + 1, hash(&bytes[word..open]));
        self.ends_value();
        Some(end)
    }

    /// Marks a raw string of C++ from `start`, whose inside goes on at `from`
    /// and that `)`, the word with this `hash` and a quote end.
    pub(super) fn raw_from(&mut self, start: usize, from: usize, word: u32) -> usize {
        let bytes = self.bytes();
        let mut at = from;
        while let Some(found) = self.text[at..].find(')') {
            let inside = at + found + 1;
            let window = &bytes[inside..bytes.len().min(inside + 17)];
            if let Some(quote) = window.iter().position(|byte| *byte == b'"')
                && hash(&window[..quote]) == word
            {
                let end = inside + quote + 1;
                self.span(start..end, TokenKind::String);
                return end;
            }
            at = inside;
        }
        self.span(start..bytes.len(), TokenKind::String);
        if self.word.is_some() {
            self.mode = IN_RAW;
            self.word = Some(word);
        }
        bytes.len()
    }

    /// Lexes `%w[…]` and its like at `at`, if one starts there: its end.
    pub(super) fn percent(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let is_kind = |byte: &u8| b"wWiIqQrsx".contains(byte);
        let open = at + 1 + usize::from(bytes.get(at + 1).is_some_and(is_kind));
        let close = match bytes.get(open)? {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            byte @ (b'|' | b'!' | b'/') if open > at + 1 => *byte,
            _ => return None,
        };
        let end = self.percent_from(at, open + 1, u32::from(close));
        self.ends_value();
        Some(end)
    }

    /// Marks such a string from `start`, whose inside goes on at `from` and
    /// that the byte `close` ends.
    pub(super) fn percent_from(&mut self, start: usize, from: usize, close: u32) -> usize {
        let bytes = self.bytes();
        let is_close = |byte: &u8| u32::from(*byte) == close;
        let end = bytes[from..].iter().position(is_close);
        let stop = end.map_or(bytes.len(), |end| from + end + 1);
        self.span(start..stop, TokenKind::String);
        if end.is_none() {
            self.mode = IN_PERCENT | (close << COUNT);
        }
        stop
    }

    /// Lexes `qw(…)`, `m/…/`, `s/…/…/g` and their like of Perl at `at`, if one starts
    /// there: its end.
    pub(super) fn quoted_by_word(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        if !self.has(PERL) || matches!(self.before, Before::Dot | Before::Definer) {
            return None;
        }
        let end = run_end(bytes, at, is_name_byte);
        let word = &self.text[at..end];
        let parts = match word {
            "q" | "qq" | "qw" | "qx" | "m" | "qr" => 1,
            "s" | "tr" | "y" => 2,
            _ => return None,
        };
        let open = skip_blanks(bytes, end);
        let quote = *bytes.get(open)?;
        // A key, a call or the name of something else; a `#` behind a blank begins a
        // comment.
        let is_none = !quote.is_ascii_punctuation()
            || b"=,;)}]>-+.?:&_".contains(&quote)
            || (quote == b'#' && open > end);
        if is_none {
            return None;
        }
        let close_of = |open: u8| match open {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            other => other,
        };
        if word.starts_with('q') && word != "qr" {
            let end = self.percent_from(at, open + 1, u32::from(close_of(quote)));
            self.ends_value();
            return Some(end);
        }
        let mut stop = self.part_end(open + 1, quote, close_of(quote));
        if parts == 2 {
            let is_pair = close_of(quote) != quote;
            let next = if is_pair {
                skip_blanks(bytes, stop)
            } else {
                stop
            };
            let own = if is_pair {
                bytes.get(next).copied()
            } else {
                Some(quote)
            };
            if let Some(own) = own {
                let from = if is_pair { next + 1 } else { next };
                stop = self.part_end(from, own, close_of(own));
            }
        }
        let stop = run_end(bytes, stop.min(bytes.len()), |byte| {
            byte.is_ascii_alphabetic()
        });
        self.span(at..stop, TokenKind::String);
        self.ends_value();
        Some(stop)
    }

    /// Where the part of such a string ends that goes on at `from`: behind `close`
    /// that belongs to its `open`, or at the end of the line.
    fn part_end(&self, from: usize, open: u8, close: u8) -> usize {
        let bytes = self.bytes();
        let (mut at, mut depth) = (from, 0_usize);
        while let Some(&byte) = bytes.get(at) {
            if byte == b'\\' {
                at += 1;
            } else if byte == close && depth == 0 {
                return at + 1;
            } else if byte == close {
                depth -= 1;
            } else if byte == open {
                depth += 1;
            }
            at += 1;
        }
        bytes.len()
    }

    /// Lexes `~r/…/i` and its like of Elixir at `at`, if one starts there: its end.
    pub(super) fn sigil(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let open = run_end(bytes, at + 1, |byte| byte.is_ascii_alphabetic());
        let quote = *bytes.get(open)?;
        let close = match quote {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            b'/' | b'|' | b'"' | b'\'' => quote,
            _ => return None,
        };
        let stop = self.part_end(open + 1, quote, close);
        let stop = run_end(bytes, stop, |byte| byte.is_ascii_alphabetic());
        self.span(at..stop, TokenKind::String);
        self.ends_value();
        Some(stop)
    }

    /// Lexes the symbol of Ruby at `at`, if one starts there: its end.
    pub(super) fn symbol(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let end = match bytes.get(at + 1)? {
            b'"' => quoted_end(bytes, at + 2, b"\"", true).0,
            byte if is_name_start(*byte) => {
                let end = run_end(bytes, at + 1, is_name_byte);
                end + usize::from(matches!(bytes.get(end), Some(b'?' | b'!')))
            }
            _ => return None,
        };
        self.span(at..end, TokenKind::String);
        self.ends_value();
        Some(end)
    }

    /// Notes the here-document that the `<<` at `at` opens, if it does: the
    /// end of the word behind it.
    pub(super) fn here(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        let php = self.has(PHP) && bytes.get(at + 2) == Some(&b'<');
        if !(php || self.has(RUBY | HERE_DOCUMENTS)) || (self.has(RUBY) && self.divides(at)) {
            return None;
        }
        let mut start = at + 2;
        let is_indented = matches!(bytes.get(start), Some(b'~' | b'-'));
        if php {
            start = skip_blanks(bytes, start + 1);
        } else if is_indented {
            start += 1;
        }
        let quote = bytes.get(start).copied();
        let quote = quote.filter(|quote| matches!(quote, b'"' | b'\''));
        let word = start + usize::from(quote.is_some());
        let end = run_end(bytes, word, is_name_byte);
        // `a <<b` puts something into a list.
        let is_word = quote.is_some() || is_indented || php || self.has(HERE_DOCUMENTS);
        let is_capital = bytes.get(word).is_some_and(u8::is_ascii_uppercase);
        let is_number = bytes.get(word).is_some_and(u8::is_ascii_digit);
        if end == word
            || is_number
            || !(is_word || is_capital)
            || quote.is_some_and(|q| bytes.get(end) != Some(&q))
        {
            return None;
        }
        self.here = Some((hash(&bytes[word..end]), quote == Some(b'\'')));
        let after = end + usize::from(quote.is_some());
        self.span(at..after, TokenKind::Keyword);
        self.ends_value();
        Some(after)
    }

    /// Marks a line of a here-document.
    pub(super) fn here_document(&mut self, literal: bool) {
        /// What a here-document holds in the languages that have one.
        const HELD: [Quotes; 5] = [
            Quotes::new("", "")
                .escaped(Escape::None)
                .holding(Inside::Text),
            Quotes::new("", "").holding(Inside::Php),
            Quotes::new("", "").holding(Inside::Ruby),
            Quotes::new("", "")
                .escaped(Escape::None)
                .holding(Inside::Hcl),
            Quotes::new("", "").holding(Inside::Dollar),
        ];
        let quotes = if literal {
            &HELD[0]
        } else if self.has(PHP) {
            &HELD[1]
        } else if self.has(RUBY) {
            &HELD[2]
        } else if self.has(PERL) {
            &HELD[4]
        } else {
            &HELD[3]
        };
        self.inside(0, 0, quotes, None);
    }
}

/// Whether `text` begins with one character in quotes, which can be an escape.
fn holds_one(text: &str) -> bool {
    let mut letters = text.chars();
    let quote = letters.next();
    match letters.next() {
        // An escape can be long, as `'\u{1F}'` is, but has no blank.
        Some('\\') => {
            let behind = letters.as_str();
            let end = behind[behind.chars().next().map_or(0, char::len_utf8)..].find('\'');
            end.is_some_and(|end| end < 12)
        }
        Some(own) => Some(own) != quote && letters.next() == quote,
        None => false,
    }
}

/// Whether `text` has nothing but blanks. It is read up to the first other character only.
fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// Whether `bytes`, the rest of a line in a string, end in a backslash that
/// no other one escapes.
fn ends_in_backslash(bytes: &[u8]) -> bool {
    let backslashes = bytes.iter().rev().take_while(|byte| **byte == b'\\');
    backslashes.count() % 2 == 1
}

/// Where the inside of the long bracket at `at` starts, and how many `=` it
/// has, if there is one.
pub(super) fn long_bracket(bytes: &[u8], at: usize) -> Option<(usize, u32)> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let end = run_end(bytes, at + 1, |byte| byte == b'=');
    let level = u32::try_from(end - at - 1).unwrap_or(u32::MAX).min(0xff);
    (bytes.get(end) == Some(&b'[')).then_some((end + 1, level))
}

/// The end of the regular expression whose `/` is at `at`, with its flags, if
/// it closes in the line.
pub(super) fn regex_end(bytes: &[u8], at: usize) -> Option<usize> {
    let limit = ahead(bytes, at);
    let mut is_in_class = false;
    let mut index = at + 1;
    while index < limit {
        match bytes[index] {
            b'\\' => index += 1,
            b'[' => is_in_class = true,
            b']' => is_in_class = false,
            b'/' if !is_in_class => {
                let is_flag = |byte: u8| byte.is_ascii_alphabetic();
                return Some(run_end(bytes, index + 1, is_flag));
            }
            _ => {}
        }
        index += 1;
    }
    None
}
