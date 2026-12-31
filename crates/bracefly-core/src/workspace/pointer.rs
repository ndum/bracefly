//! What the pointer of the mouse is over, and what its main button holds from a
//! press beside the text to the release. The text itself keeps what a press in
//! it began.

use std::time::Instant;

use super::Workspace;
use super::bars::{Part, Thumb};
use super::changes;
use super::dialog;
use super::edges::{Edge, HeldEdge};
use super::fields::contains;
use super::page;
use super::preview::Mode;
use super::rail::Button;
use super::running;
use super::selecting::HeldField;
use super::sides::Side;
use super::tabs::HeldTab;
use super::terminals;
use super::title::WindowButton;
use crate::frame::Viewport;
use crate::ui::{App, Event, MouseAction, Platform, PointerShape};

/// What the main button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Held {
    /// The thumb of a scroll bar.
    Thumb(Thumb),
    /// The edge of the tree or the panel.
    Edge(HeldEdge),
    /// A tab.
    Tab(HeldTab),
    /// The text of a field, in which it selects.
    Field(HeldField),
    /// The number of a line of the text, with the point of the press. A release
    /// there sets a breakpoint or takes it away.
    Number {
        /// The line, counted from zero.
        line: usize,
        /// Where the button went down.
        at: (f32, f32),
    },
}

/// What shows that the pointer is over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// A button of the rail.
    Rail(Button),
    /// A tab, by its place among all of them.
    Tab(usize),
    /// A row of the tree.
    Row(usize),
    /// The name of a menu in the title bar, by its place there.
    Menu(usize),
    /// A button of the window.
    Window(WindowButton),
    /// The tab of a terminal, by its place.
    Terminal(usize),
    /// A button beside those tabs.
    TerminalButton(terminals::Button),
    /// The name of what would start, or a button beside it.
    Start(running::StartPart),
    /// A part of the panel of the program that runs.
    Run(running::Target),
    /// The number of a line of the text on a side, on which a press sets a
    /// breakpoint or takes it away.
    Number(Side, usize),
    /// A part of the view of the changes.
    Changes(changes::Target),
    /// The bar beside lines of the text on a side that the last commit has
    /// otherwise, by the number of the place.
    Change(Side, usize),
    /// The gap between two sides of the text, which the mouse moves.
    Gap,
    /// A part of the page on a side.
    Page(Side, page::Target),
    /// A part of the open dialog.
    Dialog(dialog::Target),
    /// The button beside the tabs of a side that shows a text, its preview or both,
    /// and a link of a preview.
    Mode(Side, Mode),
    Link(Side, usize),
}

impl From<Button> for Spot {
    fn from(button: Button) -> Self {
        Self::Rail(button)
    }
}

/// The pointer in the window.
#[derive(Debug, Default)]
pub(super) struct Pointer {
    /// Where it is, in physical pixels from the top left corner of the
    /// window; `None` when it left the window. A drag leaves it where the
    /// button went down.
    pub(super) at: Option<(f32, f32)>,
    /// What the main button holds.
    pub(super) held: Option<Held>,
    /// Whether the last press was on a field, in which the next ones of a double or a
    /// triple click count.
    pub(super) is_in_field: bool,
    /// What it is over.
    spot: Option<Spot>,
}

impl Pointer {
    /// The line on `side` whose number it is over, where a press sets a
    /// breakpoint.
    pub(super) fn number_on(&self, side: Side) -> Option<usize> {
        match self.spot {
            Some(Spot::Number(own, line)) if own == side => Some(line),
            _ => None,
        }
    }

    /// The place on `side` whose bar beside the lines it is over.
    pub(super) fn change_on(&self, side: Side) -> Option<usize> {
        match self.spot {
            Some(Spot::Change(own, place)) if own == side => Some(place),
            _ => None,
        }
    }

    /// What it is over.
    pub(super) const fn spot(&self) -> Option<Spot> {
        self.spot
    }

    /// Whether it is over `spot`.
    pub(super) fn is_on(&self, spot: Spot) -> bool {
        self.spot == Some(spot)
    }
}

impl Workspace {
    /// What at the point `(x, y)` shows that the pointer is there; nothing
    /// behind an open box or list.
    fn spot_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Spot> {
        if y < 0.0 {
            return self.title_spot_at(x, y, viewport);
        }
        if self.dialog.is_some() {
            let target = self.dialog_part_at(x, y, viewport);
            return target.map(Spot::Dialog);
        }
        let recall = self.recall_area(viewport);
        if self.chooser.is_some() || recall.is_some_and(|area| contains(&area, x, y)) {
            return None;
        }
        if x < 0.0 {
            return self.rail_button_at(x, y, viewport).map(Spot::Rail);
        }
        if self.edge_at(x, y, viewport) == Some(Edge::Sides) {
            return Some(Spot::Gap);
        }
        if x < self.tree_width(viewport) {
            let row = || self.tree_row_at(y, viewport).map(Spot::Row);
            return self.changes_spot_at((x, y), viewport).or_else(row);
        }
        let start = self.start_part_beside_tabs(x, y, viewport);
        if let Some(part) = start {
            return Some(Spot::Start(part));
        }
        if let Some((island, mode)) = self.preview_button_at((x, y), viewport) {
            return Some(Spot::Mode(island.side, mode));
        }
        let tab = self.tab_at(x, y, viewport).map(Spot::Tab);
        tab.or_else(|| self.run_spot_at(x, y, viewport))
            .or_else(|| self.terminal_spot_at(x, y, viewport))
            .or_else(|| {
                let island = self.island_at(x, viewport);
                if self.is_on_preview((x, y), &island) {
                    let link = self.preview_link_at((x, y), &island)?;
                    return Some(Spot::Link(island.side, link));
                }
                let (area, view) = self.area_below_bars(&island);
                let on_page = contains(&area, x, y)
                    .then(|| self.page_target_at(island.side, (x - area.x, y - area.y), &view));
                if let Some(target) = on_page.flatten() {
                    return Some(Spot::Page(island.side, target));
                }
                if let Some(place) = self.change_at(&island, (x, y)) {
                    return Some(Spot::Change(island.side, place));
                }
                let line = self.numbered_at(&island, (x, y))?;
                Some(Spot::Number(island.side, line))
            })
    }

    /// Notes what the pointer is over now, which it can be without a move:
    /// the window changed below it. Returns whether something shows
    /// otherwise.
    pub(super) fn follow_pointer(&mut self, viewport: &Viewport) -> bool {
        let (over, on) = match (self.pointer.held, self.pointer.at) {
            (Some(Held::Thumb(thumb)), _) => (Some(thumb.bar.part()), Some(thumb.bar)),
            (Some(Held::Edge(_)), _) | (_, None) => (None, None),
            (_, Some((x, y))) => (self.part_at(x, y, viewport), self.bar_at(x, y, viewport)),
        };
        let free = self.pointer.at.filter(|_| self.pointer.held.is_none());
        let spot = free.and_then(|(x, y)| self.spot_at(x, y, viewport));
        let moved = std::mem::replace(&mut self.pointer.spot, spot) != spot;
        self.bars.enter(over, on, Instant::now()) | moved
    }

    /// The shape of the pointer at the point `(x, y)`: that of the
    /// text where a press puts a cursor or a caret, a double arrow where one
    /// takes an edge, and an arrow elsewhere, also over everything that waits
    /// behind an open box. What the button holds keeps its shape.
    pub(super) fn shape_at(&self, x: f32, y: f32, viewport: &Viewport) -> PointerShape {
        match self.pointer.held {
            Some(Held::Thumb(_) | Held::Tab(_) | Held::Number { .. }) => {
                return PointerShape::Arrow;
            }
            Some(Held::Edge(held)) => return held.edge.shape(),
            Some(Held::Field(_)) => return PointerShape::Text,
            None => {}
        }
        if self.dialog.is_some() {
            return self.dialog_shape(x, y, viewport);
        }
        if let Some(edge) = self.edge_at(x, y, viewport) {
            return edge.shape();
        }
        let part = self.part_at(x, y, viewport);
        if let Some(Part::Text(side) | Part::Beside(side)) = part
            && self.bar_at(x, y, viewport).is_none()
        {
            let island = self.island(side, viewport);
            if let Some((area, page)) = self.page_area_on(&island) {
                return self.page_shape(side, (x - area.x, y - area.y), &page);
            }
            let shape = self.text_area_on(&island).zip(self.tab_on(side));
            return shape.map_or(PointerShape::Arrow, |((area, text), tab)| {
                let mut doc = tab.doc_mut();
                let view = doc.view_of(tab.id);
                view.pointer_shape(x - area.x, y - area.y, &text)
            });
        }
        if let Some(Part::Preview(side)) = part
            && self.bar_at(x, y, viewport).is_none()
        {
            let link = self.preview_link_at((x, y), &self.island(side, viewport));
            return link.map_or(PointerShape::Arrow, |_| PointerShape::Link);
        }
        let is_over_text = match part {
            Some(Part::Chooser) => self.is_over_chooser_text(y, viewport),
            Some(Part::Lower) => self.is_over_lower_text(x, y, viewport),
            Some(Part::Tree) => self.is_over_name(y, viewport),
            Some(Part::Changes) => {
                return self.changes_shape((x, y), viewport);
            }
            None if self.chooser.is_none() => self.is_over_bar_text(x, y, viewport),
            _ => false,
        };
        if is_over_text {
            PointerShape::Text
        } else {
            PointerShape::Arrow
        }
    }

    /// The main button on an edge or a scroll bar, the drag of what it holds
    /// and every release; `None` for everything else, otherwise whether
    /// anything changed.
    pub(super) fn pointer_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Event::Mouse {
            action,
            x,
            y,
            modifiers,
        } = event
        else {
            return None;
        };
        let at = (*x, *y);
        match action {
            MouseAction::Press { clicks } => {
                self.pointer.at = Some(at);
                self.pointer.held = None;
                if let Some(edge) = self.edge_at(*x, *y, viewport) {
                    return Some(self.take_edge(edge, at, *clicks, viewport));
                }
                let bar = self.bar_at(*x, *y, viewport)?;
                Some(self.take_thumb(bar, *x, *y, viewport))
            }
            MouseAction::Drag => match self.pointer.held? {
                Held::Thumb(thumb) => Some(self.drag_thumb(thumb, at, viewport)),
                Held::Edge(edge) => Some(self.drag_edge(edge, at, viewport)),
                Held::Tab(tab) => Some(self.drag_tab(tab, at, Instant::now(), viewport)),
                Held::Field(field) => Some(self.drag_in_field(field, at, Instant::now(), viewport)),
                Held::Number { line, at: from } => {
                    let island = self.active_island(viewport);
                    if self.numbered_at(&island, at) == Some(line) {
                        return Some(false);
                    }
                    // It is no press on the number but one that selects.
                    self.pointer.held = None;
                    self.drag_from_number(from, at, viewport);
                    Some(true)
                }
            },
            MouseAction::Release => {
                self.pointer.at = Some(at);
                match self.pointer.held.take() {
                    Some(Held::Number { line, .. }) => {
                        let island = self.active_island(viewport);
                        let is_there = self.numbered_at(&island, at) == Some(line);
                        return Some(is_there && self.toggle_breakpoint(Some(line), platform));
                    }
                    Some(Held::Tab(held)) => return Some(self.drop_tab(held, viewport)),
                    _ => {}
                }
                // A selection stops in the tab where its drag began, though
                // another one or a box may have the mouse by now.
                for tab in self.tabs.iter() {
                    tab.doc_mut().view_of(tab.id).end_drag();
                }
                self.end_selecting();
                self.release_in_terminal(at, *modifiers, viewport, platform);
                Some(false)
            }
        }
    }
}
