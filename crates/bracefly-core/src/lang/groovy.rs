//! Groovy, also the build files of Gradle and Jenkins.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, BARE_CALLS, CAPITAL_TYPES, Capitals, FIELDS, Grammar, Inside, Keys, PLAIN, Quotes,
    REGEX, TRAILING_BLOCKS, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "groovy",
    name: "Groovy",
    files: &["jenkinsfile"],
    stems: &["jenkinsfile."],
    extensions: &["groovy", "gradle", "gvy"],
    programs: &["groovy"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    long_strings: true,
    blocks: Blocks {
        signs: &["->"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["groovy {file}"]).only(&["groovy", "gvy"]),
    icon: Drawing::Badge("GR", [0x35_72_86, 0x86_C6_DA]),
    shape: Shape {
        assigns: true,
        library: &[include_str!("../names/library/java.txt")],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "abstract as assert boolean break byte case catch char class continue def default do \
         double else enum extends false final finally float for goto if implements import in \
         instanceof int interface long native new null package private protected public return \
         short static strictfp super switch synchronized this throw throws trait transient true \
         try var void volatile while"
    ),
    contextual: words!("permits record sealed yield"),
    types: words!("boolean byte char double float int long short"),
    before_types: words!("extends implements instanceof new throws"),
    capitals: Capitals::Types,
    strings: &[
        Quotes::THREE_DOUBLE.holding(Inside::Dollar),
        Quotes::THREE_SINGLE,
        Quotes::DOUBLE.holding(Inside::Dollar),
        Quotes::SINGLE,
    ],
    paths: words!("import package"),
    keys: Keys::With(b':'),
    has: TYPED | FIELDS | CAPITAL_TYPES | ANNOTATIONS | TRAILING_BLOCKS | REGEX | BARE_CALLS,
    ..PLAIN
};
