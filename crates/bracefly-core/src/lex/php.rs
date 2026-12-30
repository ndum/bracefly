//! The lexer of PHP: HTML with code between `<?php`, `<?=` or `<?` and `?>`,
//! whose tags are keywords. The lexer of HTML sees the text around the code as
//! if each piece were a line of its own.
//!
//! The first slot keeps the state of the code, the slots after it that of
//! HTML. The word that ends a here-document goes into the last one, which
//! else only a script with much left open in it needs.

use super::code::{
    self, ANY_CASE, ARROWS, Capitals, Escape, FIELDS, Grammar, HASH_SQUARES, Inside, PHP, PLAIN,
    Quotes,
};
use super::scan::skip_blanks;
use super::words::words;
use super::{Tokens, html};
use crate::lang::Language;
use crate::theme::TokenKind;

/// The code between `<?php` and `?>`.
pub(crate) static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "__class__ __dir__ __file__ __function__ __line__ __method__ __namespace__ __trait__ \
         abstract and array as bool break callable case catch class clone const continue \
         declare default die do echo else elseif empty enddeclare endfor endforeach endif \
         endswitch endwhile enum eval exit extends false final finally float fn for foreach \
         function global goto if implements include include_once instanceof insteadof int \
         interface isset iterable list match mixed namespace never new null object or parent \
         print private protected public readonly require require_once return self static string \
         switch throw trait true try unset use var void while xor yield"
    ),
    contextual: words!("from"),
    types: words!("array bool callable float int iterable mixed object string"),
    before_types: words!("extends implements instanceof insteadof new"),
    capitals: Capitals::Types,
    comments: &["//", "#"],
    strings: &[
        Quotes::DOUBLE.holding(Inside::Php).over_lines(),
        Quotes::SINGLE.escaped(Escape::BeforeQuote).over_lines(),
        Quotes::new("`", "`").holding(Inside::Php).over_lines(),
    ],
    signs: b"$",
    fixed: words!("this"),
    definers: words!("function"),
    paths: words!("namespace use"),
    has: ANY_CASE | FIELDS | ARROWS | HASH_SQUARES | PHP,
    ..PLAIN
};

/// The line starts in the code.
pub(super) const IN_CODE: u32 = 1 << 31;

/// The start and the end of the first tag in `text` that opens code; a
/// declaration of XML opens none.
fn opening_tag(text: &str) -> Option<(usize, usize)> {
    text.match_indices("<?").find_map(|(at, _)| {
        let rest = &text.as_bytes()[at + 2..];
        let word = rest.iter().take_while(|byte| byte.is_ascii_alphanumeric());
        let length = word.count();
        let is_php = rest[..length].eq_ignore_ascii_case(b"php");
        match rest.first() {
            Some(b'=') => Some((at, at + 3)),
            _ if length == 0 || is_php => Some((at, at + 2 + length)),
            _ => None,
        }
    })
}

/// Lexes `text`, which starts at byte `base` of its line.
pub(crate) fn lex(text: &str, base: usize, state: &mut [u32], tokens: &mut Tokens) {
    let Some((first, outer)) = state.split_first_mut() else {
        return;
    };
    let mut at = 0;
    while at < text.len() {
        if *first & IN_CODE == 0 {
            let tag = opening_tag(&text[at..]).map(|(start, end)| (at + start, at + end));
            let (start, end) = tag.unwrap_or((text.len(), text.len()));
            tokens.region(base + at, Language::Html, false);
            if !outer.is_empty() {
                let dialect = html::Dialect::Html;
                html::lex(&text[at..start], base + at, outer, tokens, dialect);
            }
            tokens.span(base + start..base + end, TokenKind::Keyword);
            if tag.is_some() {
                *first = IN_CODE;
                tokens.region(base + end, Language::Php, false);
            }
            at = end;
            continue;
        }
        if at == 0 {
            // A tag at the start of a code block in Markdown, which holds
            // code from its first line on.
            let start = skip_blanks(text.as_bytes(), 0);
            if *first == IN_CODE
                && let Some((0, length)) = opening_tag(&text[start..])
            {
                tokens.span(base + start..base + start + length, TokenKind::Keyword);
                at = start + length;
            }
        }
        let saved = *first & !IN_CODE;
        let word = outer.last().copied().filter(|_| code::has_word(saved));
        let mut slots = [saved, word.unwrap_or(0)];
        let rest = &text[at..];
        at += code::lex(rest, base + at, &mut slots, tokens, &GRAMMAR);
        if let Some(last) = outer.last_mut()
            && (word.is_some() || code::has_word(slots[0]))
        {
            *last = slots[1];
        }
        *first = slots[0] | IN_CODE;
        if at < text.len() {
            // The tag that ends the code.
            tokens.region(base + at, Language::Html, false);
            tokens.span(base + at..base + at + 2, TokenKind::Keyword);
            *first = 0;
            at += 2;
        }
    }
}
