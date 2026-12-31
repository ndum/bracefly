//! The bar above the text of a file: what is the matter with the file, and what
//! the user can do about it. It tells that another program changed or removed
//! the file, why the last save of it failed, above all a character that its
//! encoding lacks, why the text cannot be changed, why it did not take another
//! encoding, and why it could not be formatted. When all is well with the file,
//! and in a window without one, it tells what is wrong with the settings file.
//! There is one bar at a time. The last four kinds ask for nothing, so they have
//! a cross and close with Escape. In a narrow window the bar takes more rows, so
//! that the buttons leave room for the reason.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::document::Document;
use super::formatting::Unformatted;
use super::outside::Outside;
use super::settings_file::Trouble;
use super::sides::{Island, Side};
use super::{Workspace, label};
use crate::access::{Part, Role};
use crate::encoding::{Encoding, Lacking};
use crate::file::{Lock, WriteError};
use crate::frame::{Chrome, Frame, Quad, Rect, Viewport};
use crate::system_error::SystemError;
use crate::ui::{Language, Platform};

/// The most rows that the message of the bar takes.
const ROWS: usize = 3;

/// What the bar above the text tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    /// Another program changed the file of a tab with unsaved changes.
    Changed,
    /// Another program deleted or moved the file.
    Gone,
    /// The text cannot be changed.
    Locked {
        lock: Lock,
        encoding: Encoding,
        /// Whether it has changes from before, which cannot be saved.
        unsaved: bool,
    },
    /// The last save failed because of the system.
    Failed(SystemError),
    /// The last save broke off in the middle of the file; the text is whole in this one.
    Torn(PathBuf),
    /// The encoding of the file cannot hold the text.
    Lacking(Lacking),
    /// The text did not take the encoding that cannot hold it, and keeps
    /// this one.
    Kept(Lacking, Encoding),
    /// The text could not be formatted.
    Unformatted(Rc<Unformatted>),
    /// Something is wrong with the settings file or with another one that the
    /// editor reads, which has this path.
    Settings(Rc<Trouble>, PathBuf),
}

/// A button of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Retry,
    SaveAs,
    Reload,
    KeepMine,
    SaveAgain,
    RemoveProtection,
    SaveAsUtf8,
    /// Goes to the line that the bar tells of.
    GoToLine,
    OpenSettings,
    /// The cross that closes the bar.
    Close,
}

/// Why a file cannot be written, as the start of a sentence in `language`.
fn lock_text(lock: Lock, encoding: Encoding, language: Language) -> String {
    let (english, german) = match lock {
        Lock::Protected => (
            "The file is write-protected",
            "Die Datei ist schreibgeschützt",
        ),
        Lock::Denied => (
            "No write permission for this file",
            "Keine Schreibberechtigung für diese Datei",
        ),
        // An encoding with one byte for each character has them all, and only a file that is
        // no text cannot be written with it.
        Lock::Lossy if encoding.is_single_byte() => (
            "The file is read-only because it is not a text file",
            "Die Datei ist schreibgeschützt, weil sie keine Textdatei ist",
        ),
        Lock::Lossy if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) => (
            "The file is read-only because it contains invalid UTF-16 that would be lost on \
             saving",
            "Die Datei ist schreibgeschützt, weil sie ungültiges UTF-16 enthält, das beim \
             Speichern verloren ginge",
        ),
        Lock::Lossy => (
            "The file is read-only because it contains invalid UTF-8 that would be lost on saving",
            "Die Datei ist schreibgeschützt, weil sie ungültiges UTF-8 enthält, das beim \
             Speichern verloren ginge",
        ),
        Lock::NotText => (
            "The file is not a text file",
            "Die Datei ist keine Textdatei",
        ),
        Lock::Own => (
            "This document is read-only",
            "Dieses Dokument ist schreibgeschützt",
        ),
        Lock::Unread => ("The file is still loading", "Die Datei wird noch geladen"),
    };
    language.pick(english, german).into_owned()
}

/// Why a write of the file failed, in `language`, for a box.
pub(super) fn reason(error: &WriteError, language: Language) -> String {
    match error {
        WriteError::Lacking(lacking) => format!("{}.", lacking.message(language)),
        WriteError::Locked(lock) => {
            format!("{}.", lock_text(*lock, Encoding::default(), language))
        }
        WriteError::Overtaken => language
            .pick(
                "The file was changed or removed by another program.",
                "Die Datei wurde von einem anderen Programm geändert oder entfernt.",
            )
            .into_owned(),
        WriteError::System(error) => format!("{}.", error.message(language)),
        WriteError::Torn(whole) => torn_text(whole, language),
    }
}

/// What to say of a file that holds a part of its text, which is whole in the one at
/// `whole`.
fn torn_text(whole: &Path, language: Language) -> String {
    let whole = whole.display();
    let english = format!("The file was only partly written. The whole text is in {whole}.");
    let german = format!(
        "Die Datei wurde nur teilweise geschrieben. Der vollständige Text liegt in {whole}."
    );
    language.pick(&english, &german).into_owned()
}

impl Notice {
    /// What there is to tell of `doc`. The changes of another program come
    /// first, because the user must choose between two texts; that the file
    /// is gone comes after a save that failed, which says more.
    pub(super) fn of(doc: &Document) -> Option<Self> {
        if doc.outside == Some(Outside::Changed) {
            return Some(Self::Changed);
        }
        // The page in the place of a text says what there is to say.
        if !doc.is_text() {
            return None;
        }
        let encoding = doc.view.encoding;
        if let Some(lock) = doc.locked().filter(|_| doc.refused) {
            return Some(Self::Locked {
                lock,
                encoding,
                unsaved: doc.view.modified,
            });
        }
        match &doc.failure {
            Some(WriteError::Lacking(lacking)) => return Some(Self::Lacking(*lacking)),
            Some(WriteError::System(error)) => return Some(Self::Failed(error.clone())),
            Some(WriteError::Torn(whole)) => return Some(Self::Torn(whole.clone())),
            // The lock itself says it, once it stands in the way.
            Some(WriteError::Locked(_) | WriteError::Overtaken) | None => {}
        }
        if doc.outside == Some(Outside::Gone) {
            return Some(Self::Gone);
        }
        let kept = doc.lacking.map(|lacking| Self::Kept(lacking, encoding));
        kept.or_else(|| doc.unformatted.clone().map(Self::Unformatted))
    }

    /// What the bar says in `language`.
    fn text(&self, language: Language) -> String {
        let and = |text: String, english: &str, german: &str| {
            format!("{text}{}", language.pick(english, german))
        };
        match self {
            Self::Changed => language
                .pick(
                    "The file was changed by another program.",
                    "Die Datei wurde von einem anderen Programm geändert.",
                )
                .into_owned(),
            Self::Gone => language
                .pick(
                    "The file was deleted or moved by another program.",
                    "Die Datei wurde von einem anderen Programm gelöscht oder verschoben.",
                )
                .into_owned(),
            Self::Locked {
                lock,
                encoding,
                unsaved,
            } => {
                let text = lock_text(*lock, *encoding, language);
                if *unsaved {
                    and(
                        text,
                        ". The changes were not saved.",
                        ". Die Änderungen wurden nicht gespeichert.",
                    )
                } else {
                    and(text, ".", ".")
                }
            }
            Self::Torn(whole) => torn_text(whole, language),
            Self::Failed(error) => {
                let failed = language.pick(
                    "The file could not be saved:",
                    "Die Datei konnte nicht gespeichert werden:",
                );
                error.after(&failed, language)
            }
            Self::Lacking(lacking) => and(
                lacking.message(language),
                ". The file was not saved.",
                ". Die Datei wurde nicht gespeichert.",
            ),
            Self::Kept(lacking, encoding) => {
                let name = encoding.name(language);
                and(
                    lacking.message(language),
                    &format!(". The encoding remains {name}."),
                    &format!(". Die Codierung bleibt {name}."),
                )
            }
            Self::Unformatted(trouble) => trouble.reason.text(&trouble.name, language),
            Self::Settings(trouble, path) => {
                let name = path.file_name().unwrap_or_default();
                trouble.text(&name.to_string_lossy(), language)
            }
        }
    }

    /// The buttons of the bar, from left to right.
    fn buttons(&self) -> &'static [Button] {
        match self {
            Self::Changed => &[Button::Reload, Button::KeepMine],
            Self::Gone => &[Button::SaveAgain],
            Self::Locked {
                lock: Lock::Protected,
                ..
            } => &[Button::RemoveProtection, Button::SaveAs, Button::Close],
            Self::Locked {
                lock: Lock::Own, ..
            } => &[Button::Close],
            // A file that only shows as text is not written, under no name.
            Self::Locked {
                lock: Lock::Lossy,
                encoding,
                ..
            } if encoding.is_single_byte() => &[Button::Close],
            Self::Locked { .. } => &[Button::SaveAs, Button::Close],
            Self::Failed(_) | Self::Torn(_) => &[Button::Retry, Button::SaveAs],
            Self::Lacking(_) => &[Button::SaveAsUtf8],
            Self::Unformatted(trouble) if trouble.line.is_some() => {
                &[Button::GoToLine, Button::Close]
            }
            Self::Settings(trouble, _) if !matches!(**trouble, Trouble::Unread(_)) => {
                &[Button::OpenSettings, Button::Close]
            }
            Self::Kept(..) | Self::Unformatted(_) | Self::Settings(..) => &[Button::Close],
        }
    }
}

impl Button {
    /// The label in `language`.
    fn label(self, language: Language) -> String {
        let (english, german) = match self {
            Self::Retry => ("Retry", "Erneut versuchen"),
            Self::SaveAs => ("Save As…", "Speichern unter …"),
            Self::Reload => ("Reload", "Neu laden"),
            Self::KeepMine => ("Keep My Version", "Eigene Version behalten"),
            Self::SaveAgain => ("Save", "Speichern"),
            Self::RemoveProtection => ("Make Writable", "Schreibschutz aufheben"),
            Self::SaveAsUtf8 => ("Save as UTF-8", "Als UTF-8 speichern"),
            Self::GoToLine => ("Go to Line", "Gehe zu Zeile"),
            Self::OpenSettings => ("Open File", "Datei öffnen"),
            Self::Close => ("\u{D7}", "\u{D7}"),
        };
        language.pick(english, german).into_owned()
    }
}

/// A button in its place on the bar.
struct Placed {
    button: Button,
    label: String,
    left: f32,
    width: f32,
}

/// The bar laid out for the width of a part of the window.
struct Layout {
    /// The message, row by row.
    message: Vec<String>,
    /// The buttons in their order, up to the right end of the last row.
    buttons: Vec<Placed>,
    /// Where the last row starts below the top of the bar. The message ends
    /// there when it leaves the buttons enough room, and above it otherwise.
    last: f32,
}

impl Layout {
    /// Lays out what `notice` says in `language`.
    fn new(notice: &Notice, language: Language, viewport: &Viewport) -> Self {
        let cell = viewport.interface.cell_width;
        let width = viewport.area().width - 2.0 * viewport.chrome.inset;
        let mut right = width + viewport.chrome.inset;
        let from_the_right = notice.buttons().iter().rev();
        let mut buttons: Vec<Placed> = from_the_right
            .map(|&button| {
                let label = button.label(language);
                let width = (label::width(&viewport.interface, &label) + 2.0) * cell;
                let left = (right - cell - width).round();
                right = left;
                Placed {
                    button,
                    label,
                    left,
                    width,
                }
            })
            .collect();
        buttons.reverse();
        // The cells of a row that ends at `end`, with one free on each side.
        let room = |end: f32| (end / cell - 2.0).max(0.0);
        let text = notice.text(language);
        let message: Vec<String> = label::in_rows(&viewport.interface, &text, room(width), ROWS)
            .into_iter()
            .map(Cow::into_owned)
            .collect();
        let ends = message
            .last()
            .map_or(0.0, |row| label::width(&viewport.interface, row));
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = (message.len() - usize::from(ends <= room(right))) as f32;
        Self {
            message,
            buttons,
            last: rows * Self::step(viewport),
        }
    }

    /// The space above and below a button.
    fn pad(viewport: &Viewport) -> f32 {
        ((viewport.interface.line_height + viewport.chrome.air) / 4.0).round()
    }

    /// How far a row lies below the one before.
    fn step(viewport: &Viewport) -> f32 {
        viewport.interface.line_height + Self::pad(viewport)
    }
}

impl Workspace {
    /// What the bar on `side` tells of the file there. What is wrong with the
    /// settings stands on the left side, unless there is something of a file.
    fn notice(&self, side: Side) -> Option<Notice> {
        let tab = self.tab_on(side);
        tab.and_then(|tab| Notice::of(&tab.doc())).or_else(|| {
            if side == Side::Right {
                return None;
            }
            let of_settings = self.editor.borrow().settings.trouble();
            // Or else of the file that says what is started in the folder.
            let (trouble, path) = of_settings.or_else(|| self.running.starts.trouble())?;
            Some(Notice::Settings(trouble, path))
        })
    }

    /// The height of the bar above the text on `island`, or zero without one.
    pub(super) fn notice_height(&self, island: &Island) -> f32 {
        self.notice(island.side).map_or(0.0, |notice| {
            let layout = Layout::new(&notice, self.language, &island.viewport);
            layout.last + Self::bar_height(&island.viewport)
        })
    }

    /// Draws the bar on `island`, below the tabs.
    pub(super) fn draw_notice(&self, island: &Island, frame: &mut Frame) {
        let Some(notice) = self.notice(island.side) else {
            return;
        };
        let viewport = &island.viewport;
        let layout = Layout::new(&notice, self.language, viewport);
        let height = Self::bar_height(viewport);
        let top = height;
        let font = viewport.interface;
        let palette = viewport.palette();
        let width = viewport.area().width;
        let Chrome { inset, corner, .. } = viewport.chrome;
        let area = Rect {
            x: inset,
            y: top + (inset / 2.0).round(),
            width: width - 2.0 * inset,
            height: layout.last + height - 2.0 * (inset / 2.0).round(),
        };
        frame.quads.push(Quad::round(area, palette.notice, corner));
        let first = label::baseline_in(&font, 0.0, height);
        let put = |text: &str, from: f32, row: f32, limit: f32, frame: &mut Frame| {
            let (glyphs, color) = (&mut frame.glyphs, palette.notice_text);
            let baseline = top + row + first;
            label::put(
                glyphs,
                &viewport.interface,
                text,
                from,
                baseline,
                color,
                limit,
            );
        };
        let mut row = 0.0;
        for text in &layout.message {
            put(text, inset + font.cell_width, row, width, frame);
            row += Layout::step(viewport);
        }
        let mut told = viewport.describes.then(|| {
            let message = Part::new(Role::Label, notice.text(self.language), area).live();
            let name = self.word("Message", "Meldung");
            Part::new(Role::Group, name, area)
                .keyed("notice")
                .with([message])
        });
        let pad = Layout::pad(viewport);
        for placed in &layout.buttons {
            let button = Rect {
                x: placed.left,
                y: top + layout.last + pad,
                width: placed.width,
                height: height - 2.0 * pad,
            };
            if let Some(told) = &mut told {
                let name = match placed.button {
                    Button::Close => self.word("Close", "Schließen"),
                    _ => placed.label.trim_end_matches(['\u{2026}', ' ']).to_owned(),
                };
                let own = Part::new(Role::Button, name, button);
                let is_cross = placed.button == Button::Close;
                told.parts
                    .push(if is_cross { own.unnamed("") } else { own });
            }
            let color = palette.notice_button;
            frame.quads.push(Quad::round(button, color, corner));
            let (from, end) = (placed.left + font.cell_width, placed.left + placed.width);
            put(&placed.label, from, layout.last, end, frame);
        }
        frame.parts.extend(told);
    }

    /// A press at (`x`, `y`) on the bar above the active text: a button does
    /// what its label says. Returns whether the window changed.
    pub(super) fn click_notice(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let island = self.active_island(viewport);
        let Some(notice) = self.notice(island.side) else {
            return false;
        };
        let layout = Layout::new(&notice, self.language, &island.viewport);
        let is_at = |placed: &&Placed| (placed.left..placed.left + placed.width).contains(&x);
        let pressed = layout
            .buttons
            .iter()
            .find(|placed| y >= layout.last && is_at(placed));
        let Some(pressed) = pressed else {
            return false;
        };
        let index = self.tabs.active_index();
        match pressed.button {
            Button::Retry => {
                self.start_save(index, platform);
            }
            Button::Reload => self.reload_tab(index),
            Button::KeepMine | Button::SaveAgain => {
                self.write_back(index, platform);
            }
            Button::SaveAs => {
                self.save_as(index, platform);
            }
            Button::RemoveProtection => self.remove_protection(index, platform),
            Button::SaveAsUtf8 => self.save_as_utf8(index, platform),
            Button::GoToLine => {
                let Notice::Unformatted(trouble) = &notice else {
                    return false;
                };
                self.go_to_trouble(trouble.line.unwrap_or(1), viewport);
            }
            Button::OpenSettings => {
                let Notice::Settings(trouble, path) = &notice else {
                    return false;
                };
                return self.open_settings_trouble(trouble, path, viewport, platform);
            }
            Button::Close => return self.close_notice(),
        }
        true
    }

    /// Closes the bar when it asks for nothing, that of the settings in every
    /// window; returns whether there was one.
    pub(super) fn close_notice(&mut self) -> bool {
        let own = self.notice(self.tabs.side());
        let notice = own.or_else(|| {
            let other = self.notice(Side::Left);
            other.filter(|notice| matches!(notice, Notice::Settings(..)))
        });
        if let Some(Notice::Settings(..)) = notice {
            let settings = &mut self.editor.borrow_mut().settings;
            if settings.trouble().is_some() {
                settings.close_bar();
                return true;
            }
            return self.running.starts.close_bar();
        }
        let Some(tab) = self.tabs.active() else {
            return false;
        };
        let mut doc = tab.doc_mut();
        match notice {
            Some(Notice::Locked { .. }) => doc.refused = false,
            Some(Notice::Kept(..)) => doc.lacking = None,
            Some(Notice::Unformatted(_)) => doc.unformatted = None,
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, Notice, label, reason};
    use crate::encoding::{Encoding, Lacking};
    use crate::file::{Lock, WriteError};
    use crate::frame::Viewport;
    use crate::system_error::SystemError;
    use crate::ui::Language;
    use crate::workspace::driven::window;

    const LACKING: Lacking = Lacking {
        encoding: Encoding::Windows1252,
        character: '漢',
        line: 3,
    };

    const fn locked(lock: Lock, encoding: Encoding, unsaved: bool) -> Notice {
        Notice::Locked {
            lock,
            encoding,
            unsaved,
        }
    }

    /// What the bar can tell, with its message in English and German.
    fn told() -> [(Notice, &'static str, &'static str); 10] {
        [
            (
                Notice::Changed,
                "The file was changed by another program.",
                "Die Datei wurde von einem anderen Programm geändert.",
            ),
            (
                Notice::Gone,
                "The file was deleted or moved by another program.",
                "Die Datei wurde von einem anderen Programm gelöscht oder verschoben.",
            ),
            (
                locked(Lock::Protected, Encoding::Utf8, false),
                "The file is write-protected.",
                "Die Datei ist schreibgeschützt.",
            ),
            (
                locked(Lock::Protected, Encoding::Utf8, true),
                "The file is write-protected. The changes were not saved.",
                "Die Datei ist schreibgeschützt. Die Änderungen wurden nicht gespeichert.",
            ),
            (
                locked(Lock::Denied, Encoding::Utf8, false),
                "No write permission for this file.",
                "Keine Schreibberechtigung für diese Datei.",
            ),
            (
                locked(Lock::Lossy, Encoding::Utf16Be, false),
                "The file is read-only because it contains invalid UTF-16 that would be lost on \
                 saving.",
                "Die Datei ist schreibgeschützt, weil sie ungültiges UTF-16 enthält, das beim \
                 Speichern verloren ginge.",
            ),
            // The longest of them.
            (
                locked(Lock::Lossy, Encoding::Utf16Le, true),
                "The file is read-only because it contains invalid UTF-16 that would be lost on \
                 saving. The changes were not saved.",
                "Die Datei ist schreibgeschützt, weil sie ungültiges UTF-16 enthält, das beim \
                 Speichern verloren ginge. Die Änderungen wurden nicht gespeichert.",
            ),
            (
                Notice::Lacking(LACKING),
                "Windows-1252 cannot represent the character \u{201C}漢\u{201D} (line 3). The \
                 file was not saved.",
                "Windows-1252 kann das Zeichen \u{201E}漢\u{201C} nicht darstellen (Zeile 3). Die \
                 Datei wurde nicht gespeichert.",
            ),
            (
                Notice::Kept(LACKING, Encoding::Utf8WithBom),
                "Windows-1252 cannot represent the character \u{201C}漢\u{201D} (line 3). The \
                 encoding remains UTF-8 with BOM.",
                "Windows-1252 kann das Zeichen \u{201E}漢\u{201C} nicht darstellen (Zeile 3). Die \
                 Codierung bleibt UTF-8 mit BOM.",
            ),
            (
                Notice::Failed(SystemError::Denied),
                "The file could not be saved: access denied.",
                "Die Datei konnte nicht gespeichert werden: Zugriff verweigert.",
            ),
        ]
    }

    #[test]
    fn the_bar_says_in_both_languages_what_is_the_matter() {
        for (notice, english, german) in told() {
            assert_eq!(notice.text(Language::English), english);
            assert_eq!(notice.text(Language::German), german);
        }
        // UTF-8 can hold bytes that are none after its mark.
        let lossy = locked(Lock::Lossy, Encoding::Utf8WithBom, false);
        assert!(lossy.text(Language::English).contains("invalid UTF-8 "));
        // In a box a reason stands alone.
        let box_text = |error: &WriteError| reason(error, Language::English);
        assert_eq!(
            box_text(&WriteError::Lacking(LACKING)),
            "Windows-1252 cannot represent the character \u{201C}漢\u{201D} (line 3)."
        );
        assert_eq!(
            box_text(&WriteError::Locked(Lock::Protected)),
            "The file is write-protected."
        );
    }

    #[test]
    fn the_buttons_leave_room_for_the_whole_message() {
        for (notice, ..) in told() {
            for language in [Language::English, Language::German] {
                let mut before = f32::MAX;
                for cells in 55..220 {
                    let viewport = Viewport {
                        width: cells * 8,
                        ..window()
                    };
                    let layout = Layout::new(&notice, language, &viewport);
                    assert_eq!(layout.message.join(" "), notice.text(language), "{cells}");
                    // The message ends in the row of the buttons, a cell
                    // before the first of them, or in the row above.
                    let rows = layout.last / Layout::step(&viewport) + 1.0;
                    let first = layout.buttons[0].left;
                    let ends = layout
                        .message
                        .last()
                        .map_or(0.0, |row| label::width(&viewport.interface, row));
                    let is_beside = (ends + 2.0) * 8.0 <= first;
                    #[expect(clippy::cast_precision_loss, reason = "a few rows")]
                    let message = layout.message.len() as f32;
                    assert_eq!(rows, message + f32::from(u8::from(!is_beside)), "{cells}");
                    assert!(first >= 0.0, "{cells}");
                    // A wider window never needs more rows.
                    assert!(layout.last <= before, "{cells}");
                    before = layout.last;
                }
                assert_eq!(before, 0.0, "one row in a wide window");
            }
        }
    }
}
