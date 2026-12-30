//! Patches.

use super::definition::{Definition, Lexer};
use crate::icons::{Drawing, GREEN, PICTURE, RED};
use crate::lex::diff;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "diff",
    name: "Diff",
    extensions: &["diff", "patch"],
    first_lines: &["diff --git "],
    is_prose: false,
    lexer: Lexer::Own(diff::lex),
    outline: Style::Files,
    icon: Drawing::Parts(&[
        (GREEN, &[(PICTURE, "M8 2.4V8.4M5 5.4H11")]),
        (RED, &[(PICTURE, "M5 12.4H11")]),
    ]),
    ..Definition::NEW
};
