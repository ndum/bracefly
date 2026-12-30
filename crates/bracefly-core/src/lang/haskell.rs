//! Haskell.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run, Usual};
use crate::icons::Drawing;
use crate::lex::code::{
    BARE_CALLS, CAPITAL_TYPES, Capitals, Grammar, NESTED_COMMENTS, NO_CONSTANTS, PLAIN, Quotes,
    SIGNATURES,
};
use crate::lex::words::words;

pub(super) const DEFINITION: Definition = Definition {
    id: "haskell",
    name: "Haskell",
    extensions: &["hs", "lhs"],
    programs: &["runhaskell"],
    fences: &["hs"],
    comments: CommentMarks {
        line: Some("--"),
        block: Some(("{-", "-}")),
    },
    quotes: &['"'],
    level: Usual::OnlySpaces(4),
    blocks: Blocks {
        signs: &["=", "->"],
        words: &["do", "of", "let", "where"],
        ..Blocks::NONE
    },
    lexer: Lexer::Shared(&GRAMMAR),
    run: Run::by(&["runhaskell {file}"]).only(&["hs"]),
    icon: Drawing::Badge("HS", [0x5E_4C_8A, 0xB6_A2_E4]),
    type_words: &["data", "instance", "newtype"],
    ..Definition::NEW
};

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "case class data default deriving do else family forall foreign if import in infix \
         infixl infixr instance let mdo module newtype of pattern proc qualified rec then \
         type where"
    ),
    contextual: words!("as hiding"),
    capitals: Capitals::Types,
    comments: &["--"],
    block: Some(("{-", "-}")),
    strings: &[Quotes::DOUBLE, Quotes::CHARACTER],
    in_names: b"'",
    paths: words!("import module"),
    has: CAPITAL_TYPES | NESTED_COMMENTS | SIGNATURES | NO_CONSTANTS | BARE_CALLS,
    ..PLAIN
};
