//! SCSS, the language of Sass with braces.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, HASH, PINK, Paint};
use crate::lex::css;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "scss",
    name: "SCSS",
    extensions: &["scss"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Own(|text, base, state, tokens| {
        css::lex(text, base, state, tokens, css::Dialect::Scss);
    }),
    words: &[&css::PROPERTIES, &css::VALUES, &css::RULES, &css::CONTROLS],
    in_names: b"-",
    outline: Style::Blocks,
    icon: Drawing::Parts(&[(PINK, &[(Paint::Line(1.4), HASH)])]),
    ..Definition::NEW
};
