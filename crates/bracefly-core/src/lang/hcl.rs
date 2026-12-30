//! HCL, the language of Terraform.

use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::Drawing;
use crate::lex::code::{BLOCKS, FIELDS, Grammar, HERE_DOCUMENTS, Inside, Keys, PLAIN, Quotes};
use crate::lex::words::words;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "hcl",
    name: "HCL",
    extensions: &["hcl", "tf", "tfvars", "nomad"],
    fences: &["terraform"],
    comments: CommentMarks {
        line: Some("#"),
        block: Some(("/*", "*/")),
    },
    quotes: &['"'],
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    outline: Style::Blocks,
    icon: Drawing::Badge("TF", [0x68_44_C0, 0xB4_9E_F6]),
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!("else endfor endif false for if in null true"),
    types: words!("any bool list map number object set string tuple"),
    comments: &["#", "//"],
    strings: &[Quotes::DOUBLE.holding(Inside::Hcl)],
    in_names: b"-",
    keys: Keys::With(b'='),
    has: FIELDS | BLOCKS | HERE_DOCUMENTS,
    ..PLAIN
};
