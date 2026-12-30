//! Back and Forward: the places the cursor jumped from.
//!
//! An event that takes the cursor to another file, or within its text at
//! least [`NEAR`] lines away, is a jump, such as a click, Ctrl+Home, Go to
//! Line or another tab. As in IntelliJ, going through the text with the
//! arrows or by pages is none, nor is extending a selection, and neither is
//! what changes the text. Select All is one, but where it leaves the cursor
//! is no place to come back to within the text.
//!
//! The steps of one search are one jump, from the first character typed over
//! every Find Next until the bar closes, or from result to result of the
//! folder: Back leads to where the search began, as long as nothing else
//! moved the cursor in between. IntelliJ notes every F3 and nothing of its
//! search bar.
//!
//! The place that a jump left is noted with its selection and goes with its
//! line through the edits of the text, also those of other windows and of
//! other programs. One near the last place noted takes its place; a jump
//! forgets the places in front. The places of a file whose tab closed wait
//! for it: Back opens the file again, and passes one that is gone or that
//! cannot be read. Each window has places of its own, which end with it.

use std::path::{Path, PathBuf};

use super::Workspace;
use super::search::edits_text;
use super::tree::moved_path;
use super::unread::Wanted;
use crate::frame::Viewport;
use crate::ui::{Binding, Command, Event, Key, MouseAction};
use crate::view::{Spot, TextView};

/// How many places are kept in each direction, as in IntelliJ.
const MOST: usize = 150;
/// Two places in one text with fewer lines than this between them are one,
/// as in IntelliJ.
const NEAR: usize = 4;

/// The file of a place.
#[derive(Clone, Debug, PartialEq, Eq)]
enum File {
    /// The one in the tab with this number.
    Open(u64),
    /// The file at this path, whose tab closed.
    Closed(PathBuf),
}

/// A place in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    file: File,
    spot: Spot,
}

impl Place {
    /// Whether the two are one place: near each other in one file. Both
    /// followed the text up to now.
    fn is_near(&self, other: &Self) -> bool {
        self.file == other.file && self.spot.line().abs_diff(other.spot.line()) < NEAR
    }
}

/// The places that Back and Forward go to.
#[derive(Debug, Default)]
pub(super) struct Jumps {
    /// Those behind, the next one last.
    back: Vec<Place>,
    /// Those in front, the next one last.
    forward: Vec<Place>,
    /// Where the cursor was before the event in hand, until it is judged.
    left: Option<Place>,
    /// Whether a search moved the cursor in the event in hand.
    searched: bool,
    /// Where the last search began, and where its last step left the cursor.
    search: Option<(Place, Place)>,
}

impl Jumps {
    /// Every place noted.
    fn places(&mut self) -> impl Iterator<Item = &mut Place> {
        let search = self.search.iter_mut();
        self.back
            .iter_mut()
            .chain(&mut self.forward)
            .chain(self.left.as_mut())
            .chain(search.flat_map(|(began, end)| [began, end]))
    }

    /// Notes that the event in hand moved the cursor as a step of a search.
    pub(super) const fn by_search(&mut self) {
        self.searched = true;
    }

    /// Notes that a step of a search moved the cursor from `place` just now. It
    /// can have been asked for in an event before the one in hand.
    pub(super) fn by_search_from(&mut self, place: Option<Place>) {
        self.by_search();
        if self.left.is_none() {
            self.left = place;
        }
    }

    /// The search bar closed: the next step is one of another search.
    pub(super) fn search_ended(&mut self) {
        self.search = None;
    }

    /// Tab `tab` with the text of `view` closed: its places wait in the file
    /// at `path`. Those in a text without a file lead nowhere from now on,
    /// and Back passes them. Without a `view` the text was never there, and
    /// the places are still those in the one before it.
    pub(super) fn closed(&mut self, tab: u64, path: Option<&Path>, view: Option<&TextView>) {
        let Some(path) = path else {
            return;
        };
        let file = File::Open(tab);
        for place in self.places().filter(|place| place.file == file) {
            if let Some(view) = view {
                view.follow(&mut place.spot);
            }
            place.file = File::Closed(path.to_path_buf());
        }
    }

    /// The file at `path` opened as tab `tab`: the places that wait for it
    /// are in that tab from now on.
    pub(super) fn opened(&mut self, tab: u64, path: &Path) {
        for place in self.places() {
            if matches!(&place.file, File::Closed(closed) if closed == path) {
                place.file = File::Open(tab);
            }
        }
    }

    /// The entry at `from` moved to `to`: the places of its closed files go
    /// along; those of open files need no path.
    pub(super) fn moved(&mut self, from: &Path, to: &Path) {
        for place in self.places() {
            if let File::Closed(path) = &mut place.file
                && let Some(moved) = moved_path(path, from, to)
            {
                *path = moved;
            }
        }
    }

    /// The folder at `root` went out of the window: nothing leads to its files any
    /// more, whose tabs have closed.
    pub(super) fn forget(&mut self, root: &Path) {
        let stays = |place: &Place| match &place.file {
            File::Open(_) => true,
            File::Closed(path) => !path.starts_with(root),
        };
        self.back.retain(stays);
        self.forward.retain(stays);
        self.left = self.left.take().filter(stays);
        self.search = None;
    }

    /// The places that Back or, `forward`, Forward goes to.
    const fn list(&mut self, forward: bool) -> &mut Vec<Place> {
        if forward {
            &mut self.forward
        } else {
            &mut self.back
        }
    }
}

/// Whether the user is behind `event`, which then can be a jump: with what
/// they do in the window, or with a file that they open from outside.
const fn is_users(event: &Event) -> bool {
    match event {
        Event::OpenPaths { .. } => true,
        Event::Mouse { action, .. } => matches!(action, MouseAction::Press { .. }),
        Event::Scroll { .. } => false,
        _ => event.is_input(),
    }
}

/// Whether `event`, which stayed in its file, leads through the text without
/// a jump, however far it goes: by the arrows or by pages, with a selection
/// that it extends, or by a command at the cursors.
fn goes_through(event: &Event) -> bool {
    match event {
        // The mark of macOS is a place to come back to, too.
        Event::Command(Command::Binding(binding)) => *binding != Binding::SwapWithMark,
        Event::Command(command) => edits_text(*command),
        Event::Key { key, modifiers } => {
            modifiers.shift
                || matches!(
                    key,
                    Key::Left
                        | Key::Right
                        | Key::Up
                        | Key::Down
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Escape
                )
        }
        Event::Mouse { modifiers, .. } => modifiers.shift,
        _ => false,
    }
}

impl Workspace {
    /// Where the cursor of the active tab is; the page of the settings has
    /// none, and neither has a text that is not read yet.
    pub(super) fn here(&self) -> Option<Place> {
        let tab = self.tabs.active()?;
        if tab.page.is_some() || tab.doc().unread.is_some() {
            return None;
        }
        Some(Place {
            file: File::Open(tab.id),
            spot: tab.doc_mut().view_of(tab.id).spot(),
        })
    }

    /// Moves `place` along with the changes its text had since it was taken;
    /// one in a file that is being read waits for its text.
    fn follow(&self, place: &mut Place) {
        if let File::Open(id) = place.file
            && let Some(tab) = self.tabs.iter().find(|tab| tab.id == id)
            && let doc = tab.doc()
            && doc.unread.is_none()
        {
            doc.view.follow(&mut place.spot);
        }
    }

    /// Whether the whole text is selected at `place`, as Select All leaves it.
    fn is_all(&self, place: &Place) -> bool {
        let mut tabs = self.tabs.iter();
        tabs.any(|tab| place.file == File::Open(tab.id) && tab.doc().view.is_all(&place.spot))
    }

    /// Notes where the cursor is before `event`, for [`Self::after_event`].
    pub(super) fn before_event(&mut self, event: &Event) {
        self.jumps.searched = false;
        self.jumps.left = if is_users(event) { self.here() } else { None };
    }

    /// Notes the place that the cursor left when `event` was a jump. What is
    /// chosen in a box is an event of its own within the one that chose it,
    /// and takes the place from it; so do Back and Forward.
    pub(super) fn after_event(&mut self, event: &Event) {
        let Some(mut left) = self.jumps.left.take() else {
            return;
        };
        let here = self.here();
        let same_file = here.as_ref().filter(|here| here.file == left.file);
        let edited = same_file.is_some_and(|here| here.spot.version() != left.spot.version());
        let searched = self.jumps.searched;
        if !searched && (edited || same_file.is_some() && goes_through(event)) {
            return;
        }
        self.follow(&mut left);
        if searched && let Some((mut began, mut end)) = self.jumps.search.take() {
            // The search goes on when nothing else moved the cursor since
            // its last step, whoever changed the text meanwhile.
            self.follow(&mut end);
            if end == left {
                self.follow(&mut began);
                left = began;
            }
        }
        // Select All leaves its place whatever the distance, so that it is
        // known after the next jump, which notes none within the text.
        let selects_all = matches!(event, Event::Command(Command::SelectAll));
        let is_within = here.as_ref().is_some_and(|here| here.file == left.file);
        let is_all = is_within && self.is_all(&left);
        let jumped = !is_all
            && here
                .as_ref()
                .is_none_or(|here| !here.is_near(&left) || selects_all && *here != left);
        if searched {
            self.jumps.search = here.map(|here| (left.clone(), here));
        }
        if jumped {
            if !searched {
                self.jumps.search = None;
            }
            self.note(left);
        }
    }

    /// Moves the places in the texts of the tabs along, and the cursors of
    /// the tabs, where a text's record of its changes does not reach back to
    /// them or soon may not. Texts changed, here or in another window, or
    /// opened, which is before their first edit.
    pub(super) fn keep_up(&mut self) {
        for tab in self.tabs.iter() {
            let mut doc = tab.doc_mut();
            if doc.unread.is_some() {
                continue;
            }
            doc.keep_up(tab.id);
            let file = File::Open(tab.id);
            for place in self.jumps.places().filter(|place| place.file == file) {
                doc.view.keep_spot(&mut place.spot);
            }
        }
    }

    /// Notes `place`, which a jump left, as the next one for Back.
    fn note(&mut self, place: Place) {
        self.jumps.forward.clear();
        if let Some(mut last) = self.jumps.back.pop() {
            self.follow(&mut last);
            if !last.is_near(&place) {
                self.jumps.back.push(last);
            }
        }
        self.jumps.back.push(place);
        if self.jumps.back.len() > MOST {
            self.jumps.back.remove(0);
        }
    }

    /// Back (Ctrl+Alt+Left, ⌘ [) and, `forward`, Forward (Ctrl+Alt+Right,
    /// ⌘ ]): goes to the next place in that direction that is not near the
    /// cursor and whose file still opens, and keeps the place it leaves for
    /// the way back. Returns whether the window changed.
    pub(super) fn travel(&mut self, forward: bool, viewport: &Viewport) -> bool {
        // This move is no jump, and it ends a search.
        self.jumps.left = None;
        self.jumps.search = None;
        let here = self.here();
        let mut near = Vec::new();
        while let Some(mut place) = self.jumps.list(forward).pop() {
            self.follow(&mut place);
            if here.as_ref().is_some_and(|here| here.is_near(&place)) {
                near.push(place);
                continue;
            }
            if !self.show_file(&place.file) {
                continue;
            }
            self.jumps.list(!forward).extend(here);
            self.show_wanted(Wanted::Spot(place.spot), viewport);
            return true;
        }
        // Without another place to go to, those near the cursor stay for
        // when it is elsewhere.
        near.reverse();
        *self.jumps.list(forward) = near;
        false
    }

    /// Activates the tab of `file`, or opens a closed one again. Returns
    /// whether the active tab shows it now.
    fn show_file(&mut self, file: &File) -> bool {
        match file {
            File::Open(id) => {
                let index = self.tabs.iter().position(|tab| tab.id == *id);
                if let Some(index) = index {
                    self.choose_tab(index);
                }
                index.is_some()
            }
            File::Closed(path) => self.show_path(path).is_ok(),
        }
    }
}

#[cfg(test)]
mod tests;
