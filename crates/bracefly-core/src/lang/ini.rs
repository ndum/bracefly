//! INI files and the settings, properties and lists that look like them.

use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, GREY, KNOBS, PICTURE};
use crate::lex::ini;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "ini",
    name: "INI",
    files: &[
        ".editorconfig",
        ".env",
        ".gitattributes",
        ".gitconfig",
        ".gitignore",
        ".gitmodules",
        ".dockerignore",
        ".eslintignore",
        ".npmignore",
        ".npmrc",
        ".prettierignore",
    ],
    stems: &[".env."],
    extensions: &[
        "ini",
        "cfg",
        "conf",
        "properties",
        "env",
        "desktop",
        "service",
        "socket",
        "timer",
    ],
    comments: CommentMarks::HASH,
    quotes: &['"'],
    lexer: Lexer::Own(ini::lex),
    in_names: b"-",
    outline: Style::Tables,
    icon: Drawing::Parts(&[(GREY, &[(PICTURE, KNOBS)])]),
    ..Definition::NEW
};
