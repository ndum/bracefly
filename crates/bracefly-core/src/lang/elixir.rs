//! Elixir.

use super::blocks::{BEHIND_BRACKETS, Blocks};
use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, BARE_CALLS, CAPITAL_TYPES, Capitals, FIELDS, Grammar, Inside, Keys, PLAIN, Quotes,
    SIGILS, SYMBOLS,
};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "elixir",
    name: "Elixir",
    extensions: &["ex", "exs"],
    programs: &["elixir"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    long_strings: true,
    level: Usual::Spaces(2),
    blocks: Blocks {
        signs: &["->"],
        words: &["after", "catch", "do", "else", "rescue"],
        ends: &["end", "after", "catch", "else", "rescue"],
        behind: BEHIND_BRACKETS,
        in_brackets: true,
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["elixir {file}"]),
    icon: Drawing::Badge("EX", [0x6A_48_92, 0xBE_A2_EA]),
    type_words: &["defimpl", "defmodule", "defprotocol"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "after alias and case catch cond def defdelegate defexception defguard defguardp \
         defimpl defmacro defmacrop defmodule defoverridable defp defprotocol defstruct do \
         else end false fn for if import in nil not or quote raise receive require rescue \
         super throw true try unless unquote unquote_splicing use when with"
    ),
    capitals: Capitals::Types,
    comments: &["#"],
    block: None,
    strings: &[
        Quotes::THREE_DOUBLE
            .after(&["", "~s", "~H", "~S"])
            .holding(Inside::Ruby),
        Quotes::THREE_SINGLE
            .after(&["", "~c"])
            .holding(Inside::Ruby),
        Quotes::DOUBLE.holding(Inside::Ruby).over_lines(),
        Quotes::SINGLE.holding(Inside::Ruby),
    ],
    definers: words!("def defdelegate defguard defguardp defmacro defmacrop defp"),
    paths: words!("alias import require use"),
    keys: Keys::With(b':'),
    has: FIELDS | CAPITAL_TYPES | ANNOTATIONS | SYMBOLS | SIGILS | BARE_CALLS,
    ..PLAIN
};
