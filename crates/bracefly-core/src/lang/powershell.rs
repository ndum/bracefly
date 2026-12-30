//! PowerShell.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::{BLUE, Drawing, PROMPT};
use crate::lex::code::{
    ANY_CASE, CALLED_ATTRIBUTES, DASH_WORDS, Escape, FIELDS, Grammar, Inside, Keys, NO_CONSTANTS,
    PLAIN, Quotes,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "powershell",
    name: "PowerShell",
    extensions: &["ps1", "psm1", "psd1"],
    programs: &["pwsh", "powershell"],
    fences: &["pwsh"],
    comments: CommentMarks {
        line: Some("#"),
        block: Some(("<#", "#>")),
    },
    quotes: &['"', '\''],
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["{powershell} -NoLogo -File {file}"]).only(&["ps1"]),
    icon: Drawing::Parts(&[(BLUE, PROMPT)]),
    shape: Shape {
        own: &["$this"],
        library: &[include_str!("../names/library/powershell.txt")],
        ..Shape::LOOSE
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "begin break catch class continue do dynamicparam else elseif end enum exit filter \
         finally for foreach function if in param process return switch throw trap try until \
         using while workflow"
    ),
    contextual: words!("configuration data default define from hidden static"),
    comments: &["#"],
    block: Some(("<#", "#>")),
    strings: &[
        Quotes::new("\"", "\"@")
            .after(&["@"])
            .escaped(Escape::Backquote)
            .holding(Inside::PowerShell)
            .at_ends(),
        Quotes::new("'", "'@")
            .after(&["@"])
            .escaped(Escape::None)
            .at_ends(),
        Quotes::DOUBLE
            .escaped(Escape::Backquote)
            .holding(Inside::PowerShell)
            .over_lines(),
        Quotes::SINGLE.escaped(Escape::Doubled).over_lines(),
    ],
    in_names: b"-",
    signs: b"$@",
    fixed: words!("false null true"),
    definers: words!("filter function workflow"),
    keys: Keys::InBraces(b'='),
    has: ANY_CASE | NO_CONSTANTS | FIELDS | CALLED_ATTRIBUTES | DASH_WORDS,
    ..PLAIN
};
