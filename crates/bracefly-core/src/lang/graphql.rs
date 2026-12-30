//! GraphQL.

use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::Drawing;
use crate::lex::code::{ANNOTATIONS, Capitals, Grammar, Keys, PLAIN, Quotes};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "graphql",
    name: "GraphQL",
    extensions: &["graphql", "gql", "graphqls"],
    comments: CommentMarks::HASH,
    quotes: &['"'],
    long_strings: true,
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    icon: Drawing::Badge("GQ", [0xB8_1E_84, 0xF6_86_CC]),
    type_words: &[
        "fragment",
        "input",
        "mutation",
        "query",
        "scalar",
        "subscription",
    ],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "Boolean Float ID Int String directive enum extend false fragment implements input \
         interface mutation null on query repeatable scalar schema subscription true type \
         union"
    ),
    types: words!("Boolean Float ID Int String"),
    capitals: Capitals::Types,
    comments: &["#"],
    block: None,
    strings: &[Quotes::THREE_DOUBLE, Quotes::DOUBLE],
    signs: b"$",
    keys: Keys::With(b':'),
    has: ANNOTATIONS,
    ..PLAIN
};
