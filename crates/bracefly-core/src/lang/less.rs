//! Less.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, HASH, Paint, VIOLET};
use crate::lex::css;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "less",
    name: "Less",
    extensions: &["less"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Own(|text, base, state, tokens| {
        css::lex(text, base, state, tokens, css::Dialect::Less);
    }),
    words: &[&css::PROPERTIES, &css::VALUES, &css::RULES],
    in_names: b"-",
    outline: Style::Blocks,
    icon: Drawing::Parts(&[(VIOLET, &[(Paint::Line(1.4), HASH)])]),
    ..Definition::NEW
};
