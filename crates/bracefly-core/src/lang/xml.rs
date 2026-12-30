//! XML and the many formats that are written in it.

use super::blocks::{Blocks, Tags};
use super::definition::{CommentMarks, Definition, Lexer};
use crate::icons::{Drawing, GREEN, Paint};
use crate::lex::html;
use crate::outline::Style;

pub(super) const DEFINITION: Definition = Definition {
    id: "xml",
    name: "XML",
    extensions: &[
        "xml", "atom", "config", "csproj", "fsproj", "gpx", "kml", "nuspec", "plist", "props",
        "resx", "rss", "svg", "targets", "vbproj", "wsdl", "xaml", "xsd", "xsl", "xslt",
    ],
    first_lines: &["<?xml"],
    comments: CommentMarks::TAGS,
    quotes: &['"', '\''],
    blocks: Blocks {
        tags: Tags::Xml,
        ..Blocks::NONE
    },
    lexer: Lexer::Own(|text, base, state, tokens| {
        html::lex(text, base, state, tokens, html::Dialect::Xml);
    }),
    in_names: b"-:",
    outline: Style::None,
    icon: Drawing::Parts(&[(
        GREEN,
        &[(
            Paint::Line(1.4),
            "M5.2 4.6L1.8 8L5.2 11.4M10.8 4.6L14.2 8L10.8 11.4",
        )],
    )]),
    ..Definition::NEW
};
