//! Makefiles.

use super::blocks::{Blocks, Line};
use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::Drawing;
use crate::lex::make;
use crate::theme::TokenKind;

pub(super) const DEFINITION: Definition = Definition {
    id: "makefile",
    name: "Makefile",
    files: &["makefile", "gnumakefile"],
    stems: &["makefile."],
    extensions: &["mk", "mak", "make"],
    programs: &["make"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    level: Usual::OnlyTab,
    blocks: Blocks {
        opens: is_rule,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(make::lex),
    words: &[&make::DIRECTIVES, &make::FUNCTIONS],
    in_names: b"-",
    icon: Drawing::Badge("MK", [0x78_5A_2C, 0xDA_BA_88]),
    ..Definition::NEW
};

/// Whether `line` is a rule, whose recipe comes next, and sets no variable.
fn is_rule(line: &Line) -> bool {
    let mut signs = line.code.match_indices('=');
    line.kind_at(line.first_after(0)) == TokenKind::Function
        && !signs.any(|(at, _)| line.kind_at(at) == TokenKind::Text)
}
