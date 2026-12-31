//! The edges that the mouse can move: that between the file tree and the text,
//! that between the text and what lies below it, and that between two sides of
//! the text. A drag moves an edge, a double click puts it back where the window
//! has it by itself, and the session keeps them.
//!
//! What the user chose for the first two is kept in pixels at 100 %, so that it
//! looks the same on every screen. The two sides keep their shares of the
//! window. The parts keep to the room that there is when they are drawn, and
//! take what was chosen again once the window is large enough.

use super::Workspace;
use super::fields::contains;
use super::pointer::{Held, Spot};
use super::sides::{Side, WHOLE};
use crate::frame::{Layer, Quad, Rect, Viewport};
use crate::ui::PointerShape;

/// How far beside an edge the pointer still takes it, in pixels at 100 %.
const REACH: f32 = 3.0;

/// An edge that can be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    /// The right edge of the tree.
    Tree,
    /// The upper edge of what lies below the text.
    Lower,
    /// That between the two sides of the text.
    Sides,
}

impl Edge {
    /// The shape of the pointer over the edge.
    pub(super) const fn shape(self) -> PointerShape {
        match self {
            Self::Tree | Self::Sides => PointerShape::Columns,
            Self::Lower => PointerShape::Rows,
        }
    }
}

/// The sizes that the user chose; `None` for one that is left to the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sizes {
    /// The width of the tree, in pixels at 100 %.
    pub(super) tree: Option<u32>,
    /// The height of what lies below the text, in the same.
    pub(super) lower: Option<u32>,
    /// The share that the left one of two sides has, in ten-thousandths.
    pub(super) left: Option<u32>,
}

impl Sizes {
    const fn of_mut(&mut self, edge: Edge) -> &mut Option<u32> {
        match edge {
            Edge::Tree => &mut self.tree,
            Edge::Lower => &mut self.lower,
            Edge::Sides => &mut self.left,
        }
    }

    /// What was chosen for `edge`, in physical pixels, of which one of the kept
    /// numbers has `unit`.
    pub(super) fn chosen(mut self, edge: Edge, unit: f32) -> Option<f32> {
        #[expect(clippy::cast_precision_loss, reason = "sizes are far below 2^24")]
        self.of_mut(edge).map(|size| (size as f32 * unit).round())
    }
}

/// The edge that the main button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct HeldEdge {
    pub(super) edge: Edge,
    /// How far right of the edge or below it the pointer took it, in
    /// physical pixels.
    from: f32,
}

impl Workspace {
    /// The edge at the point `(x, y)` of the window; none under a box or a
    /// list that lies over it, and none in the status bar below them.
    pub(super) fn edge_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Edge> {
        let recall = self.recall_area(viewport);
        let is_covered = self.chooser.is_some()
            || self.dialog.is_some()
            || recall.is_some_and(|area| contains(&area, x, y));
        if is_covered || y >= viewport.area().height {
            return None;
        }
        let reach = (REACH * viewport.scale).round();
        // The gap between two islands belongs to the edge.
        let is_near = |place: f32, from: f32, to: f32| (from - reach..to + reach).contains(&place);
        let tree = self.tree_width(viewport);
        if tree > 0.0 && is_near(x, tree, self.beside_tree(viewport)) {
            return Some(Edge::Tree);
        }
        if self.tabs.has_two() {
            let left = self.island(Side::Left, viewport).area();
            let right = self.island(Side::Right, viewport).left;
            if y < left.height && is_near(x, left.x + left.width, right) {
                return Some(Edge::Sides);
            }
        }
        let lower = self.lower_area(viewport)?;
        let is_there = x >= lower.x && is_near(y, lower.y - viewport.chrome.gap, lower.y);
        is_there.then_some(Edge::Lower)
    }

    /// How large `edge` makes its part now, in physical pixels.
    fn size_at(&self, edge: Edge, viewport: &Viewport) -> f32 {
        match edge {
            Edge::Tree => self.tree_width(viewport),
            Edge::Lower => self.lower_height(viewport),
            Edge::Sides => self.width_of_left(viewport),
        }
    }

    /// The size that `edge` would give its part at the point `(x, y)`.
    fn size_to(&self, edge: Edge, (x, y): (f32, f32), viewport: &Viewport) -> f32 {
        let height = viewport.area().height;
        match edge {
            Edge::Tree => x,
            Edge::Lower => height - y,
            Edge::Sides => x - self.beside_tree(viewport),
        }
    }

    /// How many pixels one of the numbers has in which the size at `edge` is
    /// kept.
    fn unit(&self, edge: Edge, viewport: &Viewport) -> f32 {
        match edge {
            Edge::Tree | Edge::Lower => viewport.scale,
            Edge::Sides => self.room_for_sides(viewport).max(1.0) / WHOLE,
        }
    }

    /// Takes `edge` with a press at the point `at`, or puts it back with the
    /// second press of a double click. Returns whether it moved.
    pub(super) fn take_edge(
        &mut self,
        edge: Edge,
        at: (f32, f32),
        clicks: u32,
        viewport: &Viewport,
    ) -> bool {
        let size = self.size_at(edge, viewport);
        if clicks > 1 {
            *self.sizes.of_mut(edge) = None;
            return self.size_at(edge, viewport) != size;
        }
        let from = self.size_to(edge, at, viewport) - size;
        self.pointer.held = Some(Held::Edge(HeldEdge { edge, from }));
        false
    }

    /// Draws the line in the gap between two sides of the text, while the
    /// pointer is over it or holds it.
    pub(super) fn draw_gap(&self, viewport: &Viewport, layer: &mut Layer) {
        let is_held =
            matches!(self.pointer.held, Some(Held::Edge(held)) if held.edge == Edge::Sides);
        if !(self.tabs.has_two() && (is_held || self.pointer.is_on(Spot::Gap))) {
            return;
        }
        let left = self.island(Side::Left, viewport).area();
        let right = self.island(Side::Right, viewport).left;
        let width = (2.0 * viewport.scale).round().max(1.0);
        let middle = f32::midpoint(left.x + left.width, right);
        let line = Rect {
            x: (middle - width / 2.0).round(),
            width,
            ..left
        };
        let color = viewport.palette().rail_mark;
        layer.quads.push(Quad::new(line, color));
    }

    /// Moves the edge `held` with the pointer to the point `at`, as far as
    /// there is room; returns whether it moved.
    pub(super) fn drag_edge(
        &mut self,
        held: HeldEdge,
        at: (f32, f32),
        viewport: &Viewport,
    ) -> bool {
        let edge = held.edge;
        let (kept, before) = (self.sizes, self.size_at(edge, viewport));
        let wished = self.size_to(edge, at, viewport) - held.from;
        if wished == before {
            return false;
        }
        let unit = self.unit(edge, viewport);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a size of a window, not negative"
        )]
        let chosen = |size: f32| Some((size / unit).round().max(0.0) as u32);
        *self.sizes.of_mut(edge) = chosen(wished);
        // What the window has no room for was not chosen.
        let size = self.size_at(edge, viewport);
        *self.sizes.of_mut(edge) = chosen(size);
        if size == before {
            self.sizes = kept;
        }
        size != before
    }
}

#[cfg(test)]
mod tests;
