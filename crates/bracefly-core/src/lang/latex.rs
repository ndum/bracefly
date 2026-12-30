//! LaTeX.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::Drawing;
use crate::lex::latex;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "latex",
    name: "LaTeX",
    extensions: &["tex", "cls", "ltx", "sty"],
    fences: &["tex"],
    comments: CommentMarks {
        line: Some("%"),
        block: None,
    },
    is_prose: true,
    lexer: Lexer::Own(latex::lex),
    outline: Style::Sections,
    icon: Drawing::Badge("TX", [0x3E_6E_62, 0x8E_C6_B8]),
    ..Definition::NEW
};
