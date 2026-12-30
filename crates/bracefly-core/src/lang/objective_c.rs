//! Objective-C, also with C++.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::Drawing;
use crate::lex::code::{
    ARROWS, CAPITAL_TYPES, Capitals, DIRECTIVES, FIELDS, Grammar, METHODS, PLAIN, Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "objective-c",
    name: "Objective-C",
    extensions: &["m", "mm"],
    fences: &["objc", "objectivec"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    lexer: Lexer::Shared(&GRAMMAR),
    icon: Drawing::Badge("OC", [0x36_5C_9C, 0x8E_B2_F0]),
    shape: Shape {
        own: &["self"],
        library: &[include_str!("../names/library/c.txt")],
        ..Shape::TYPE_FIRST
    },
    type_words: &["@implementation", "@interface", "@protocol"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "BOOL Class IMP NO Nil SEL YES _Bool __block __bridge __strong __weak auto bool \
         break case catch char class const constexpr continue copy default delete do \
         double else enum extern false float for getter goto id if in inline instancetype \
         int long namespace new nil nonatomic nonnull nullable nullptr readonly readwrite \
         register restrict return self setter short signed sizeof static strong struct \
         super switch template this throw true try typedef typename typeof union unsigned \
         using virtual void volatile weak while"
    ),
    types: words!(
        "BOOL Class FILE IMP SEL _Bool bool char double float id instancetype int long \
         short signed unsigned va_list"
    ),
    capitals: Capitals::LikeC,
    strings: &[Quotes::DOUBLE.after(&["", "@", "L", "u8"]), Quotes::SINGLE],
    signs: b"@",
    fixed: words!(
        "autoreleasepool available catch class compatibility_alias defs dynamic encode end \
         finally implementation import interface optional package private property \
         protected protocol public required selector synchronized synthesize throw try"
    ),
    has: TYPED | FIELDS | ARROWS | DIRECTIVES | CAPITAL_TYPES | METHODS,
    ..PLAIN
};
