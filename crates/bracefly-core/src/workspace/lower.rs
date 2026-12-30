//! What lies below the text: one part at a time, the panel of the folder search,
//! the terminals or the program that runs, with one height for all of them.
//!
//! Which part shows stands in one place, so that two never lie over each
//! other, and so does what the parts have in common for the rest of the
//! window: their place, their list with its scroll bar and the keys. A further
//! part needs a variant of [`Lower`] and its arm in each function here.

use super::bars::List;
use super::{Keys, Workspace};
use crate::frame::{Frame, Rect, Viewport};
use crate::view::Scroll;

/// A part that can show below the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lower {
    /// The panel of the folder search.
    Search,
    /// The terminals.
    Terminals,
    /// The program that runs or is debugged.
    Run,
}

impl Workspace {
    /// Whether `part` shows, where there is room for it.
    pub(super) fn shows(&self, part: Lower) -> bool {
        self.lower == Some(part)
    }

    /// Whether `part` shows and has the keys.
    pub(super) fn is_in(&self, part: Lower) -> bool {
        self.keys == Keys::Lower && self.shows(part)
    }

    /// Shows `part` in the place of the one that does now. Whoever has the keys
    /// keeps them, unless it goes.
    pub(super) fn show_lower(&mut self, part: Lower) {
        if !self.shows(part) {
            self.hide_lower();
            self.lower = Some(part);
            self.follow_page_of_run();
        }
    }

    /// Gives the keys to what shows below the text. The search bar of the text
    /// gives them up for good, so that they go to the text afterwards.
    pub(super) fn enter_lower(&mut self) {
        self.leave_search();
        self.keys = Keys::Lower;
    }

    /// Hides what shows below the text, and gives its keys to the text;
    /// returns whether anything did.
    pub(super) fn hide_lower(&mut self) -> bool {
        match self.lower {
            Some(Lower::Search) => self.leave_panel(),
            Some(Lower::Terminals | Lower::Run) => self.terminals.let_go(),
            None => return false,
        }
        self.lower = None;
        self.follow_page_of_run();
        if self.keys == Keys::Lower {
            self.keys = Keys::Text;
        }
        true
    }

    /// How high it is, in physical pixels; zero without one or without room for
    /// it.
    pub(super) fn lower_height(&self, viewport: &Viewport) -> f32 {
        self.lower_area(viewport).map_or(0.0, |area| area.height)
    }

    /// Where it lies; `None` while there is none.
    pub(super) fn lower_area(&self, viewport: &Viewport) -> Option<Rect> {
        match self.lower? {
            Lower::Search => self.panel_area(viewport),
            Lower::Terminals => self.terminal_area(viewport),
            Lower::Run => self.lower_island(viewport).map(|(_, area)| area),
        }
    }

    /// Its list with the scroll bar.
    pub(super) fn lower_list(&self, viewport: &Viewport) -> Option<List> {
        match self.lower? {
            Lower::Search => self.panel_list(viewport),
            Lower::Terminals => self.terminal_list(viewport),
            Lower::Run => self.run_list(viewport),
        }
    }

    /// How far that is scrolled, with a number that tells one list from
    /// another.
    pub(super) fn lower_scroll(&self) -> Option<(u64, Scroll)> {
        let (number, first) = match self.lower? {
            Lower::Search => (0, self.panel_first()),
            Lower::Terminals => self.terminal_scroll()?,
            Lower::Run => self.run_scroll()?,
        };
        Some((number, Scroll::at(first, 0)))
    }

    /// Scrolls it to the row nearest to `place`; returns whether it moved.
    pub(super) fn scroll_lower_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        match self.lower {
            Some(Lower::Search) => self.scroll_panel_to(place, viewport),
            Some(Lower::Terminals) => self.scroll_terminal_to(place),
            Some(Lower::Run) => self.scroll_run_to(place, viewport),
            None => false,
        }
    }

    /// Whether the point `(x, y)` of the window lies over text in it where a
    /// press puts a caret or begins a selection.
    pub(super) fn is_over_lower_text(&self, x: f32, y: f32, viewport: &Viewport) -> bool {
        match self.lower {
            Some(Lower::Search) => self.is_over_panel_text(x, y, viewport),
            Some(Lower::Terminals) => self.is_over_terminal_text(x, y, viewport),
            Some(Lower::Run) => self.shows_output() && self.is_over_terminal_text(x, y, viewport),
            None => false,
        }
    }

    /// Draws it into `frame`, whose places count from the edge of the tree.
    pub(super) fn draw_lower(&mut self, viewport: &Viewport, frame: &mut Frame) {
        match self.lower {
            Some(Lower::Search) => self.draw_panel(viewport, frame),
            Some(Lower::Terminals) => self.draw_terminal(viewport, frame),
            Some(Lower::Run) => self.draw_run(viewport, frame),
            None => {}
        }
    }
}
