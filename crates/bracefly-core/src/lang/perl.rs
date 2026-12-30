//! Perl.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    BARE_CALLS, Capitals, Escape, Grammar, HERE_DOCUMENTS, Inside, PERL, PLAIN, Quotes, REGEX,
};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "perl",
    name: "Perl",
    extensions: &["pl", "pm", "t"],
    programs: &["perl"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\'', '`'],
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["perl {file}"]).only(&["pl", "t"]),
    icon: Drawing::Badge("PL", [0x3A_5E_8C, 0x92_B8_EA]),
    type_words: &["package"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "BEGIN END __FILE__ __LINE__ __PACKAGE__ and cmp continue default defined delete \
         do else elsif eq eval exists for foreach ge given goto gt if last le local lt my \
         ne next no not or our package redo require return sort state sub undef unless \
         until use wantarray when while xor"
    ),
    capitals: Capitals::Types,
    comments: &["#"],
    block: None,
    strings: &[
        Quotes::DOUBLE.holding(Inside::Dollar).over_lines(),
        Quotes::SINGLE.escaped(Escape::BeforeQuote).over_lines(),
        Quotes::new("`", "`").holding(Inside::Dollar).over_lines(),
    ],
    signs: b"$@%",
    definers: words!("sub"),
    paths: words!("no package use"),
    has: REGEX | PERL | HERE_DOCUMENTS | BARE_CALLS,
    ..PLAIN
};
