//! JavaScript, with JSX in every file.

use super::blocks::{Blocks, Tags};
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::js;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "javascript",
    name: "JavaScript",
    extensions: &["js", "mjs", "cjs", "jsx"],
    programs: &["node", "nodejs"],
    fences: &["node"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\'', '`'],
    blocks: Blocks {
        tags: Tags::Html,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(|text, base, state, tokens| {
        js::lex(text, base, state, tokens, js::Dialect::JavaScript);
    }),
    words: &[&js::RESERVED, &js::CONTEXTUAL],
    in_names: b"$",
    run: Run::by(&["node {file}"]).only(&["js", "mjs", "cjs"]),
    icon: Drawing::Badge("JS", [0x84_66_00, 0xEA_CA_50]),
    shape: Shape {
        own: &["this"],
        library: &[include_str!("../names/library/javascript.txt")],
        ..Shape::NONE
    },
    ..Definition::NEW
};
