//! Kotlin.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, Escape, FIELDS, Grammar, Inside, NESTED_COMMENTS, PLAIN,
    Quotes, RECEIVERS, TRAILING_BLOCKS,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "kotlin",
    name: "Kotlin",
    extensions: &["kt", "kts"],
    programs: &["kotlin"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    long_strings: true,
    blocks: Blocks {
        signs: &["->"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&[
        "kotlinc {file} -include-runtime -d {built}.jar",
        "java -jar {built}.jar",
    ])
    .only(&["kt"]),
    icon: Drawing::Badge("KT", [0x78_42_C4, 0xC2_9E_F6]),
    shape: Shape {
        own: &["this"],
        library: &[
            include_str!("../names/library/kotlin.txt"),
            include_str!("../names/library/java.txt"),
        ],
        ..Shape::COLON
    },
    type_words: &["object"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "as break catch class companion constructor continue do else false finally for fun if \
         import in init interface internal is lateinit null object override package private \
         protected public return sealed super suspend this throw true try typealias typeof val \
         var when while"
    ),
    contextual: words!(
        "abstract actual annotation by const context crossinline data enum expect external \
         final get infix inline inner noinline open operator out reified set tailrec value \
         vararg where"
    ),
    capitals: Capitals::Types,
    strings: &[
        Quotes::THREE_DOUBLE
            .escaped(Escape::None)
            .holding(Inside::Dollar),
        Quotes::DOUBLE.holding(Inside::Dollar),
        Quotes::SINGLE,
        Quotes::NAME,
    ],
    definers: words!("fun"),
    paths: words!("import package"),
    has: FIELDS | CAPITAL_TYPES | ANNOTATIONS | NESTED_COMMENTS | RECEIVERS | TRAILING_BLOCKS,
    ..PLAIN
};
