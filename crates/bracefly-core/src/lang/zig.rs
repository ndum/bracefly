//! Zig.

use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    ANNOTATIONS, CAPITAL_TYPES, Capitals, FIELDS, Grammar, PLAIN, Quotes, TEXT_LINES,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "zig",
    name: "Zig",
    extensions: &["zig", "zon"],
    comments: CommentMarks {
        line: Some("//"),
        block: None,
    },
    quotes: &['"', '\''],
    level: Usual::OnlySpaces(4),
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["zig run {file}"]).only(&["zig"]),
    icon: Drawing::Badge("ZG", [0x9A_5E_00, 0xF4_B0_4C]),
    shape: Shape::COLON,
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "addrspace align allowzero and anyerror anyframe anyopaque anytype asm async await \
         bool break c_char c_int c_long c_uint callconv catch comptime comptime_float \
         comptime_int const continue defer else enum errdefer error export extern f128 f16 \
         f32 f64 f80 false fn for i128 i16 i32 i64 i8 if inline isize linksection noalias \
         noinline noreturn nosuspend null opaque or orelse packed pub resume return struct \
         suspend switch test threadlocal true try type u128 u16 u32 u64 u8 undefined union \
         unreachable usingnamespace usize var void volatile while"
    ),
    types: words!(
        "anyerror anyframe anyopaque anytype bool c_char c_int c_long c_uint \
         comptime_float comptime_int f128 f16 f32 f64 f80 i128 i16 i32 i64 i8 isize \
         type u128 u16 u32 u64 u8 usize"
    ),
    capitals: Capitals::Types,
    block: None,
    strings: &[Quotes::DOUBLE, Quotes::SINGLE],
    definers: words!("fn"),
    has: FIELDS | CAPITAL_TYPES | ANNOTATIONS | TEXT_LINES,
    ..PLAIN
};
