//! How the names of files are spelled. macOS takes a letter with an accent for the same as
//! the letter and the accent one after the other, and most programs there, among them the
//! Finder, write names in the second way. What somebody types, what a `.gitignore` holds
//! and what Git says has them in one piece. So a name is composed before it is held against
//! such a text. A path stays as the disk has it, because compilers and debuggers compare it
//! sign by sign.

use std::borrow::Cow;
use std::sync::OnceLock;

/// What composes a text, where the system has names with their accents apart.
static COMPOSE: OnceLock<fn(&str) -> String> = OnceLock::new();

/// From now on `compose` puts the letters of a name and their accents into one piece, as the
/// normal form C of Unicode has them.
pub fn compose_with(compose: fn(&str) -> String) {
    // Whoever comes second brings the same.
    let _ = COMPOSE.set(compose);
}

fn composer() -> Option<fn(&str) -> String> {
    #[cfg(test)]
    if cfg!(target_os = "macos") {
        return Some(crate::testing::composed);
    }
    COMPOSE.get().copied()
}

/// `name`, that of a file or a path, with its letters and their accents in one piece.
pub(crate) fn composed(name: &str) -> Cow<'_, str> {
    // Before the first accent that stands for itself nothing can be put together.
    let is_whole = || name.chars().all(|sign| sign < '\u{300}');
    match composer() {
        Some(compose) if !is_whole() => compose(name).into(),
        _ => name.into(),
    }
}

/// Whether both are the same name, however their accents are spelled.
pub(crate) fn is_same(one: &str, other: &str) -> bool {
    one == other || composed(one) == composed(other)
}

#[cfg(test)]
mod tests {
    use super::{composed, is_same};

    #[test]
    fn a_name_is_the_same_with_its_accents_apart_where_the_system_says_so() {
        for (one, apart) in [("größe.txt", "gro\u{308}ße.txt"), ("Übung", "U\u{308}bung")] {
            assert_eq!(composed(one), one);
            assert_eq!(composed(apart) == one, cfg!(target_os = "macos"), "{one}");
            assert_eq!(is_same(apart, one), cfg!(target_os = "macos"), "{one}");
            assert!(is_same(apart, apart) && !is_same(apart, "grosse.txt"));
        }
        assert!(!is_same("a", "A"));
    }
}
