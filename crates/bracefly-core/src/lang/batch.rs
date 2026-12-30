//! The batch files of Windows.

use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::{BLUE, Drawing, PROMPT};
use crate::lex::batch;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "bat",
    name: "Batch",
    extensions: &["bat", "cmd"],
    fences: &["batch", "dos"],
    comments: CommentMarks {
        line: Some("rem"),
        block: None,
    },
    quotes: &['"'],
    lexer: Lexer::Own(batch::lex),
    words: &[&batch::WORDS, &batch::COMMANDS],
    outline: Style::Code,
    run: Run::by(&["cmd /c {file}"]),
    icon: Drawing::Parts(&[(BLUE, PROMPT)]),
    ..Definition::NEW
};
