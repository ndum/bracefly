//! C.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ARROWS, Capitals, DIRECTIVES, DOUBLE_SQUARES, FIELDS, Grammar, PLAIN, Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "c",
    name: "C",
    extensions: &["c"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["{c} -g -o {built} {file}", "{built}"]),
    icon: Drawing::Badge("C", [0x33_62_A8, 0x86_B5_EE]),
    shape: Shape {
        library: &[include_str!("../names/library/c.txt")],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};

/// What stands before the strings of C and C++.
pub(super) const PREFIXES: &[&str] = &["", "L", "u8", "u", "U"];

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "_Alignas _Alignof _Atomic _BitInt _Bool _Complex _Decimal128 _Decimal32 _Decimal64 \
         _Generic _Imaginary _Noreturn _Static_assert _Thread_local alignas alignof auto bool \
         break case char const constexpr continue default do double else enum extern false \
         float for goto if inline int long nullptr register restrict return short signed sizeof \
         static static_assert struct switch thread_local true typedef typeof typeof_unqual \
         union unsigned void volatile while"
    ),
    types: words!(
        "FILE _BitInt _Bool _Complex _Decimal128 _Decimal32 _Decimal64 _Imaginary bool \
         char double float int long short signed unsigned va_list"
    ),
    capitals: Capitals::LikeC,
    strings: &[
        Quotes::DOUBLE.after(PREFIXES),
        Quotes::SINGLE.after(PREFIXES),
    ],
    has: TYPED | FIELDS | ARROWS | DIRECTIVES | DOUBLE_SQUARES,
    ..PLAIN
};
