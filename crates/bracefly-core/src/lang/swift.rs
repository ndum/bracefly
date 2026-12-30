//! Swift.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, Escape, FIELDS, Grammar, HASH_NAMES, Inside,
    NESTED_COMMENTS, PLAIN, Quotes, TRAILING_BLOCKS,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "swift",
    name: "Swift",
    extensions: &["swift"],
    programs: &["swift"],
    comments: CommentMarks::SLASHES,
    quotes: &['"'],
    long_strings: true,
    blocks: Blocks {
        words: &["in"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["swiftc -g -o {built} {file}", "{built}"]),
    icon: Drawing::Badge("SW", [0xBC_4A_1A, 0xFF_A0_74]),
    shape: Shape {
        library: &[include_str!("../names/library/swift.txt")],
        ..Shape::COLON
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "Self as associatedtype async await break case catch class continue default defer \
         deinit do else enum extension fallthrough false fileprivate for func guard if import \
         in indirect init inout internal is let nil open operator precedencegroup private \
         protocol public repeat rethrows return self static struct subscript super switch throw \
         throws true try typealias var where while"
    ),
    contextual: words!(
        "actor any borrowing consuming convenience didSet dynamic each final get infix isolated \
         lazy macro mutating nonisolated nonmutating optional override package postfix prefix \
         required sending set some unowned weak willSet"
    ),
    capitals: Capitals::Types,
    strings: &[
        Quotes::new("\"\"\"", "\"\"\"##")
            .after(&["##"])
            .escaped(Escape::None)
            .over_lines(),
        Quotes::new("\"\"\"", "\"\"\"#")
            .after(&["#"])
            .escaped(Escape::None)
            .over_lines(),
        Quotes::THREE_DOUBLE.holding(Inside::Swift),
        Quotes::new("\"", "\"##")
            .after(&["##"])
            .escaped(Escape::None),
        Quotes::new("\"", "\"#").after(&["#"]).escaped(Escape::None),
        Quotes::DOUBLE.holding(Inside::Swift),
        Quotes::NAME,
    ],
    signs: b"$",
    definers: words!("func"),
    paths: words!("import"),
    has: FIELDS | CAPITAL_TYPES | ANNOTATIONS | HASH_NAMES | NESTED_COMMENTS | TRAILING_BLOCKS,
    ..PLAIN
};
