//! TOML.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, GREY, KNOBS, PICTURE};
use crate::lex::toml;
use crate::lex::words::OF_DATA;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "toml",
    name: "TOML",
    extensions: &["toml"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    long_strings: true,
    lexer: Lexer::Own(toml::lex),
    words: &[&OF_DATA],
    in_names: b"-",
    outline: Style::Tables,
    icon: Drawing::Parts(&[(GREY, &[(PICTURE, KNOBS)])]),
    ..Definition::NEW
};
