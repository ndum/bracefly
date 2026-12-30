//! YAML.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::{Drawing, PICTURE, Paint, RED};
use crate::lex::words::OF_DATA;
use crate::lex::yaml;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "yaml",
    name: "YAML",
    extensions: &["yaml", "yml"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    level: Usual::OnlySpaces(2),
    blocks: Blocks {
        signs: &[":"],
        splits_braces: false,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(yaml::lex),
    words: &[&OF_DATA],
    in_names: b"-",
    outline: Style::Keys,
    icon: Drawing::Parts(&[(
        RED,
        &[
            (Paint::Area, "O3.2 4.2 1.1O5.8 8 1.1O5.8 11.8 1.1"),
            (PICTURE, "M6.4 4.2H13M9 8H13.4M9 11.8H12.2"),
        ],
    )]),
    ..Definition::NEW
};
