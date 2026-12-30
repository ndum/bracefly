//! Julia.

use super::blocks::{BEHIND_BRACKETS, Blocks, Line};
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, EQUATIONS, Escape, FIELDS, Grammar, Inside,
    NESTED_COMMENTS, PLAIN, Quotes,
};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "julia",
    name: "Julia",
    extensions: &["jl"],
    programs: &["julia"],
    comments: CommentMarks {
        line: Some("#"),
        block: Some(("#=", "=#")),
    },
    quotes: &['"', '`'],
    long_strings: true,
    blocks: Blocks {
        words: &["begin", "do", "else", "finally", "let", "quote", "try"],
        opens: |line| begins_block(line),
        ends: &["end", "else", "elseif", "catch", "finally"],
        behind: BEHIND_BRACKETS,
        in_brackets: true,
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["julia {file}"]),
    icon: Drawing::Badge("JL", [0x7A_44_A6, 0xC8_9E_EC]),
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "abstract baremodule begin break catch const continue do else elseif end export \
         false finally for function global if import in isa let local macro missing module \
         mutable nothing primitive public quote return struct true try type using where \
         while"
    ),
    capitals: Capitals::Words,
    comments: &["#"],
    block: Some(("#=", "=#")),
    strings: &[
        Quotes::THREE_DOUBLE
            .after(&["raw", "r"])
            .escaped(Escape::Kept),
        Quotes::THREE_DOUBLE.holding(Inside::PowerShell),
        Quotes::DOUBLE.after(&["raw", "r"]).escaped(Escape::Kept),
        Quotes::DOUBLE
            .after(&["", "b", "big", "v"])
            .holding(Inside::PowerShell)
            .over_lines(),
        Quotes::CHARACTER,
        Quotes::new("`", "`").holding(Inside::PowerShell),
    ],
    in_names: b"!",
    definers: words!("function macro"),
    paths: words!("import using"),
    has: FIELDS | ANNOTATIONS | NESTED_COMMENTS | EQUATIONS | CAPITAL_TYPES,
    ..PLAIN
};

/// Whether `line` begins with a word that needs an `end`, which it has not.
fn begins_block(line: &Line) -> bool {
    const OPENERS: [&str; 10] = [
        "abstract", "catch", "elseif", "for", "function", "if", "macro", "module", "struct",
        "while",
    ];
    let mut ends = line.code.match_indices("end");
    if ends.any(|(at, word)| line.has_keyword_at(at, word)) {
        return false;
    }
    let mut at = line.first_after(0);
    if line.has_keyword_at(at, "mutable") {
        at = line.first_after(at + "mutable".len());
    }
    let is_type = line.has_keyword_at(at, "abstract");
    !is_type && OPENERS.iter().any(|word| line.has_keyword_at(at, word))
}
