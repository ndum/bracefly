//! TypeScript with JSX.

use super::blocks::{Blocks, Tags};
use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::Drawing;
use crate::lex::js;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "tsx",
    name: "TSX",
    extensions: &["tsx"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\'', '`'],
    blocks: Blocks {
        tags: Tags::Html,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(|text, base, state, tokens| {
        js::lex(text, base, state, tokens, js::Dialect::Tsx);
    }),
    words: &[&js::RESERVED, &js::CONTEXTUAL, &js::OF_TYPES, &js::TYPES],
    in_names: b"$",
    icon: Drawing::Badge("TS", [0x2A_66_B2, 0x7E_B6_F6]),
    shape: Shape {
        own: &["this"],
        library: &[include_str!("../names/library/javascript.txt")],
        ..Shape::COLON
    },
    ..Definition::NEW
};
