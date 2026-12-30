//! SQL.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, PICTURE, TEAL};
use crate::lex::code::{ANY_CASE, Escape, Grammar, NO_CONSTANTS, PLAIN, Quotes};
use crate::lex::words::words;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "sql",
    name: "SQL",
    extensions: &["sql", "ddl", "dml", "pgsql", "psql"],
    fences: &["mysql", "plsql", "postgres", "postgresql", "sqlite", "tsql"],
    comments: CommentMarks {
        line: Some("--"),
        block: Some(("/*", "*/")),
    },
    quotes: &['"', '\''],
    lexer: Lexer::Shared(&GRAMMAR),
    outline: Style::Creations,
    icon: Drawing::Parts(&[(
        TEAL,
        &[(
            PICTURE,
            "M3 4.2C3 3 5.2 2.2 8 2.2C10.8 2.2 13 3 13 4.2C13 5.4 10.8 6.2 8 6.2C5.2 6.2 3 5.4 \
                 3 4.2ZM3 4.2V11.8C3 13 5.2 13.8 8 13.8C10.8 13.8 13 13 13 11.8V4.2M3 8C3 9.2 5.2 \
                 10 8 10C10.8 10 13 9.2 13 8",
        )],
    )]),
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "add all alter and any as asc auto_increment autoincrement begin between bigint \
         bigserial binary bit blob boolean by bytea call cascade case cast char character \
         check clob clustered collate column commit conflict constraint create cross \
         current_date current_time current_timestamp current_user cursor cycle database \
         date datetime datetime2 decimal declare default delete desc distinct do double \
         drop each else elseif elsif end enum except exec execute exists exit explain \
         false fetch float following for foreign from full function generated go grant \
         group having identity if ilike immutable in index inner inout insert int integer \
         intersect interval into is isnull join json jsonb key language lateral left like \
         limit longtext loop materialized mediumint mediumtext merge minus natural nchar \
         nclob nonclustered not nothing notnull ntext null nulls numeric nvarchar of \
         offset on or order out outer output over partition pls_integer pragma preceding \
         precision primary print procedure raise range real recursive references rename \
         replace return returning returns revoke right rollback row rowid rows rowtype \
         savepoint schema select sequence serial set setof smallint smallserial stable \
         sysdate table tablespace temporary text then time timestamp timestamptz tinyint \
         tinytext to top transaction trigger true truncate try unbounded union unique \
         uniqueidentifier unsigned update use using uuid vacuum values varbinary varchar \
         varchar2 varying view volatile when where while window with without zone"
    ),
    types: words!(
        "bigint bigserial binary bit blob boolean bytea char character clob date \
         datetime datetime2 decimal double float int integer interval json jsonb \
         longtext mediumint mediumtext nchar nclob ntext numeric nvarchar pls_integer \
         precision real rowid serial smallint smallserial text time timestamp \
         timestamptz tinyint tinytext uniqueidentifier uuid varbinary varchar varchar2 \
         varying"
    ),
    comments: &["--"],
    strings: &[
        Quotes::SINGLE
            .after(&["", "n", "e", "b", "x"])
            .escaped(Escape::Doubled)
            .over_lines(),
        Quotes::DOUBLE.escaped(Escape::Doubled).name(),
        Quotes::NAME,
    ],
    signs: b"@:$",
    definers: words!("function procedure trigger"),
    has: ANY_CASE | NO_CONSTANTS,
    ..PLAIN
};
