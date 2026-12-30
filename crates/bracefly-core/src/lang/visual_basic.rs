//! Visual Basic, also that of scripts.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ANY_CASE, Escape, FIELDS, Grammar, HASH_NAMES, NO_CONSTANTS, PLAIN, Quotes,
};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "vb",
    name: "Visual Basic",
    extensions: &["vb", "bas", "vbs"],
    fences: &["vbnet", "visualbasic"],
    comments: CommentMarks {
        line: Some("'"),
        block: None,
    },
    quotes: &['"'],
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["cscript //nologo {file}"]).only(&["vbs"]),
    icon: Drawing::Badge("VB", [0x5A_4A_B8, 0xAE_A4_F4]),
    type_words: &["structure"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "addhandler addressof alias and andalso as async await boolean byref byte byval \
         call case catch cbool cbyte cchar cdate cdbl cdec char cint class clng cobj const \
         continue csbyte cshort csng cstr ctype cuint culng cushort date decimal declare \
         default delegate dim directcast do double each else elseif empty end enum erase \
         error event exit false finally for friend function get gettype global gosub goto \
         handles if implements imports in inherits integer interface is isnot let lib like \
         long loop me mod module mustinherit mustoverride mybase myclass namespace \
         narrowing new next not nothing notinheritable notoverridable null object of on \
         operator option optional or orelse overloads overridable overrides paramarray \
         partial preserve private property protected public raiseevent readonly redim rem \
         removehandler resume return sbyte select set shadows shared short single static \
         step stop string structure sub synclock then throw to true try trycast typeof \
         uinteger ulong until ushort using variant wend when while widening with \
         withevents writeonly xor yield"
    ),
    types: words!(
        "boolean byte char date decimal double integer long object sbyte short single \
         string uinteger ulong ushort variant"
    ),
    before_types: words!("as class enum implements inherits interface module new of structure"),
    comments: &["'"],
    block: None,
    strings: &[Quotes::DOUBLE.after(&["", "$"]).escaped(Escape::Doubled)],
    definers: words!("function sub"),
    paths: words!("imports namespace"),
    has: ANY_CASE | FIELDS | HASH_NAMES | NO_CONSTANTS,
    ..PLAIN
};
