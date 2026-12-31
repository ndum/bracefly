//! Files whose text is not there, or not yet.
//!
//! A file is read beside the windows ([`crate::reading`]). Its tab stands there
//! at once, and the window waits a tenth of a second for the text at the most.
//! Then a page in the place of the text tells how far the reading is, and
//! closing the tab stops it. A file that needs more memory than the system can
//! give, or that the system stopped on the way, has a page with the reason and
//! a button that tries again. One that is not text has a page that says so,
//! whose button shows it as text all the same: with a character for each byte,
//! to be read only.
//!
//! Until its text is there, a document holds an empty one, which nobody can
//! change, search or save. Where a tab is to stand in the text is noted in the
//! tab until then ([`Wanted`]), and what the user types for the text waits in
//! the window ([`super::typed_ahead`]).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::document::{Document, Shared, Tab};
use super::editor::Editor;
use super::fields::contains;
use super::locks::size_text;
use super::session::{self, TabRecord};
use super::sides::Side;
use super::typed_ahead::TypedAhead;
use super::{INDENT, Keys, Workspace, label, outside};
use crate::access::{Part, Role};
use crate::folder_search::{Line, Run};
use crate::frame::{Frame, Quad, Rect, Viewport};
use crate::reading::{Found, Reading, Shortage, Unreadable};
use crate::system_error::SystemError;
use crate::ui::{Event, Key, Language, MouseAction};
use crate::view::{Choices, Spot};

/// How long until a window looks again how far the reading is: as long as it
/// goes on already, between these two. So a small file that another program
/// changed shows soon, and a large one costs few looks.
const GLANCES: [Duration; 2] = [Duration::from_millis(5), Duration::from_millis(30)];

/// How long until the next look `now` at a reading that began at `since`.
fn glance(since: Instant, now: Instant) -> Duration {
    let [soon, late] = GLANCES;
    now.saturating_duration_since(since).clamp(soon, late)
}

/// The most rows that the page has for its text.
const ROWS: usize = 3;

/// Why the text of a file is not there.
#[derive(Debug)]
pub(super) enum Unread {
    /// It is being read; so much of it was when a window last looked, in
    /// hundredths.
    Reading(Reading, Option<u8>),
    /// It was not read to its end.
    Failed(Unreadable),
}

/// What the page tells that stands in the place of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Missing {
    /// The file is not text and has this size, if it is known.
    NotText(Option<u64>),
    /// It is being read, and so much of it is, in hundredths.
    Reading(Option<u8>),
    /// It could not be read.
    Failed(Unreadable),
}

/// Where a tab is to stand in its text once that is there.
#[derive(Debug)]
pub(super) enum Wanted {
    /// Where a tab stood before, as the session or Reopen Closed Tab kept it.
    Tab(TabRecord),
    /// At a place of Back and Forward.
    Spot(Spot),
    /// At this line, counted from one.
    Line(usize),
    /// At a line that a search of the folder found.
    Result(Arc<Run>, Line),
}

impl Unread {
    /// Why the text is not there, for what must do without it.
    pub(super) fn error(&self) -> SystemError {
        match self {
            Self::Failed(Unreadable::Failed(error)) => error.clone(),
            Self::Failed(Unreadable::TooLarge(_)) => SystemError::Memory,
            Self::Reading(..) => SystemError::InUse,
        }
    }
}

impl Missing {
    /// What the page says of the file `name` in `language`.
    fn text(&self, name: &str, language: Language) -> String {
        match self {
            Self::NotText(size) => {
                let is_none = language.pick("is not a text file", "ist keine Textdatei");
                let size = size.map(|size| format!(" ({})", size_text(size, language)));
                format!("{name} {is_none}{}", size.unwrap_or_default())
            }
            Self::Reading(percent) => {
                let mut text = language.going_on(&language.pick("Loading", "Wird geladen"));
                text.extend(percent.map(|percent| format!(" {}", language.percent(percent))));
                text
            }
            Self::Failed(Unreadable::TooLarge(shortage)) => {
                let Shortage { needed, free } = *shortage;
                let [needed, free] = [needed, free].map(|size| size_text(size, language));
                let english = format!(
                    "Opening {name} requires about {needed} of memory, but only {free} are \
                     available."
                );
                let german = format!(
                    "Zum Öffnen von {name} werden etwa {needed} Arbeitsspeicher benötigt, \
                     verfügbar sind nur {free}."
                );
                language.pick(&english, &german).into_owned()
            }
            Self::Failed(Unreadable::Failed(error)) => {
                let start = language.pick(
                    "The file could not be read:",
                    "Die Datei konnte nicht gelesen werden:",
                );
                error.after(&start, language)
            }
        }
    }

    /// What the button below it says, which tries once more, or shows the file as text
    /// all the same.
    const fn offer(&self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Failed(_) => Some(("Retry", "Erneut versuchen")),
            Self::NotText(_) => Some(("Open as Text", "Als Text öffnen")),
            Self::Reading(_) => None,
        }
    }
}

impl Document {
    /// What shows in the place of the text; `None` for a text.
    pub(super) fn missing(&self) -> Option<Missing> {
        match &self.unread {
            Some(Unread::Reading(_, percent)) => Some(Missing::Reading(*percent)),
            Some(Unread::Failed(unreadable)) => Some(Missing::Failed(unreadable.clone())),
            None if self.is_text() => None,
            None => Some(Missing::NotText(self.stamp.map(|stamp| stamp.len))),
        }
    }

    /// Whether the file is being read for the first time.
    pub(super) const fn is_being_read(&self) -> bool {
        matches!(self.unread, Some(Unread::Reading(..)))
    }
}

impl Tab {
    /// Takes the place where the tab stood before, once its text is there;
    /// returns whether it did.
    pub(super) fn take_place(&mut self) -> bool {
        if !self.doc().is_text() {
            return false;
        }
        let place = self
            .wanted
            .take_if(|wanted| matches!(wanted, Wanted::Tab(_)));
        let Some(Wanted::Tab(record)) = place else {
            return false;
        };
        self.doc_mut().place(self.id, session::tab_state(&record));
        true
    }
}

impl Editor {
    /// Looks how far the reading of `document` is, for which it waits until
    /// `until`, or up to its end with `None`, and takes the text once it is
    /// there. Returns whether the document changed.
    pub(super) fn follow_reading(
        &mut self,
        document: &mut Document,
        until: Option<Instant>,
    ) -> bool {
        let Some(Unread::Reading(reading, _)) = &document.unread else {
            return false;
        };
        reading.wait(until);
        let Some(Unread::Reading(reading, seen)) = document.unread.take() else {
            return false;
        };
        match reading.end() {
            Err(reading) => {
                let percent = reading.percent();
                document.unread = Some(Unread::Reading(reading, percent));
                return percent != seen;
            }
            Ok(Err(unreadable)) => document.unread = Some(Unread::Failed(unreadable)),
            Ok(Ok(found)) => {
                self.take_found(document, found);
                // What the user chose for the file can come only with its end.
                if document.is_to_be_text() && document.begin_reading(false).is_ok() {
                    self.follow_reading(document, until);
                    return true;
                }
            }
        }
        outside::check_again(document);
        true
    }

    /// Gives `document` the text that was `found` in its file or in its copy,
    /// with what is kept of the file since its last tab closed and what the
    /// session kept of it.
    fn take_found(&mut self, document: &mut Document, found: Found) {
        let choices = document.view.choices();
        if document.copied.left_in().is_some() {
            document.begin_from_copy(&found.file);
        } else {
            document.begin(found.file, found.lock);
            document.stamp = found.stamp;
        }
        document.view.share_clip(&self.clip);
        self.give_back(document, found.digest);
        document.view.choose(choices);
    }
}

impl Workspace {
    /// What a box says about the file at `path`, which was not read for
    /// `reason`.
    pub(super) fn unreadable(&self, path: &Path, reason: &Unreadable) -> String {
        let path = path.display().to_string();
        let text = Missing::Failed(reason.clone()).text(&path, self.language);
        match reason {
            Unreadable::TooLarge(_) => text,
            Unreadable::Failed(_) => format!("{path}: {text}"),
        }
    }

    /// Waits until the text of `document` is there, or until it is known why
    /// it is not, and for a change of its file that is being read.
    pub(super) fn settle_text(&self, document: &Shared) {
        let mut document = document.borrow_mut();
        self.editor.borrow_mut().follow_reading(&mut document, None);
        outside::follow_renewal(&mut document, None);
    }

    /// Has `document` hold what its file holds now, for what must work on it
    /// at once.
    pub(super) fn catch_up(&self, document: &Shared) {
        self.settle_text(document);
        {
            let mut document = document.borrow_mut();
            document.rests = None;
            outside::check(&mut document);
        }
        self.settle_text(document);
    }

    /// Takes the texts of the open files that are there by now. The window
    /// waits a moment for those that it shows, and not for the others.
    /// Returns whether the window changed.
    pub(super) fn follow_readings(&mut self) -> bool {
        let mut editor = self.editor.borrow_mut();
        let mut changed = false;
        let shown = [Side::Left, Side::Right].map(|side| self.tabs.shown(side));
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let is_shown = shown.contains(&Some(index));
            {
                let mut doc = tab.doc.borrow_mut();
                if let Some(Unread::Reading(reading, _)) = &doc.unread {
                    let until = editor.reader.deadline(reading.since(), is_shown);
                    let has_news = editor.follow_reading(&mut doc, until);
                    // How far the text of another tab is shows nowhere, but
                    // its file can be gone once it is there.
                    changed |= has_news && (is_shown || !doc.is_being_read());
                }
            }
            changed |= tab.take_place();
        }
        changed
    }

    /// How long until the window looks again at the files of its tabs that
    /// are being read, or that it leaves alone for a while.
    pub(super) fn reading_wait(&self) -> Option<Duration> {
        let now = Instant::now();
        let waits = self.tabs.iter().filter_map(|tab| {
            let doc = tab.doc();
            let since = match (&doc.unread, &doc.renewal) {
                (Some(Unread::Reading(reading, _)), _) => reading.since(),
                (_, Some(renewal)) => renewal.since(),
                _ => {
                    let until = doc.rests.filter(|_| doc.recheck)?;
                    return Some(until.saturating_duration_since(now));
                }
            };
            Some(glance(since, now))
        });
        waits.min()
    }

    /// Has the active tab stand at `wanted`, now or once its text is there.
    /// What was typed ahead was for the place where it stood before.
    pub(super) fn show_wanted(&mut self, wanted: Wanted, viewport: &Viewport) {
        self.typed_ahead = TypedAhead::default();
        if let Some(tab) = self.tabs.active_mut() {
            tab.wanted = Some(wanted);
            self.follow_wanted(viewport);
        }
    }

    /// Goes where the tabs that show are to stand, once their texts are there;
    /// returns whether one did. The places of [`Tab::take_place`] need no window
    /// and are taken by then.
    pub(super) fn follow_wanted(&mut self, viewport: &Viewport) -> bool {
        let (own, other) = self.on_each_side(|own, _| own.go_to_wanted(viewport));
        own || other == Some(true)
    }

    /// The same for the active tab.
    fn go_to_wanted(&mut self, viewport: &Viewport) -> bool {
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        if tab.wanted.is_none() || tab.doc().unread.is_some() {
            return false;
        }
        let wanted = tab.wanted.take();
        if !tab.doc().is_text() {
            return false;
        }
        match wanted {
            None | Some(Wanted::Tab(_)) => return false,
            Some(Wanted::Spot(mut spot)) => {
                self.leave_search();
                let text_viewport = self.text_viewport_in(viewport);
                let tab = &self.tabs[self.tabs.active_index()];
                let mut doc = tab.doc_mut();
                let view = doc.view_of(tab.id);
                // A file that was closed gives its place only now.
                view.follow(&mut spot);
                view.go_to_spot(&spot, &text_viewport);
            }
            Some(Wanted::Line(line)) => {
                // Whoever asked for it said who has the keys, and the text can
                // come long after that.
                if let Some(target) = self.line_target(&line.to_string()) {
                    self.stand_at(target.at, viewport);
                }
            }
            Some(Wanted::Result(run, line)) => {
                self.show_result(&run.query().regex, &line, viewport);
            }
        }
        true
    }

    /// Reads the file of the active tab again, whose text is not there, one that is no
    /// text as such all the same.
    fn read_again(&self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let mut doc = tab.doc_mut();
        let is_none = doc.unread.is_none();
        doc.view.choose(Choices {
            as_text: is_none,
            ..Choices::default()
        });
        let path = doc.view.path.as_deref();
        let has_steps = path.is_some_and(|path| self.editor.borrow().keeps_steps(path));
        if let Err(error) = doc.begin_reading(has_steps) {
            doc.unread = Some(Unread::Failed(error.into()));
        }
    }

    /// The page in the place of the text on `side`, laid out in its part
    /// `viewport` of the window; `None` for a text.
    fn missing_layout(&self, side: Side, viewport: &Viewport) -> Option<Layout> {
        let doc = self.tab_on(side)?.doc();
        let missing = doc.missing()?;
        let font = viewport.interface;
        let room = viewport.area().width / font.cell_width - INDENT - 1.0;
        let text = missing.text(&doc.name(self.language), self.language);
        let rows = label::in_rows(&font, &text, room.max(0.0), ROWS).into_iter();
        let rows: Vec<String> = rows.map(std::borrow::Cow::into_owned).collect();
        // A page of the editor itself is no text either, and has no file to show.
        let offer = missing.offer().filter(|_| doc.view.path.is_some());
        let button = offer.map(|(english, german)| {
            let text = self.language.pick(english, german).into_owned();
            let pad = (font.line_height / 4.0).round();
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let above = (rows.len() + 3) as f32;
            let rect = Rect {
                x: INDENT * font.cell_width,
                y: above * font.line_height,
                width: (label::width(&font, &text) + 2.0) * font.cell_width,
                height: Self::bar_height(viewport) - 2.0 * pad,
            };
            (rect, text)
        });
        Some(Layout { rows, button })
    }

    /// The same drawn.
    pub(super) fn missing_page(&self, side: Side, viewport: &Viewport) -> Option<Frame> {
        let page = self.missing_layout(side, viewport)?;
        let font = viewport.interface;
        let palette = viewport.palette();
        let mut frame = Frame {
            background: palette.background,
            ..Frame::default()
        };
        let width = viewport.area().width;
        if viewport.describes {
            let has_keys = self.has_keys_on(side);
            let button = page.button.as_ref().map(|(area, text)| {
                Part::new(Role::Button, text.as_str(), *area).focused(has_keys)
            });
            let text = Part::new(Role::Label, page.rows.join(" "), viewport.area());
            let text = text.keyed("missing").live();
            let text = text.focused(has_keys && button.is_none());
            frame.parts.extend([text].into_iter().chain(button));
        }
        let glyphs = &mut frame.glyphs;
        let mut baseline = 2.0 * font.line_height + font.ascent;
        for row in &page.rows {
            let (left, color) = (INDENT * font.cell_width, palette.secondary);
            label::put(
                glyphs,
                &viewport.interface,
                row,
                left,
                baseline,
                color,
                width,
            );
            baseline += font.line_height;
        }
        if let Some((rect, text)) = page.button {
            let radius = viewport.chrome.corner;
            let button = Quad::round(rect, palette.button, radius);
            frame.quads.push(button);
            let inside = ((rect.height - font.line_height) / 2.0).round();
            let baseline = rect.y + inside + font.ascent;
            let (left, color) = (rect.x + font.cell_width, palette.name);
            let end = rect.x + rect.width;
            label::put(
                glyphs,
                &viewport.interface,
                &text,
                left,
                baseline,
                color,
                end,
            );
        }
        Some(frame)
    }

    /// Hands `event` to the page in the place of the active text: a press of
    /// its button, or Enter while the page has the keys, does what the button
    /// says.
    /// `None` for every other event.
    pub(super) fn missing_event(&mut self, event: &Event, viewport: &Viewport) -> Option<bool> {
        let island = self.active_island(viewport);
        let (area, page) = self.area_below_bars(&island);
        let (rect, _) = self.missing_layout(island.side, &page)?.button?;
        let is_pressed = match event {
            Event::Key { key, .. } => *key == Key::Enter && self.keys == Keys::Text,
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => contains(&rect, x - area.x, y - area.y),
            _ => false,
        };
        if !is_pressed {
            return None;
        }
        self.keys = Keys::Text;
        self.read_again();
        Some(true)
    }
}

/// The page in the place of a text.
struct Layout {
    /// What it says, row by row.
    rows: Vec<String>,
    /// The button below that, and its label.
    button: Option<(Rect, String)>,
}

#[cfg(test)]
mod tests;
