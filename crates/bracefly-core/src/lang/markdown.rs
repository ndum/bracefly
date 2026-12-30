//! Markdown.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{BLUE, Drawing, PICTURE};
use crate::lex::markdown;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "markdown",
    name: "Markdown",
    extensions: &["md", "markdown"],
    comments: CommentMarks::TAGS,
    quotes: &['`'],
    is_prose: true,
    lexer: Lexer::Own(markdown::lex),
    outline: Style::Headings,
    icon: Drawing::Parts(&[(
        BLUE,
        &[
            (PICTURE, "B1.4 3.3 13.2 9.4 2"),
            (
                PICTURE,
                "M3.8 10V6L5.6 8.1L7.4 6V10M11.2 6V9.8M9.6 8.4L11.2 10L12.8 8.4",
            ),
        ],
    )]),
    ..Definition::NEW
};
