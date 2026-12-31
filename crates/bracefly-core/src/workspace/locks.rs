//! Files that cannot be changed as they are. The text of a file that the system
//! does not let the editor write, or whose bytes would not come back, stays as
//! it is: what would change it brings the bar above it instead, with the reason
//! and what can be done. A file that is not text has a page in the place of one
//! ([`super::unread`]), and nothing works in it. What a file is encoded in and
//! how its lines end change here too, from their lists.

use super::Workspace;
use super::document::Tab;
use crate::encoding::Encoding;
use crate::file::{LineEnding, Lock};
use crate::save::FileStamp;
use crate::system_error::SystemError;
use crate::ui::{Command, Event, Key, Language, Platform};

/// Whether `event` changes the text that gets it.
fn changes_text(event: &Event) -> bool {
    match event {
        Event::Text(text) => text.chars().any(|character| !character.is_control()),
        Event::Key { key, .. } => {
            matches!(key, Key::Backspace | Key::Delete | Key::Enter | Key::Tab)
        }
        Event::Command(Command::Binding(binding)) => binding.changes_text(),
        Event::Command(command) => matches!(
            command,
            Command::Undo
                | Command::Redo
                | Command::Cut
                | Command::Paste
                | Command::DuplicateLine
                | Command::DeleteLine
                | Command::MoveLineUp
                | Command::MoveLineDown
                | Command::IndentLines
                | Command::UnindentLines
                | Command::CommentLine
                | Command::BlockComment
        ),
        _ => false,
    }
}

/// `bytes` in the largest unit that fits, in steps of a thousand as the
/// limits of the editor count, with one decimal.
pub(super) fn size_text(bytes: u64, language: Language) -> String {
    const UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];
    if bytes < 1000 {
        let unit = language.pick("bytes", "Bytes");
        return format!("{bytes} {unit}");
    }
    #[expect(clippy::cast_precision_loss, reason = "it is shown with one decimal")]
    let mut size = bytes as f64 / 1000.0;
    let mut unit = 0;
    // What rounds up to a thousand is one of the next unit.
    while size >= 999.95 && unit + 1 < UNITS.len() {
        size /= 1000.0;
        unit += 1;
    }
    let number = language.decimal(&format!("{size:.1}"));
    format!("{number} {}", UNITS[unit])
}

impl Workspace {
    /// The active tab, when there is a text in it.
    pub(super) fn active_text(&self) -> Option<&Tab> {
        let tab = self.tabs.active()?;
        tab.doc().is_text().then_some(tab)
    }

    /// Whether the active text stays as it is although the user wants to change
    /// it; the bar then tells why.
    pub(super) fn refuses_changes(&self) -> bool {
        self.tabs
            .active()
            .is_some_and(|tab| tab.doc_mut().refuses())
    }

    /// Whether `event` would change the active text although it is locked;
    /// the bar then tells why.
    pub(super) fn refuses(&self, event: &Event) -> bool {
        changes_text(event) && self.refuses_changes()
    }

    /// Remove Protection on the bar: takes the system's mark from the file of
    /// tab `index`, and its changes are saved after the pause. A failure is
    /// told in a box.
    pub(super) fn remove_protection(&self, index: usize, platform: &mut dyn Platform) {
        let mut doc = self.tabs[index].doc_mut();
        let Some(path) = { doc.view.path.clone() }.filter(|path| !self.leads_away(path)) else {
            return;
        };
        if let Err(error) = Lock::remove(&path) {
            drop(doc);
            let failed = self.language.pick(
                "The write protection could not be removed:",
                "Der Schreibschutz konnte nicht aufgehoben werden:",
            );
            let reason = SystemError::from(error).after(&failed, self.language);
            platform.show_error(&format!("{}: {reason}", path.display()));
            return;
        }
        // The editor knows of this change already.
        if let (Some(known), Ok(stamp)) = (&mut doc.stamp, FileStamp::of(&path)) {
            known.protected = stamp.protected;
        }
        doc.relock(Lock::of(&path));
    }

    /// Save as UTF-8 on the bar, which holds every character.
    pub(super) fn save_as_utf8(&self, index: usize, platform: &mut dyn Platform) {
        {
            let mut doc = self.tabs[index].doc_mut();
            doc.view.set_encoding(Encoding::Utf8);
            doc.failure = None;
        }
        self.start_save(index, platform);
    }

    /// Gives the active file the encoding `encoding` for the next save and all
    /// later ones. When it lacks a character of the text, the file keeps its
    /// own, and the bar names the character.
    pub(super) fn set_encoding(&self, encoding: Encoding) {
        let Some(tab) = self.active_text() else {
            return;
        };
        let mut doc = tab.doc_mut();
        if doc.refuses() {
            return;
        }
        match doc.view.choose_encoding(encoding) {
            Ok(()) => {
                doc.edited();
                // The character that the other one lacked was all that kept
                // the text from its file.
                doc.failure
                    .take_if(|failure| matches!(failure, crate::file::WriteError::Lacking(_)));
            }
            Err(lacking) => doc.lacking = Some(lacking),
        }
    }

    /// Gives every line of the active file the line ending `ending`, as one
    /// step of undo.
    pub(super) fn set_line_ending(&self, ending: LineEnding) {
        let Some(tab) = self.active_text() else {
            return;
        };
        let mut doc = tab.doc_mut();
        if doc.refuses() {
            return;
        }
        let before = doc.view.history_state();
        doc.view_of(tab.id).turn_endings(ending);
        if doc.view.history_state() != before {
            doc.edited();
        }
    }
}

#[cfg(test)]
mod tests;
