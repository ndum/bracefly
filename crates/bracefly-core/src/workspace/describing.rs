//! What the parts of the window are called for those who cannot see it. Most have a word
//! of their own on them. The others are icons and signs, and what shows by its colour
//! alone is said in words here as well.

use super::Workspace;
use crate::commands;
use crate::git::status::Kind;
use crate::ui::{Command, Language};

/// The name of `command` without the dots that a menu has behind it.
pub(super) fn name_of(command: Command, language: Language) -> String {
    let name = commands::name(command, language).unwrap_or_default();
    name.trim_end_matches(['\u{2026}', ' ']).to_owned()
}

/// What became of a file since the last commit, which its colour shows.
pub(super) fn state_of(kind: Kind, language: Language) -> String {
    let (english, german) = match kind {
        Kind::Conflicted => ("in conflict", "mit Konflikten"),
        Kind::Modified => ("modified", "geändert"),
        Kind::New => ("new", "neu"),
        Kind::Deleted => ("deleted", "gelöscht"),
        Kind::Renamed => ("renamed", "umbenannt"),
    };
    language.pick(english, german).into_owned()
}

/// `words` one after the other, without those that say nothing.
pub(super) fn joined<const COUNT: usize>(words: [&str; COUNT]) -> String {
    let words = words.into_iter().filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(", ")
}

/// `text`, or a word where nothing stands.
pub(super) fn or_empty(text: &str, language: Language) -> String {
    let text = text.trim();
    if text.is_empty() {
        language.pick("empty line", "leere Zeile").into_owned()
    } else {
        text.to_owned()
    }
}

impl Workspace {
    /// Whether the values of a program that stopped stand behind the lines of a text.
    #[cfg(test)]
    pub(super) fn sides_with_values(&mut self) -> bool {
        let sides = [super::sides::Side::Left, super::sides::Side::Right];
        sides.into_iter().any(|side| self.beside(side).is_some())
    }

    /// One of two words in the language of the interface.
    pub(super) fn word(&self, english: &str, german: &str) -> String {
        self.language.pick(english, german).into_owned()
    }

    /// The name of `command`, as [`name_of`].
    pub(super) fn name_of(&self, command: Command) -> String {
        name_of(command, self.language)
    }
}
