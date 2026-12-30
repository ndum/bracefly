//! What the last commit has of a file, held against its text in the window: for the
//! bars beside the lines, for going from change to change, and for taking a change
//! back.
//!
//! The text of the commit is read on a thread when the file shows for the first time and
//! whenever another commit is checked out. From then on the places follow every edit at
//! once ([`Tracked`]). Where a text changes as a whole, such as one that another program
//! wrote anew, a thread holds both against each other once more.

use std::cell::RefMut;

use super::super::document::Document;
use super::super::sides::Island;
use super::super::slot::Slot;
use super::super::{Keys, Workspace};
use crate::diff::Apart;
use crate::encoding::Encoding;
use crate::file::TextFile;
use crate::frame::Viewport;
use crate::git::look::{self, Held, Known, Origin};
use crate::git::status::Kind;
use crate::leveled::Tracked;
use crate::rope::Rope;
use crate::spelling::is_same;
use crate::ui::{Command, Event, Modifiers, MouseAction, Platform};
use crate::view::{Changes, Reformed, place_with};

/// The most bytes that are looked at again within a frame, and the longest texts that
/// are held against a commit at all.
const AT_ONCE: usize = if cfg!(test) { 200 } else { 64 << 10 };
const LONGEST: usize = if cfg!(test) { 4_000 } else { 4 << 20 };

/// What the last commit has of a file.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Base {
    origin: Option<Origin>,
    /// What a thread reads or holds against each other.
    work: Option<Slot<Option<Tracked>>>,
    /// The text of the commit with its places; nothing where the commit has no such file
    /// or one that is no text.
    tracked: Option<Tracked>,
    /// Whether the text changed so much that a thread has to look at it.
    is_lost: bool,
    /// Grows whenever another commit counts, which every window shows.
    revision: u64,
}

impl Base {
    pub(in crate::workspace) const fn revision(&self) -> u64 {
        self.revision
    }

    /// The places where `text` differs from the commit, as far as that is known.
    pub(in crate::workspace) fn places(&mut self, text: &Rope) -> &[Apart] {
        let Some(tracked) = &mut self.tracked else {
            return &[];
        };
        self.is_lost = !tracked.follow(text, AT_ONCE);
        tracked.places()
    }
}

/// The text that the commit of `origin` has of its file, held against `text`.
fn read(known: &Known, origin: &Origin, text: Rope, single_byte: Encoding) -> Option<Tracked> {
    let Ok(Held::Bytes(bytes)) = look::held_at(known, origin) else {
        return None;
    };
    if bytes.len() > LONGEST {
        return None;
    }
    let file = TextFile::decode_as(&bytes, single_byte).ok()?;
    Some(Tracked::new(file.text, text))
}

impl Workspace {
    /// Where the last commit has the file of `document`: nowhere for a file of another
    /// folder and for a new one. `Err` for one that this window has nothing to say of.
    pub(in crate::workspace) fn origin_of(
        &self,
        document: &Document,
    ) -> Result<Option<Origin>, ()> {
        let look = self.versions.look().ok_or(())?;
        let repository = &look.known.repository;
        let file = document.view.path.as_deref().ok_or(())?;
        let path = repository.inside(file).ok_or(())?;
        let change = { look.status.changes.iter() }.find(|change| is_same(&change.path, &path));
        let is_new = change.is_some_and(|change| change.kind == Kind::New);
        let is_long = document.view.text.len_bytes() > LONGEST;
        let Some(commit) = look.status.commit.as_ref().filter(|_| !is_new && !is_long) else {
            return Ok(None);
        };
        // One with another name has the one before in the commit.
        let before = change.and_then(|change| change.from.clone());
        Ok(Some(Origin {
            root: repository.root.clone(),
            commit: commit.clone(),
            path: before.unwrap_or(path),
        }))
    }

    /// Sees to it that the texts that show are held against the last commit. Returns
    /// whether the window changed.
    pub(super) fn follow_bases(&self, platform: &mut dyn Platform) -> bool {
        let mut changed = false;
        for side in self.tabs.sides() {
            if let Some(tab) = self.text_on(*side) {
                changed |= self.follow_base(&mut tab.doc_mut(), platform);
            }
        }
        changed
    }

    fn follow_base(&self, document: &mut Document, platform: &mut dyn Platform) -> bool {
        let Ok(origin) = self.origin_of(document) else {
            return false;
        };
        let mut changed = false;
        let text = document.view.text.clone();
        if document.base.origin != origin {
            let had = std::mem::take(&mut document.base);
            document.base.revision = had.revision + 1;
            let same_file = |origin: &Origin| {
                let before = had.origin.as_ref();
                before.is_some_and(|before| before.path == origin.path)
            };
            // The bars stay until the ones for the other commit are there.
            if origin.as_ref().is_some_and(same_file) {
                document.base.tracked = had.tracked;
            } else {
                changed |= had.tracked.is_some();
            }
            document.base.origin.clone_from(&origin);
            if let Some((origin, known)) = origin.zip(self.known_repository()) {
                let (text, single_byte) = (text.clone(), document.view.properties().single_byte());
                document.base.work = Some(Slot::of(Event::Repository, platform, move || {
                    read(&known, &origin, text, single_byte)
                }));
            }
        }
        if let Some(tracked) = document.base.work.as_ref().and_then(Slot::take) {
            document.base.work = None;
            document.base.revision += 1;
            document.base.tracked = tracked;
            changed = true;
        }
        document.base.places(&text);
        if document.base.is_lost
            && document.base.work.is_none()
            && let Some(tracked) = &document.base.tracked
        {
            let old = tracked.old().clone();
            document.base.work = Some(Slot::of(Event::Repository, platform, move || {
                Some(Tracked::new(old, text))
            }));
        }
        changed
    }

    /// The place whose bar beside the lines of the text on `island` is at the point `(x,
    /// y)` of the window.
    pub(in crate::workspace) fn change_at(
        &self,
        island: &Island,
        (x, y): (f32, f32),
    ) -> Option<usize> {
        let (area, viewport) = self.text_area_on(island)?;
        let at = (x - area.x, y - area.y);
        if !(0.0..viewport.area().height).contains(&at.1) {
            return None;
        }
        let tab = self.tab_on(island.side)?;
        let mut document = tab.doc_mut();
        let mut base = std::mem::take(&mut document.base);
        let view = document.view_of(tab.id);
        let changes = Changes {
            places: base.places(&view.text),
            hovered: None,
        };
        let place = changes.at(view, at, &viewport);
        document.base = base;
        place
    }

    /// The main button goes down on such a bar: the text shows beside the last commit,
    /// at that place. `None` for every other event, otherwise whether the window
    /// changed.
    pub(in crate::workspace) fn press_change(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Event::Mouse {
            action: MouseAction::Press { .. },
            x,
            y,
            modifiers,
        } = *event
        else {
            return None;
        };
        if modifiers != Modifiers::default() {
            return None;
        }
        let place = self.change_at(&self.active_island(viewport), (x, y))?;
        self.keys = Keys::Text;
        let changed = self.compare_with_commit(platform);
        self.go_to_place_of_commit(place);
        Some(changed)
    }

    /// The document of the active text, when that is held against the last commit and
    /// differs.
    fn changed_document(&self) -> Option<RefMut<'_, Document>> {
        let mut document = self.active_text()?.doc_mut();
        let text = document.view.text.clone();
        let has_places = !document.base.places(&text).is_empty();
        has_places.then_some(document)
    }

    /// Whether the active text differs from the last commit.
    pub(in crate::workspace) fn has_changes(&self) -> bool {
        self.changed_document().is_some()
    }

    /// Next Change, and with `forward` false Previous Change: goes to the first line of
    /// the next place where the active text differs from the last commit, and from the
    /// last one to the first. Returns whether the window changed.
    pub(in crate::workspace) fn go_to_change(
        &mut self,
        forward: bool,
        viewport: &Viewport,
    ) -> bool {
        let Some(tab) = self.active_text().map(|tab| tab.id) else {
            return false;
        };
        let at = {
            let Some(mut document) = self.changed_document() else {
                return false;
            };
            let view = document.view_of(tab);
            let (line, text) = (view.text.byte_to_line(view.cursor), view.text.clone());
            let last = text.len_lines() - 1;
            let mut starts = { document.base.places(&text).iter() }
                .map(|place| place.new.start.min(last))
                .collect::<Vec<usize>>();
            starts.dedup();
            let next = if forward {
                let next = starts.partition_point(|start| *start <= line);
                starts.get(next).or(starts.first())
            } else {
                let before = starts.partition_point(|start| *start < line);
                let before = before.checked_sub(1).map(|before| &starts[before]);
                before.or(starts.last())
            };
            next.map(|line| text.line_to_byte(*line))
        };
        let Some(at) = at else {
            return false;
        };
        let command = if forward {
            Command::NextChange
        } else {
            Command::PreviousChange
        };
        self.jump_to(at, command, viewport);
        true
    }

    /// The places at the cursors and selections of the active text, by their numbers.
    fn changes_at_cursors(&self) -> Vec<usize> {
        let Some(tab) = self.active_text().map(|tab| tab.id) else {
            return Vec::new();
        };
        let Some(mut document) = self.changed_document() else {
            return Vec::new();
        };
        let view = document.view_of(tab);
        let lines = view.lines_of_cursors();
        let text = view.text.clone();
        let places = document.base.places(&text);
        let mut found = Vec::new();
        for lines in lines {
            let touches =
                |place: &Apart| place.new.start < lines.end && place.new.end > lines.start;
            let own = places
                .iter()
                .enumerate()
                .filter(|(_, place)| touches(place));
            let before = found.len();
            found.extend(own.map(|(index, _)| index));
            if found.len() > before || place_with(places, lines.start).is_some() {
                continue;
            }
            // Beside lines that went, where nothing else is.
            let is_beside = |place: &Apart| {
                place.new.is_empty() && (lines.start..=lines.end).contains(&place.new.start)
            };
            let own = places
                .iter()
                .enumerate()
                .filter(|(_, place)| is_beside(place));
            found.extend(own.map(|(index, _)| index));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Whether the cursor of the active text is at a place that differs from the last
    /// commit.
    pub(in crate::workspace) fn has_change_at_cursor(&self) -> bool {
        !self.changes_at_cursors().is_empty()
    }

    /// Revert Change: gives the active text the lines of the last commit at its cursors
    /// and selections, as one step of Undo. Returns whether the window changed.
    pub(in crate::workspace) fn revert_changes(&mut self) -> bool {
        let which = self.changes_at_cursors();
        let Some(tab) = self.active_text().filter(|_| !which.is_empty()) else {
            return false;
        };
        let mut document = tab.doc_mut();
        if document.refuses() {
            return true;
        }
        // The places are still those of an older text until a thread has the new ones.
        if document.base.is_lost {
            return false;
        }
        let view = document.view_of(tab.id);
        let (text, ending) = (view.text.clone(), view.line_ending);
        let Some(tracked) = &document.base.tracked else {
            return false;
        };
        let (old, both) = (tracked.old(), tracked.leveled());
        let made = both.taken_back_where(|place| which.contains(&place), old, &text, ending);
        let Some(reformed) = Reformed::of(&text, &made) else {
            return false;
        };
        document.view.reform(reformed);
        document.edited();
        drop(document);
        self.keys = Keys::Text;
        true
    }
}
