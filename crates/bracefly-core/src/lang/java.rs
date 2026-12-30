//! Java.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, FIELDS, Grammar, PLAIN, Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "java",
    name: "Java",
    extensions: &["java"],
    programs: &["java"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    long_strings: true,
    blocks: Blocks {
        signs: &["->"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["java {file}"]),
    icon: Drawing::Badge("JA", [0xAE_40_28, 0xF2_9C_88]),
    shape: Shape {
        library: &[include_str!("../names/library/java.txt")],
        ..Shape::TYPE_FIRST
    },
    type_words: &["@interface"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "abstract assert boolean break byte case catch char class const continue default do \
         double else enum extends false final finally float for goto if implements import \
         instanceof int interface long native new null package private protected public return \
         short static strictfp super switch synchronized this throw throws transient true try \
         void volatile while"
    ),
    contextual: words!(
        "exports module opens permits provides record requires sealed transitive uses var when \
         yield"
    ),
    types: words!("boolean byte char double float int long short"),
    before_types: words!("extends implements instanceof new throws"),
    capitals: Capitals::Types,
    strings: &[Quotes::THREE_DOUBLE, Quotes::DOUBLE, Quotes::SINGLE],
    paths: words!("import package"),
    has: TYPED | FIELDS | CAPITAL_TYPES | ANNOTATIONS,
    ..PLAIN
};
