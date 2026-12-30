//! C++, also in the headers that C shares with it.

use super::c::PREFIXES;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ARROWS, CPP, Capitals, DIRECTIVES, DOUBLE_SQUARES, FIELDS, Grammar, PLAIN, Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "cpp",
    name: "C++",
    extensions: &[
        "cpp", "cc", "cxx", "c++", "cppm", "ixx", "h", "hh", "hpp", "hxx", "h++", "inl", "ipp",
        "tpp", "ino",
    ],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Shared(&GRAMMAR),
    // Without a standard the compiler of Apple takes that of 1998.
    run: Run::by(&["{cpp} -std=c++20 -g -o {built} {file}", "{built}"])
        .only(&["cpp", "cc", "cxx", "c++"]),
    icon: Drawing::Badge("C+", [0x3A_55_B4, 0x92_AC_F6]),
    shape: Shape {
        library: &[
            include_str!("../names/library/cpp.txt"),
            include_str!("../names/library/c.txt"),
        ],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "alignas alignof and and_eq asm auto bitand bitor bool break case catch char char16_t \
         char32_t char8_t class co_await co_return co_yield compl concept const const_cast \
         consteval constexpr constinit continue decltype default delete do double dynamic_cast \
         else enum explicit export extern false final float for friend goto if inline int long \
         mutable namespace new noexcept not not_eq nullptr operator or or_eq override private \
         protected public register reinterpret_cast requires return short signed sizeof static \
         static_assert static_cast struct switch template this thread_local throw true try \
         typedef typeid typename union unsigned using virtual void volatile wchar_t while xor \
         xor_eq"
    ),
    contextual: words!("import module"),
    types: words!(
        "FILE bool char char16_t char32_t char8_t double float int long short signed \
         unsigned va_list wchar_t"
    ),
    before_types: words!("new"),
    capitals: Capitals::LikeC,
    strings: &[
        Quotes::DOUBLE.after(PREFIXES),
        Quotes::SINGLE.after(PREFIXES),
    ],
    has: TYPED | FIELDS | ARROWS | DIRECTIVES | DOUBLE_SQUARES | CPP,
    ..PLAIN
};
