//! The lexer of Makefiles: targets as the names of functions, variables where they
//! are set and where they are used as properties, directives and special targets
//! as keywords, the functions of make as calls, and comments. The lines of a
//! recipe, which begin with a tab, go to the lexer of shell scripts.
//!
//! The first slot keeps what goes on after a backslash, the slots after it
//! the state of the shell.

use super::scan::{group_end, is_name_byte, run_end, skip_blanks};
use super::words::{Words, words};
use super::{Tokens, shell};
use crate::theme::TokenKind;

/// What goes on in the next line: nothing, text with variables in it, or a
/// line of a recipe.
const TEXT: u32 = 1;
const RECIPE: u32 = 2;
/// Between `define` and `endef`, where every line is text or of a recipe.
const DEFINING: u32 = 1 << 2;

/// The words at the start of a line that are no targets.
pub(crate) static DIRECTIVES: Words = words!(
    "-include define else endef endif export ifdef ifeq ifndef ifneq include load override \
     private sinclude undefine unexport vpath"
);

/// The functions of GNU make.
pub(crate) static FUNCTIONS: Words = words!(
    "abspath addprefix addsuffix and basename call dir error eval file filter filter-out \
     findstring firstword flavor foreach guile if info intcmp join lastword let notdir or \
     origin patsubst realpath shell sort strip subst suffix value warning wildcard word \
     wordlist words"
);

/// Whether `byte` may be part of the name of a function or a directive.
const fn is_word(byte: u8) -> bool {
    is_name_byte(byte) || byte == b'-'
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let Some((first, inner)) = state.split_first_mut() else {
        return;
    };
    let mut line = Line { text, base, tokens };
    let open = *first & (TEXT | RECIPE);
    let word = text.split_whitespace().next().unwrap_or("");
    let mut defining = *first & DEFINING;
    let is_recipe = open == RECIPE || (open == 0 && text.starts_with('\t'));
    if is_recipe && !inner.is_empty() {
        line.recipe(open == 0, inner);
    } else if is_recipe || open == TEXT || (defining != 0 && word != "endef") {
        line.text(0, text.len());
    } else {
        line.statement();
        defining = u32::from(word == "define") * DEFINING;
    }
    let open = match text.trim_end().ends_with('\\') {
        false => 0,
        true if is_recipe => RECIPE,
        true => TEXT,
    };
    *first = open | defining;
    if open != RECIPE {
        // Each line of a recipe has a shell of its own.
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

    /// Lexes a line that is no recipe and that no other one goes on in.
    fn statement(&mut self) {
        let bytes = self.bytes();
        let mut at = skip_blanks(bytes, 0);
        loop {
            let end = run_end(bytes, at, is_word);
            let word = &self.text[at..end];
            let is_blank = matches!(bytes.get(end), None | Some(b' ' | b'\t' | b'('));
            if !is_blank || !DIRECTIVES.has(word, false) {
                break;
            }
            self.span(at..end, TokenKind::Keyword);
            at = skip_blanks(bytes, end);
            match word {
                // Another directive or a variable can follow.
                "else" | "export" | "override" | "private" => {}
                "define" | "ifdef" | "ifndef" | "undefine" | "unexport" => {
                    let name = run_end(bytes, at, |byte| !b" \t:?+!=#$".contains(&byte));
                    self.span(at..name, TokenKind::Property);
                    self.text(name, bytes.len());
                    return;
                }
                _ => {
                    self.text(at, bytes.len());
                    return;
                }
            }
        }
        match self.sign(at) {
            Some((sign, true)) => self.variable(at, sign),
            Some((colon, false)) => {
                self.targets(at, colon);
                // A variable can be set for the targets alone.
                let after = run_end(bytes, colon, |byte| byte == b':');
                let after = skip_blanks(bytes, after);
                match self.sign(after) {
                    Some((sign, true)) => self.variable(after, sign),
                    _ => self.text(after, bytes.len()),
                }
            }
            None => self.text(at, bytes.len()),
        }
    }

    /// The first sign from `at` on that sets a variable, or the colon behind
    /// the targets of a rule, outside of what is in brackets; and whether it
    /// is the former.
    fn sign(&self, at: usize) -> Option<(usize, bool)> {
        let bytes = self.bytes();
        let mut at = at;
        while at < bytes.len() {
            match bytes[at] {
                b'#' => return None,
                b'$' => {
                    at = self.reference_end(at).unwrap_or(at + 1);
                    continue;
                }
                b'=' => return Some((at, true)),
                b'?' | b'+' | b'!' if bytes.get(at + 1) == Some(&b'=') => return Some((at, true)),
                b':' => {
                    let end = run_end(bytes, at, |byte| byte == b':');
                    return Some((at, bytes.get(end) == Some(&b'=')));
                }
                _ => at += 1,
            }
        }
        None
    }

    /// Marks the variable from `at` whose sign is at `sign`, and its value.
    fn variable(&mut self, at: usize, sign: usize) {
        let end = at + self.text[at..sign].trim_end().len();
        if self.text[at..end].contains('$') {
            self.text(at, end);
        } else {
            self.span(at..end, TokenKind::Property);
        }
        self.text(sign, self.text.len());
    }

    /// Marks the targets of a rule from `at` up to its `colon`.
    fn targets(&mut self, at: usize, colon: usize) {
        let bytes = self.bytes();
        let mut at = at;
        while at < colon {
            if let Some(end) = self.reference_end(at) {
                self.reference(at, end);
                at = end;
                continue;
            }
            let is_target = |byte: u8| !matches!(byte, b' ' | b'\t' | b'$');
            let end = run_end(&bytes[..colon], at + 1, is_target);
            let target = &self.text[at..end];
            // Such as `.PHONY`.
            let is_special = target.starts_with('.')
                && target.len() > 2
                && target[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte == b'_');
            if !matches!(bytes[at], b' ' | b'\t') {
                let kind = if is_special {
                    TokenKind::Keyword
                } else {
                    TokenKind::Function
                };
                self.span(at..end, kind);
                at = end;
            } else {
                at += 1;
            }
        }
    }

    /// Marks what is used of make in the text from `at` to `end`, and a
    /// comment.
    fn text(&mut self, at: usize, end: usize) {
        let bytes = self.bytes();
        let mut at = at;
        while at < end {
            if let Some(reference) = self.reference_end(at) {
                self.reference(at, reference);
                at = reference;
            } else if bytes[at] == b'#' && (at == 0 || bytes[at - 1] != b'\\') {
                self.span(at..bytes.len(), TokenKind::Comment);
                return;
            } else {
                at += 1;
            }
        }
    }

    /// The end of the variable or the function at `at`, if one is used there:
    /// `$(…)`, `${…}`, `$@` and its like, and `$$` for the sign itself. One
    /// that does not close in the line ends behind its name.
    fn reference_end(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes();
        if bytes[at] != b'$' {
            return None;
        }
        let open = *bytes.get(at + 1)?;
        let close = match open {
            b'(' => b')',
            b'{' => b'}',
            b' ' | b'\t' => return None,
            _ if open.is_ascii() => return Some(at + 2),
            _ => return None,
        };
        let end = group_end(bytes, at + 1, open, close);
        end.or_else(|| Some(run_end(bytes, at + 2, is_word)))
    }

    /// Marks the variable or the function from `at` to `end`.
    fn reference(&mut self, at: usize, end: usize) {
        let bytes = self.bytes();
        let kind = match bytes[at + 1] {
            b'$' => TokenKind::Keyword,
            _ => TokenKind::Property,
        };
        let name = run_end(bytes, at + 2, is_word);
        let is_function = matches!(bytes[at + 1], b'(' | b'{')
            && (name == end || matches!(bytes.get(name), Some(b' ' | b'\t')))
            && FUNCTIONS.has(&self.text[at + 2..name], false);
        if !is_function {
            self.span(at..end, kind);
            return;
        }
        self.span(at..name, TokenKind::Call);
        if name < end {
            let mut inside = Line {
                text: &self.text[..end - 1],
                base: self.base,
                tokens: self.tokens,
            };
            inside.text(name, end - 1);
            self.span(end - 1..end, TokenKind::Call);
        }
    }

    /// Lexes a line of a recipe with the lexer of shell scripts, which sees a
    /// name in the place of each variable of make; `starts` when no other
    /// line goes on in it.
    fn recipe(&mut self, starts: bool, inner: &mut [u32]) {
        let bytes = self.bytes();
        let mut at = 0;
        if starts {
            // Before the command can stand how make runs it.
            let blanks = skip_blanks(bytes, 0);
            at = run_end(bytes, blanks, |byte| b"@-+ \t".contains(&byte));
            let signs = blanks + self.text[blanks..at].trim_end().len();
            self.span(blanks..signs, TokenKind::Keyword);
        }
        let mut masked = String::with_capacity(bytes.len() - at);
        let mut references = Vec::new();
        let mut from = at;
        while from < bytes.len() {
            let Some(end) = self.reference_end(from) else {
                let next = run_end(bytes, from + 1, |byte| byte != b'$');
                masked.push_str(&self.text[from..next]);
                from = next;
                continue;
            };
            if bytes[from + 1] == b'$' {
                // The shell sees one of the two signs.
                masked.push_str("\u{1}$");
            } else {
                masked.extend(std::iter::repeat_n('x', end - from));
                references.push((from, end));
            }
            from = end;
        }
        let mut own = Tokens::default();
        shell::lex(&masked, at, inner, &mut own);
        let mut own = own.tokens.into_iter().peekable();
        // The marks of the shell, with those of make in their places.
        let mut last = TokenKind::Text;
        for (start, end) in references {
            while let Some(token) = own.next_if(|token| token.start < start) {
                self.tokens.mark(self.base + token.start, token.kind);
                last = token.kind;
            }
            self.reference(start, end);
            while let Some(token) = own.next_if(|token| token.start <= end) {
                last = token.kind;
            }
            self.tokens.mark(self.base + end, last);
        }
        for token in own {
            self.tokens.mark(self.base + token.start, token.kind);
        }
    }
}
