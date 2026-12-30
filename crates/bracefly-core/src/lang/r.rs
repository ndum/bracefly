//! R.

use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{ASSIGNED, Escape, FIELDS, Grammar, PLAIN, Quotes, SIGNS_AS_DOTS};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "r",
    name: "R",
    files: &[".rprofile"],
    extensions: &["r"],
    programs: &["rscript"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["Rscript {file}"]),
    icon: Drawing::Badge("R", [0x2C_62_AE, 0x88_B6_F6]),
    shape: Shape::LOOSE,
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "FALSE Inf NA NA_character_ NA_complex_ NA_integer_ NA_real_ NULL NaN TRUE break else \
         for function if in next repeat return while"
    ),
    comments: &["#"],
    block: None,
    strings: &[
        Quotes::DOUBLE
            .after(&["r"])
            .escaped(Escape::None)
            .over_lines(),
        Quotes::SINGLE
            .after(&["r"])
            .escaped(Escape::None)
            .over_lines(),
        Quotes::DOUBLE.over_lines(),
        Quotes::SINGLE.over_lines(),
        Quotes::NAME,
    ],
    in_names: b".",
    has: FIELDS | ASSIGNED | SIGNS_AS_DOTS,
    ..PLAIN
};
