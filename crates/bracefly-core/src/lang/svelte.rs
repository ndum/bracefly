//! The components of Svelte: a page whose script and style sheet can be in other
//! languages, with code in braces between its tags.

use super::definition::{Definition, Lexer};
use super::html;
use crate::icons::Drawing;
use crate::lex::html::{Dialect, lex};

pub(super) const DEFINITION: Definition = Definition {
    id: "svelte",
    name: "Svelte",
    extensions: &["svelte"],
    lexer: Lexer::Own(|text, base, state, tokens| lex(text, base, state, tokens, Dialect::Svelte)),
    icon: Drawing::Badge("SV", [0xC2_3C_12, 0xFF_9A_78]),
    ..html::DEFINITION
};
