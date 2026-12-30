//! JSON with comments.

use std::path::Path;

use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::{Drawing, GOLD, Paint};
use crate::lex::json;
use crate::lex::words::OF_DATA;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "jsonc",
    name: "JSON with Comments",
    german: "JSON mit Kommentaren",
    files: &[
        ".babelrc",
        ".babelrc.json",
        ".devcontainer.json",
        ".eslintrc",
        ".eslintrc.json",
        ".swcrc",
        "devcontainer.json",
        "language-configuration.json",
        "tslint.json",
    ],
    also: Some(is_with_comments),
    extensions: &["jsonc"],
    comments: CommentMarks::SLASHES,
    quotes: &['"'],
    level: Usual::Spaces(2),
    lexer: Lexer::Own(json::lex),
    words: &[&OF_DATA],
    in_names: b"-",
    outline: Style::Keys,
    icon: Drawing::Parts(&[(
        GOLD,
        &[(
            Paint::Line(1.4),
            "M6.2 2.6C4.6 2.6 4.2 3.4 4.2 4.6V6C4.2 7 3.7 7.7 2.6 8C3.7 8.3 4.2 9 4.2 10V11.4\
                 C4.2 12.6 4.6 13.4 6.2 13.4M9.8 2.6C11.4 2.6 11.8 3.4 11.8 4.6V6C11.8 7 12.3 7.7 \
                 13.4 8C12.3 8.3 11.8 9 11.8 10V11.4C11.8 12.6 11.4 13.4 9.8 13.4",
        )],
    )]),
    ..Definition::NEW
};

/// Whether `path` is one of the settings that are written in it although they
/// end in `.json`: `tsconfig.json` and `jsconfig.json` with their variants
/// such as `tsconfig.base.json`, and the files of VS Code. `name` is its name
/// in small letters.
fn is_with_comments(path: &Path, name: &str) -> bool {
    let is_config = || name.starts_with("tsconfig") || name.starts_with("jsconfig");
    let folder = || path.parent().and_then(Path::file_name);
    let is_of_vscode = || folder().is_some_and(|name| name.eq_ignore_ascii_case(".vscode"));
    name.ends_with(".json") && (is_config() || is_of_vscode())
}
