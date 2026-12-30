//! Shell scripts of sh, bash, zsh and ksh.

use super::blocks::Blocks;
use super::definition::{CommentMarks, Definition, Lexer, Run};
use crate::icons::{Drawing, GREEN, PROMPT};
use crate::lex::shell;
use crate::names::Shape;

pub(super) const DEFINITION: Definition = Definition {
    id: "shell",
    name: "Shell Script",
    german: "Shell-Skript",
    files: &[
        ".bashrc",
        ".bash_aliases",
        ".bash_profile",
        ".profile",
        ".zlogin",
        ".zprofile",
        ".zshenv",
        ".zshrc",
        "pkgbuild",
    ],
    extensions: &["sh", "bash", "zsh", "ksh"],
    programs: &["sh", "bash", "zsh", "ksh", "dash", "ash"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\'', '`'],
    blocks: Blocks {
        words: &["then", "do", "else", "{"],
        ends: &["fi", "done", "esac", "else"],
        splits_braces: false,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(shell::lex),
    words: &[&shell::KEYWORDS],
    in_names: b"-",
    run: Run::by(&["{shell} {file}"]),
    icon: Drawing::Parts(&[(GREEN, PROMPT)]),
    shape: Shape {
        library: &[include_str!("../names/library/shell.txt")],
        ..Shape::NONE
    },
    ..Definition::NEW
};
