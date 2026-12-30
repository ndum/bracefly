//! Python.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, Escape, FIELDS, Grammar, Inside, PLAIN, Quotes,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "python",
    name: "Python",
    files: &["sconstruct", "sconscript", "wscript"],
    extensions: &["py", "pyi", "pyw"],
    programs: &["python", "pypy"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    long_strings: true,
    blocks: Blocks {
        signs: &[":"],
        ends: &["elif", "else", "except", "finally"],
        behind: " :",
        goes_on: &["if", "elif", "for", "while", "try", "except"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["{python} {file}"]).only(&["py", "pyw"]),
    icon: Drawing::Badge("PY", [0x2A_66_98, 0x82_BA_EA]),
    shape: Shape {
        own: &["cls", "self"],
        assigns: true,
        library: &[include_str!("../names/library/python.txt")],
        ..Shape::COLON
    },
    ..Definition::NEW
};

/// What stands before the strings of Python: nothing or a letter that leaves
/// them as they are, those without escapes, those with code, and both.
const USUAL: &[&str] = &["", "b", "u"];
const RAW: &[&str] = &["r", "br", "rb"];
const CODE: &[&str] = &["f", "t"];
const RAW_CODE: &[&str] = &["fr", "rf", "tr", "rt"];

/// `quotes` with each of these before it.
const fn with_prefixes(quotes: Quotes) -> [Quotes; 4] {
    let (raw, code) = (Escape::Kept, Inside::Braces(1));
    [
        quotes.after(USUAL),
        quotes.after(RAW).escaped(raw),
        quotes.after(CODE).holding(code),
        quotes.after(RAW_CODE).escaped(raw).holding(code),
    ]
}

/// The strings of Python in three quotes and in one, double and single.
const STRINGS: [[Quotes; 4]; 4] = [
    with_prefixes(Quotes::THREE_DOUBLE),
    with_prefixes(Quotes::THREE_SINGLE),
    with_prefixes(Quotes::DOUBLE),
    with_prefixes(Quotes::SINGLE),
];

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "Ellipsis False None NotImplemented True and as assert async await break class cls \
         continue def del elif else except finally for from global if import in is lambda \
         nonlocal not or pass raise return self try while with yield"
    ),
    contextual: words!("case match type"),
    types: words!(
        "bool bytearray bytes complex dict float frozenset int list memoryview object \
         set str tuple"
    ),
    capitals: Capitals::Words,
    comments: &["#"],
    block: None,
    strings: STRINGS.as_flattened(),
    definers: words!("def"),
    paths: words!("from import"),
    has: FIELDS | ANNOTATIONS | CAPITAL_TYPES,
    ..PLAIN
};
