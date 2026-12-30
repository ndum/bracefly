//! Protocol Buffers.

use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::Drawing;
use crate::lex::code::{CAPITAL_TYPES, Capitals, Grammar, PLAIN, Quotes};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "protobuf",
    name: "Protocol Buffers",
    extensions: &["proto"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    icon: Drawing::Badge("PB", [0x2C_74_56, 0x7E_CC_A8]),
    type_words: &["message", "service"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "bool bytes double edition enum extend extensions false fixed32 fixed64 float \
         group import inf int32 int64 map max message nan oneof option optional package \
         public repeated required reserved returns rpc service sfixed32 sfixed64 sint32 \
         sint64 stream string syntax to true uint32 uint64 weak"
    ),
    types: words!(
        "bool bytes double fixed32 fixed64 float int32 int64 sfixed32 sfixed64 sint32 \
         sint64 string uint32 uint64"
    ),
    capitals: Capitals::Types,
    strings: &[Quotes::DOUBLE, Quotes::SINGLE],
    definers: words!("rpc"),
    paths: words!("package"),
    has: CAPITAL_TYPES,
    ..PLAIN
};
