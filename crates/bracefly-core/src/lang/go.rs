//! Go.

use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{Capitals, Escape, FIELDS, Grammar, Keys, PLAIN, Quotes, RECEIVERS};
use crate::lex::words::words;
use crate::names::{Shape, Types};

pub(super) const DEFINITION: Definition = Definition {
    id: "go",
    name: "Go",
    extensions: &["go"],
    fences: &["golang"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\'', '`'],
    level: Usual::Tab,
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["go run {file}"]),
    icon: Drawing::Badge("GO", [0x0A_73_92, 0x58_CA_E8]),
    shape: Shape {
        types: Types::Behind,
        library: &[include_str!("../names/library/go.txt")],
        ..Shape::NONE
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "any bool break byte case chan comparable complex128 complex64 const continue default \
         defer else error fallthrough false float32 float64 for func go goto if import int \
         int16 int32 int64 int8 interface iota map nil package range return rune select string \
         struct switch true type uint uint16 uint32 uint64 uint8 uintptr var"
    ),
    types: words!(
        "any bool byte comparable complex128 complex64 error float32 float64 int int16 \
         int32 int64 int8 rune string uint uint16 uint32 uint64 uint8 uintptr"
    ),
    before_types: words!("type"),
    capitals: Capitals::LikeGo,
    strings: &[
        Quotes::DOUBLE,
        Quotes::SINGLE,
        Quotes::new("`", "`").escaped(Escape::None).over_lines(),
    ],
    definers: words!("func"),
    keys: Keys::First(b':'),
    has: FIELDS | RECEIVERS,
    ..PLAIN
};
