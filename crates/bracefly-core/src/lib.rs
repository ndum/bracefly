//! The core of Bracefly.
//!
//! This crate holds everything that needs no system call: the text buffer,
//! editing, commands, search, encodings, settings, EditorConfig, `.gitignore`
//! matching, the lexers and the layout of the window. The platform crates
//! `bracefly-windows` and `bracefly-macos` hand it events and draw the frames
//! it describes as lists of glyphs and rectangles.
//!
//! A window is a [`workspace`], a text in it a [`view`] on a [`Rope`], and a
//! file on disk goes through [`file`]. What the systems have to do for the
//! editor stands in [`ui::Platform`].

// The numbers in the tests are small.
#![cfg_attr(
    test,
    allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )
)]

pub mod access;
mod bindings;
mod chronicle;
pub mod commands;
mod comparing;
mod completing;
pub mod composition;
pub mod debug;
mod described;
mod diff;
mod editorconfig;
pub mod encoding;
pub mod facts;
pub mod file;
pub mod folder_search;
pub mod fonts;
mod formatting;
pub mod frame;
mod fuzzy;
pub mod gesture;
mod git;
mod history;
pub mod icons;
mod ignore;
mod indentation;
mod json;
mod killed;
pub mod lang;
mod leveled;
pub mod lex;
mod markdown;
mod names;
mod near;
mod needs;
mod outline;
pub mod panics;
pub mod pictures;
pub mod png;
pub mod programs;
mod reading;
pub mod regex;
pub mod render;
mod replacements;
pub mod rope;
mod save;
mod scroll;
mod searching;
mod settings;
pub mod spelling;
mod streams;
pub mod system_error;
pub mod terminal;
#[cfg(test)]
mod testing;
pub mod theme;
mod toml;
pub mod ui;
mod unicode;
pub mod updates;
pub mod view;
mod walk;
pub mod watch;
pub mod web;
mod words;
mod work;
pub mod workspace;

pub use rope::{Rope, TextSummary};
pub use work::on_thread;

/// The version of Bracefly, taken from the workspace manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Writes a line on the standard error, for whoever started the editor and for
/// checks. `eprintln!` would end the editor, with all that is not saved, once
/// the program that reads the standard error is gone.
#[macro_export]
macro_rules! report {
    ($($line:tt)*) => {
        $crate::report(::std::format_args!($($line)*))
    };
}

/// Writes `line` for [`report!`].
#[doc(hidden)]
pub fn report(line: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[cfg(test)]
mod tests {
    use super::VERSION;

    #[test]
    fn version_comes_from_the_manifest() {
        let manifest = include_str!("../../../Cargo.toml");
        let own = format!("[workspace.package]\nversion = \"{VERSION}\"\n");
        assert!(manifest.replace("\r\n", "\n").contains(&own), "{VERSION}");
    }
}
