//! CSS.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{BLUE, Drawing, HASH, Paint};
use crate::lex::css;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "css",
    name: "CSS",
    extensions: &["css"],
    comments: CommentMarks {
        line: None,
        block: Some(("/*", "*/")),
    },
    quotes: &['"', '\''],
    lexer: Lexer::Own(|text, base, state, tokens| {
        css::lex(text, base, state, tokens, css::Dialect::Css);
    }),
    words: &[&css::PROPERTIES, &css::VALUES, &css::RULES],
    in_names: b"-",
    outline: Style::Blocks,
    icon: Drawing::Parts(&[(BLUE, &[(Paint::Line(1.4), HASH)])]),
    ..Definition::NEW
};
