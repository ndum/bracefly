//! HTML.

use super::blocks::{Blocks, Tags};
use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, ORANGE, Paint};
use crate::lex::html;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "html",
    name: "HTML",
    extensions: &["html", "htm", "xhtml"],
    comments: CommentMarks::TAGS,
    quotes: &['"', '\''],
    blocks: Blocks {
        tags: Tags::Html,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(|text, base, state, tokens| {
        html::lex(text, base, state, tokens, html::Dialect::Html);
    }),
    words: &[&html::TAGS, &html::ATTRIBUTES],
    in_names: b"-",
    outline: Style::Tags,
    icon: Drawing::Parts(&[(
        ORANGE,
        &[(
            Paint::Line(1.4),
            "M5.2 4.6L1.8 8L5.2 11.4M10.8 4.6L14.2 8L10.8 11.4M9 3.6L7 12.4",
        )],
    )]),
    ..Definition::NEW
};
