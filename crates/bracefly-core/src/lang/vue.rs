//! The components of Vue: a page whose script and style sheet can be in other
//! languages, with code between its tags.

use super::definition::{Definition, Lexer};
use super::html;
use crate::icons::{Drawing, GREEN, Paint};
use crate::lex::html::{Dialect, lex};

pub(super) const DEFINITION: Definition = Definition {
    id: "vue",
    name: "Vue",
    extensions: &["vue"],
    lexer: Lexer::Own(|text, base, state, tokens| lex(text, base, state, tokens, Dialect::Vue)),
    icon: Drawing::Parts(&[(
        GREEN,
        &[(Paint::Line(1.4), "M1.8 3L8 13.4L14.2 3M4.9 3L8 8.2L11.1 3")],
    )]),
    ..html::DEFINITION
};
