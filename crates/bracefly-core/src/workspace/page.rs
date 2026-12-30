//! What a tab can show in the place of a text: the settings, what a file had before, a
//! request, and what is new with each version. Its document is empty then and counts as
//! no text, so that whatever works on a text leaves it alone.
//!
//! What the window does for each of them stands here: it draws the page, hands it
//! the mouse and the wheel, and moves what its scroll bars move. Where something
//! lies on a page and what a press does there, each page knows itself.

use super::document::Shared;
use super::fields::contains;
use super::sides::{Island, Side};
use super::{Keys, Workspace, earlier, request, settings_page};
use crate::frame::{Frame, Rect, Viewport};
use crate::scroll::Extent;
use crate::ui::{Event, MouseAction, Platform, PointerShape, Wheel};

/// A page.
#[derive(Debug)]
pub(super) enum Page {
    /// The settings.
    Settings(Box<settings_page::Page>),
    /// What a file had before.
    Earlier(Box<earlier::Page>),
    /// A request to take over a branch.
    Request(Box<request::Page>),
    /// What is new, with its text. All of it is a preview of that.
    News(Shared),
}

/// A part of a page that answers to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Settings(settings_page::Target),
    Earlier(earlier::Target),
    Request(request::Target),
}

/// What a scroll bar of a page moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// The list at its left edge.
    Beside,
    /// What it shows beside that, up and down.
    Down,
    /// The same sideways.
    Across,
}

impl Workspace {
    /// The page that shows on `side`.
    pub(super) fn page_on(&self, side: Side) -> Option<&Page> {
        self.tab_on(side)?.page.as_ref()
    }

    pub(super) fn page_mut_on(&mut self, side: Side) -> Option<&mut Page> {
        let index = self.tabs.shown(side)?;
        self.tabs[index].page.as_mut()
    }

    /// Where the page of a tab on `island` lies in the window, and its own
    /// viewport.
    pub(super) fn page_area_on(&self, island: &Island) -> Option<(Rect, Viewport)> {
        self.page_on(island.side)?;
        Some(self.area_below_bars(island))
    }

    /// The page on `side` as it lies in its part `view` of the window.
    pub(super) fn draw_page(&mut self, side: Side, view: &Viewport) -> Option<Frame> {
        match self.page_on(side)? {
            Page::Settings(page) => Some(page.draw(view, &self.around(side))),
            Page::Earlier(_) => self.draw_history(side, view),
            Page::Request(_) => self.draw_request(side, view),
            Page::News(_) => Some(Frame::default()),
        }
    }

    /// What lies at the point `at` of the page on `side`.
    pub(super) fn page_target_at(
        &self,
        side: Side,
        at: (f32, f32),
        view: &Viewport,
    ) -> Option<Target> {
        match self.page_on(side)? {
            Page::Settings(page) => {
                let target = page.target_at(at, view, &self.around(side));
                target.map(Target::Settings)
            }
            Page::Earlier(page) => {
                let target = page.target_at(at, view, self.language);
                target.map(Target::Earlier)
            }
            Page::Request(_) => {
                let target = self.request_target_on(side, at, view);
                target.map(Target::Request)
            }
            Page::News(_) => None,
        }
    }

    /// The shape of the pointer over it there.
    pub(super) fn page_shape(&self, side: Side, at: (f32, f32), view: &Viewport) -> PointerShape {
        let is_field = match (self.page_on(side), self.page_target_at(side, at, view)) {
            (Some(Page::Settings(page)), Some(Target::Settings(target))) => page.is_field(target),
            _ => false,
        };
        if is_field {
            PointerShape::Text
        } else {
            PointerShape::Arrow
        }
    }

    /// Hands `event` to the page of the active tab: the mouse over it and, while it
    /// has them, the keys. `None` for an event that is not the page's, otherwise
    /// whether anything changed.
    pub(super) fn page_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let (area, view) = self.page_area_on(&self.active_island(viewport))?;
        if matches!(self.page_on(self.tabs.side()), Some(Page::News(_))) {
            // What it answers to, its preview had before.
            return None;
        }
        let is_settings = self.page().is_some();
        match event {
            Event::Mouse {
                action,
                x,
                y,
                modifiers,
            } if contains(&area, *x, *y) => {
                let MouseAction::Press { .. } = action else {
                    return Some(false);
                };
                self.keys = Keys::Text;
                let at = (*x - area.x, *y - area.y);
                let target = self.page_target_at(self.tabs.side(), at, &view);
                Some(match target {
                    Some(Target::Earlier(target)) => self.press_in_history(target, &view, platform),
                    Some(Target::Request(target)) => self.press_in_request(target, &view, platform),
                    _ if is_settings => {
                        let target = match target {
                            Some(Target::Settings(target)) => Some(target),
                            _ => None,
                        };
                        let press = (at, modifiers.shift);
                        self.press_in_settings(target, press, (viewport, &view), platform)
                    }
                    _ => false,
                })
            }
            _ if self.keys != Keys::Text => None,
            _ if is_settings => self.settings_event(event, (viewport, &view), platform),
            Event::Key { key, modifiers }
                if self.request_on(self.tabs.side()).is_some()
                    && !modifiers.control
                    && !modifiers.alt =>
            {
                self.key_in_request(*key, &view, platform)
            }
            _ => {
                let (_, view) = self.comparison_on(&self.active_island(viewport));
                self.history_event(event, &view, platform)
            }
        }
    }

    /// The wheel over the page on `island`, at the point `(x, y)` of the window.
    /// `None` without a page, otherwise whether it moved.
    pub(super) fn scroll_page(
        &mut self,
        wheel: &Wheel,
        (x, y): (f32, f32),
        island: &Island,
    ) -> Option<bool> {
        let (area, view) = self.page_area_on(island)?;
        let at = (x - area.x, y - area.y);
        if self.request_on(island.side).is_some() {
            return self.scroll_request(island.side, wheel, at, &view);
        }
        let (around, language) = (self.around(island.side), self.language);
        Some(match self.page_mut_on(island.side)? {
            Page::Settings(page) => page.scroll(wheel, at, &view, &around),
            Page::Earlier(page) => page.scroll(wheel, at, &view, language),
            Page::Request(_) => false,
            Page::News(_) => return None,
        })
    }

    /// Where `way` of the page on `island` lies in the window, and how far it is
    /// when not all of it shows; `None` without such a page.
    pub(super) fn page_part(&self, way: Way, island: &Island) -> Option<(Rect, Option<Extent>)> {
        let page = self.page_on(island.side)?;
        let (area, view) = self.area_below_bars(island);
        let (own, extent) = match page {
            Page::Settings(page) => page.part(way, &view, &self.around(island.side))?,
            Page::Earlier(page) => page.part(way, &view, self.language),
            Page::Request(_) => self.part_of_request(island.side, way, &view)?,
            Page::News(_) => return None,
        };
        let own = Rect {
            x: area.x + own.x,
            y: area.y + own.y,
            ..own
        };
        Some((own, extent))
    }

    /// Scrolls `way` of the page on `side` to `place`, as its bar does; returns
    /// whether it moved.
    pub(super) fn scroll_page_to(
        &mut self,
        way: Way,
        place: f64,
        side: Side,
        view: &Viewport,
    ) -> bool {
        let (around, language) = (self.around(side), self.language);
        match self.page_mut_on(side) {
            Some(Page::Settings(page)) => page.scroll_to(way, place, view, &around),
            Some(Page::Earlier(page)) => page.scroll_to(way, place, view, language),
            Some(Page::Request(_)) => self.scroll_request_to(side, (way, place), view),
            Some(Page::News(_)) | None => false,
        }
    }
}
