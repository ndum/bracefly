//! Rust.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::rust;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "rust",
    name: "Rust",
    extensions: &["rs"],
    comments: CommentMarks::SLASHES,
    quotes: &['"'],
    short_characters: true,
    lexer: Lexer::Own(rust::lex),
    words: &[&rust::KEYWORDS],
    run: Run::by(&["rustc -g --edition 2024 -o {built} {file}", "{built}"]),
    icon: Drawing::Badge("RS", [0xB4_4E_18, 0xF4_9C_70]),
    shape: Shape {
        own: &["Self", "self"],
        library: &[include_str!("../names/library/rust.txt")],
        ..Shape::COLON
    },
    ..Definition::NEW
};
