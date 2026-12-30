//! The files that Docker builds an image from.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{BLUE, Drawing, PICTURE};
use crate::lex::docker;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "dockerfile",
    name: "Dockerfile",
    files: &["dockerfile", "containerfile"],
    stems: &["containerfile.", "dockerfile."],
    extensions: &["dockerfile"],
    fences: &["docker"],
    comments: CommentMarks::HASH,
    quotes: &['"', '\''],
    lexer: Lexer::Own(docker::lex),
    words: &[&docker::INSTRUCTIONS],
    outline: Style::Stages,
    icon: Drawing::Parts(&[(
        BLUE,
        &[(
            PICTURE,
            "B1.8 9 5.4 4.4 .8B8.8 9 5.4 4.4 .8B5.3 2.8 5.4 4.4 .8",
        )],
    )]),
    ..Definition::NEW
};
