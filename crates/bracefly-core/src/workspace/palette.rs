//! What the box at the top lists of commands and languages. Every typed word
//! must occur in a command's name as a substring or at the starts of its words,
//! in the interface language or in English; the names are German when the
//! system's language is German, with ss in Switzerland and Liechtenstein. The
//! ten commands run last from the box of any window come first, the latest
//! first, then the others by name; the session keeps them.
//!
//! Change Language of File lists the languages in the same way, and the
//! commands for the encoding, the line ending and the indentation of a file
//! list those.

use std::borrow::Cow;

use super::Workspace;
use super::chooser::Kind;
use super::lower::Lower;
use crate::commands::PALETTE;
use crate::file::Lock;
use crate::frame::Viewport;
use crate::indentation::Level;
use crate::lang;
use crate::ui::{Command, Event, Language, Platform};
use crate::view::TextView;

/// The lower-case words of `name`, split at everything that is not a letter
/// or a digit.
pub(super) fn words(name: &str) -> Vec<Vec<char>> {
    name.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase().chars().collect())
        .collect()
}

/// Whether `typed` can be cut into pieces that begin words of `words`, in
/// their order, such as "dl" for "Delete Line".
pub(super) fn word_starts(words: &[Vec<char>], typed: &[char]) -> bool {
    if typed.is_empty() {
        return true;
    }
    words.iter().enumerate().any(|(index, word)| {
        let common = word
            .iter()
            .zip(typed)
            .take_while(|(left, right)| left == right)
            .count();
        (1..=common)
            .rev()
            .any(|length| word_starts(&words[index + 1..], &typed[length..]))
    })
}

/// Whether every word of `query`, in lower case, occurs in `name` as a
/// substring or at the starts of its words.
pub(super) fn matches(name: &str, query: &[String]) -> bool {
    let lower = name.to_lowercase();
    let name_words = words(name);
    query.iter().all(|typed| {
        lower.contains(typed.as_str()) || {
            let typed: Vec<char> = typed.chars().collect();
            word_starts(&name_words, &typed)
        }
    })
}

/// The words of what is typed, in lower case.
fn typed_words(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(str::to_lowercase).collect()
}

/// What `name` is sorted by: an umlaut stands with its letter, as in a
/// German dictionary.
fn sorting(name: &str) -> String {
    let name = name.to_lowercase();
    name.replace('ä', "a").replace('ö', "o").replace('ü', "u")
}

/// The commands that `typed` finds among those that the window `offers`, as
/// indices into [`PALETTE`]: those in `recent` first, in its order, then the
/// others by their names in `language`.
pub(super) fn commands(
    typed: &str,
    recent: &[Command],
    language: Language,
    offers: impl Fn(Command) -> bool,
) -> Vec<usize> {
    let query = typed_words(typed);
    let mut found: Vec<usize> = (0..PALETTE.len())
        .filter(|&index| {
            let entry = &PALETTE[index];
            offers(entry.command)
                && (matches(&entry.name(language), &query) || matches(entry.english, &query))
        })
        .collect();
    found.sort_by_cached_key(|&index| sorting(&PALETTE[index].name(language)));
    for command in recent.iter().rev() {
        let is_it = |index: &usize| PALETTE[*index].command == *command;
        if let Some(place) = found.iter().position(is_it) {
            found[..=place].rotate_right(1);
        }
    }
    found
}

/// The entries of `list` that `typed` finds, as indices, in its order: by
/// the names that `name` gives them in `language` or in English.
pub(super) fn named<T: Copy>(
    list: &[T],
    name: impl Fn(T, Language) -> Cow<'static, str>,
    typed: &str,
    language: Language,
) -> Vec<usize> {
    let query = typed_words(typed);
    (0..list.len())
        .filter(|&index| {
            matches(&name(list[index], language), &query)
                || matches(&name(list[index], Language::English), &query)
        })
        .collect()
}

impl Workspace {
    /// Change Language of File: opens the box with the languages for the active
    /// file.
    pub(super) fn open_languages(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let language = self.active_text().map(|tab| tab.doc().view.language());
        language.is_some_and(|own| self.open_chooser(Kind::Languages(own), viewport, platform))
    }

    /// Change Encoding of File: opens the box with the encodings for the active
    /// file, unless the file cannot be written.
    pub(super) fn open_encodings(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let encoding = self.active_text().map(|tab| tab.doc().view.encoding);
        encoding.is_some_and(|own| {
            self.refuses_changes() || self.open_chooser(Kind::Encodings(own), viewport, platform)
        })
    }

    /// Change Line Ending of File: opens the box with the line endings for the
    /// active file, unless its text cannot be changed.
    pub(super) fn open_line_endings(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let own = self.active_text().map(|tab| {
            let view = &tab.doc().view;
            let mixed = view.endings().mixed();
            Kind::LineEndings {
                own: view.line_ending,
                mixed,
            }
        });
        own.is_some_and(|kind| {
            self.refuses_changes() || self.open_chooser(kind, viewport, platform)
        })
    }

    /// Change Indentation of File: opens the box with the levels of indentation
    /// for the active file.
    pub(super) fn open_indentations(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let own = self.active_text().map(|tab| {
            let view = &tab.doc().view;
            Kind::Indentations {
                own: view.own_level(),
                current: view.indentation().level(),
                language: view.language(),
            }
        });
        own.is_some_and(|kind| self.open_chooser(kind, viewport, platform))
    }

    /// Gives the active file the language `language`, chosen by hand.
    pub(super) fn set_language(&self, language: lang::Language, viewport: &Viewport) {
        self.change_look(viewport, |view| view.choose_language(language));
    }

    /// Indents the active file with `level` from now on, as the user chose it.
    pub(super) fn set_level(&self, level: Level, viewport: &Viewport) {
        self.change_look(viewport, |view| view.choose_level(level));
    }

    /// Runs `change` on the text of the active tab, whose rows it can break
    /// elsewhere.
    fn change_look(&self, viewport: &Viewport, change: impl FnOnce(&mut TextView)) {
        let text = self.text_area(viewport).zip(self.tabs.active());
        if let Some(((_, text), tab)) = text {
            tab.doc_mut().view_of(tab.id).rewrap(&text, change);
        }
    }

    /// Whether the palette lists `command` now: those of a search only while the
    /// one that has the keys, or would get them, takes them, and those of a
    /// folder, an entry or a text only where there is one for them.
    pub(super) fn offers(&self, command: Command) -> bool {
        let bar = self.tabs.active().and_then(|tab| tab.bar.as_ref());
        let in_panel = self.is_in(Lower::Search);
        match command {
            Command::NewFolder | Command::CloseFolder => self.tree.is_some(),
            Command::CheckForUpdates => self.editor.borrow().has_updates(),
            Command::InstallUpdate => self.editor.borrow().has_ready_update(),
            Command::Rename | Command::MoveToTrash => self.has_entry(),
            Command::SaveAs => {
                let lock = self.active_text().map(|tab| tab.doc().locked());
                lock.is_some_and(|lock| lock != Some(Lock::Own))
            }
            Command::ToggleMatchCase | Command::ToggleWholeWords | Command::ToggleRegex => {
                in_panel || bar.is_some()
            }
            Command::ToggleInSelection => !in_panel && bar.is_some(),
            Command::ReplaceMatch
            | Command::ReplaceAll
            | Command::ExcludeMatch
            | Command::TogglePreserveCase => {
                if in_panel {
                    self.panel.replacing
                } else {
                    bar.is_some_and(|bar| bar.replacing)
                }
            }
            _ => true,
        }
    }

    /// Runs `command`, chosen by its name, as from its shortcut; it comes
    /// first the next time the box lists it.
    pub(super) fn run_by_name(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        self.editor.borrow_mut().note_command(command);
        // Chosen by its name, Replace opens its row; only its key in the row
        // switches In Selection.
        if command == Command::Replace {
            self.leave_search();
        }
        self.handle_above(&Event::Command(command), viewport, platform);
    }
}
