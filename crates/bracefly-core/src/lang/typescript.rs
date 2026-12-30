//! TypeScript without JSX.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::js;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "typescript",
    name: "TypeScript",
    extensions: &["ts", "mts", "cts"],
    programs: &["deno", "bun", "ts-node"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\'', '`'],
    lexer: Lexer::Own(|text, base, state, tokens| {
        js::lex(text, base, state, tokens, js::Dialect::TypeScript);
    }),
    words: &[&js::RESERVED, &js::CONTEXTUAL, &js::OF_TYPES, &js::TYPES],
    in_names: b"$",
    run: Run::by(&["node {file}"]),
    icon: Drawing::Badge("TS", [0x2A_66_B2, 0x7E_B6_F6]),
    shape: Shape {
        own: &["this"],
        library: &[include_str!("../names/library/javascript.txt")],
        ..Shape::COLON
    },
    ..Definition::NEW
};
