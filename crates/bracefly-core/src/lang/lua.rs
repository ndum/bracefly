//! Lua.

use super::blocks::{BEHIND_BRACKETS, Blocks, Line};
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ASSIGNED, BARE_CALLS, Capitals, FIELDS, Grammar, Keys, LONG_BRACKETS, PLAIN, Quotes,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "lua",
    name: "Lua",
    extensions: &["lua", "rockspec"],
    programs: &["lua", "luajit"],
    comments: CommentMarks {
        line: Some("--"),
        block: Some(("--[[", "]]")),
    },
    quotes: &['"', '\''],
    blocks: Blocks {
        words: &["then", "do", "else", "repeat"],
        opens: ends_with_function,
        ends: &["end", "else", "elseif", "until"],
        behind: BEHIND_BRACKETS,
        in_brackets: true,
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["lua {file}"]).only(&["lua"]),
    icon: Drawing::Badge("LU", [0x30_4E_AE, 0x96_AE_F6]),
    shape: Shape {
        library: &[include_str!("../names/library/lua.txt")],
        ..Shape::LOOSE
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "and break do else elseif end false for function goto if in local nil not or repeat \
         return then true until while"
    ),
    capitals: Capitals::Types,
    comments: &["--"],
    block: None,
    strings: &[Quotes::DOUBLE, Quotes::SINGLE],
    definers: words!("function"),
    keys: Keys::InBraces(b'='),
    has: FIELDS | ASSIGNED | LONG_BRACKETS | BARE_CALLS,
    ..PLAIN
};

/// Whether `line` ends with the parameters of a function.
fn ends_with_function(line: &Line) -> bool {
    const FUNCTION: &str = "function";
    let mut places = line.code.rmatch_indices(FUNCTION);
    let place = places.find(|(at, _)| line.has_keyword_at(*at, FUNCTION));
    place.is_some_and(|(at, _)| {
        let is_name = |character: char| {
            character.is_alphanumeric() || matches!(character, '_' | '.' | ':' | ' ')
        };
        let parameters = line.code[at + FUNCTION.len()..].trim_start_matches(is_name);
        let inside = parameters.strip_prefix('(');
        // The first bracket that closes is the last character.
        inside.is_some_and(|inside| inside.find(')') == Some(inside.len().wrapping_sub(1)))
    })
}
