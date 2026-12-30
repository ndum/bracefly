//! PHP between its tags, and HTML around them.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::php;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "php",
    name: "PHP",
    extensions: &["php", "phtml"],
    programs: &["php"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Own(php::lex),
    words: &[&php::GRAMMAR.keywords],
    run: Run::by(&["php {file}"]).only(&["php"]),
    icon: Drawing::Badge("PH", [0x56_56_A8, 0xAE_AE_F0]),
    shape: Shape {
        own: &["$this", "self", "static"],
        assigns: true,
        library: &[include_str!("../names/library/php.txt")],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};
