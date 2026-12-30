//! C#.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::Drawing;
use crate::lex::code::{
    ATTRIBUTES, Capitals, DIRECTIVES, Escape, FIELDS, Grammar, Inside, PLAIN, Quotes, TYPED,
};
use crate::lex::words::words;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "csharp",
    name: "C#",
    extensions: &["cs", "csx"],
    fences: &["c#"],
    comments: CommentMarks::SLASHES,
    quotes: &['"', '\''],
    long_strings: true,
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["dotnet run {file}"]).only(&["cs"]),
    icon: Drawing::Badge("C#", [0x75_40_AC, 0xC3_A0_F2]),
    shape: Shape {
        library: &[include_str!("../names/library/csharp.txt")],
        ..Shape::TYPE_FIRST
    },
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "abstract as ascending async await base bool break byte case catch char checked class \
         const continue decimal default delegate descending do double else enum event explicit \
         extern false finally fixed float for foreach goto if implicit in int interface \
         internal is lock long nameof namespace new null object operator out override params \
         private protected public readonly ref return sbyte sealed short sizeof stackalloc \
         static string struct switch this throw true try typeof uint ulong unchecked unsafe \
         ushort using var virtual void volatile while"
    ),
    contextual: words!(
        "add alias and by dynamic equals extension file from get global group init into join \
         let nint not notnull nuint on or orderby partial record remove required scoped select \
         set unmanaged when where with yield"
    ),
    types: words!(
        "bool byte char decimal double dynamic float int long nint nuint object sbyte \
         short string uint ulong ushort"
    ),
    before_types: words!("as is new"),
    capitals: Capitals::LikeCSharp,
    strings: &[
        Quotes::THREE_DOUBLE
            .after(&["$$"])
            .escaped(Escape::None)
            .holding(Inside::Braces(2)),
        Quotes::THREE_DOUBLE
            .after(&["$"])
            .escaped(Escape::None)
            .holding(Inside::Braces(1)),
        Quotes::THREE_DOUBLE.escaped(Escape::None),
        Quotes::DOUBLE
            .after(&["$@", "@$"])
            .escaped(Escape::Doubled)
            .holding(Inside::Braces(1))
            .over_lines(),
        Quotes::DOUBLE
            .after(&["@"])
            .escaped(Escape::Doubled)
            .over_lines(),
        Quotes::DOUBLE.after(&["$"]).holding(Inside::Braces(1)),
        Quotes::DOUBLE,
        Quotes::SINGLE,
    ],
    paths: words!("namespace using"),
    has: TYPED | FIELDS | DIRECTIVES | ATTRIBUTES,
    ..PLAIN
};
