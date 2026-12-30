//! Dart.

use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, Escape, FIELDS, Grammar, Inside, NESTED_COMMENTS, PLAIN,
    Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "dart",
    name: "Dart",
    extensions: &["dart"],
    programs: &["dart"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    long_strings: true,
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["dart run {file}"]),
    icon: Drawing::Badge("DA", [0x0A_70_8C, 0x5A_C8_DE]),
    shape: Shape {
        library: &[include_str!("../names/library/dart.txt")],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "assert async await bool break case catch class const continue default do double else \
         enum extends false final finally for if in int is new null num operator rethrow return super \
         switch this throw true try var void while with yield"
    ),
    contextual: words!(
        "abstract as base covariant deferred dynamic export extension external factory get hide \
         implements import interface late library mixin on part required sealed set \
         show static sync typedef when"
    ),
    types: words!("bool double dynamic int num"),
    before_types: words!("extends implements is new with"),
    capitals: Capitals::Types,
    strings: &[
        Quotes::THREE_DOUBLE.after(&["r"]).escaped(Escape::None),
        Quotes::THREE_SINGLE.after(&["r"]).escaped(Escape::None),
        Quotes::DOUBLE.after(&["r"]).escaped(Escape::None),
        Quotes::SINGLE.after(&["r"]).escaped(Escape::None),
        Quotes::THREE_DOUBLE.holding(Inside::Dollar),
        Quotes::THREE_SINGLE.holding(Inside::Dollar),
        Quotes::DOUBLE.holding(Inside::Dollar),
        Quotes::SINGLE.holding(Inside::Dollar),
    ],
    definers: words!("factory"),
    paths: words!("library"),
    has: TYPED | FIELDS | CAPITAL_TYPES | ANNOTATIONS | NESTED_COMMENTS,
    ..PLAIN
};
