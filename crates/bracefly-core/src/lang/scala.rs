//! Scala.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, Escape, FIELDS, Grammar, Inside, NESTED_COMMENTS, PLAIN,
    Quotes, TRAILING_BLOCKS,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "scala",
    name: "Scala",
    extensions: &["scala", "sbt", "sc"],
    programs: &["scala"],
    comments: CommentMarks::SLASHES,
    quotes: &['"'],
    long_strings: true,
    level: Usual::Spaces(2),
    blocks: Blocks {
        signs: &["=>", "=", ":"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["scala {file}"]).only(&["scala", "sc"]),
    icon: Drawing::Badge("SC", [0xB4_2E_36, 0xF4_92_94]),
    shape: Shape {
        own: &["this"],
        ..Shape::COLON
    },
    type_words: &["object"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "abstract case catch class def do else enum export extends false final finally for \
         given if implicit import lazy match new null object override package private \
         protected return sealed super then this throw trait true try type val var while \
         with yield"
    ),
    contextual: words!("as derives end extension infix inline opaque open transparent using"),
    before_types: words!("extends new with"),
    capitals: Capitals::Types,
    strings: &[
        Quotes::THREE_DOUBLE
            .after(&["s", "f", "raw"])
            .escaped(Escape::None)
            .holding(Inside::Dollar),
        Quotes::THREE_DOUBLE.escaped(Escape::None),
        Quotes::DOUBLE.after(&["s", "f"]).holding(Inside::Dollar),
        Quotes::DOUBLE
            .after(&["raw"])
            .escaped(Escape::Kept)
            .holding(Inside::Dollar),
        Quotes::DOUBLE,
        Quotes::CHARACTER,
        Quotes::NAME,
    ],
    definers: words!("def"),
    paths: words!("import package"),
    has: FIELDS | CAPITAL_TYPES | ANNOTATIONS | NESTED_COMMENTS | TRAILING_BLOCKS,
    ..PLAIN
};
