//! A tab that the mouse drags to the other side of the text. Over a place for it
//! that is marked, and the name of its file goes along with the pointer; where
//! it is let go there, the tab stands on that side. With one side alone the
//! right half of the text is such a place: the second side begins with the tab.

use super::Workspace;
use super::fields::contains;
use super::label;
use super::overlay::{beside_icon, draw_box, row_height, text_in_row};
use super::pointer::Held;
use super::sides::Side;
use super::tabs::HeldTab;
use crate::access::{Part, Role};
use crate::frame::{Fill, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;

/// How far below and beside the pointer the name stands, how much room lies
/// around the marked place, and how thick the line around that is, in pixels at
/// 100 %.
const BESIDE: (f32, f32) = (12.0, 10.0);
const AROUND: f32 = 4.0;
const LINE: f32 = 2.0;
/// The opacity of the ground of that place, through which the text shows.
const VEIL: u8 = 0x24;
/// The room at both ends of a name, in cells.
const ROOM: f32 = 1.5;

/// A name in a small box over the window.
struct Sign<'a> {
    icon: Option<Icon>,
    name: &'a str,
}

impl Sign<'_> {
    fn width(&self, viewport: &Viewport) -> f32 {
        let font = &viewport.interface;
        let icon = self.icon.map_or(0.0, |_| beside_icon(viewport));
        ((label::width(font, self.name) + 2.0 * ROOM) * font.cell_width + icon).round()
    }

    /// Draws it into `layer` with its corner at the point `(x, y)`.
    fn draw(&self, (x, y): (f32, f32), viewport: &Viewport, layer: &mut Layer) {
        let palette = viewport.palette();
        let area = Rect {
            x: x.round(),
            y: y.round(),
            width: self.width(viewport),
            height: row_height(viewport),
        };
        draw_box(area, viewport.chrome.corner, viewport, layer);
        if viewport.describes {
            layer.parts.push(Part::new(Role::Label, self.name, area));
        }
        let mut left = area.x + (ROOM * viewport.interface.cell_width).round();
        if let Some(icon) = self.icon {
            let size = viewport.chrome.icon;
            layer.icons.push(Mark {
                icon,
                x: left,
                y: area.y + ((area.height - size) / 2.0).round(),
                size,
                color: palette.name,
            });
            left += beside_icon(viewport);
        }
        label::put(
            &mut layer.glyphs,
            &viewport.interface,
            self.name,
            left,
            area.y + text_in_row(viewport),
            palette.name,
            f32::MAX,
        );
    }
}

impl Workspace {
    /// Where tab `index` goes when it is let go at the point `(x, y)` of the
    /// window: the other side, and its place there. In the row of that it is the
    /// place under the pointer, and below the row the one behind the tab that
    /// shows. `None` where it stays in its own row.
    pub(super) fn landing(
        &self,
        index: usize,
        (x, y): (f32, f32),
        viewport: &Viewport,
    ) -> Option<(Side, usize)> {
        let island = self.island_at(x, viewport);
        if !contains(&island.area(), x, y) {
            return None;
        }
        let is_in_row = y < Self::bar_height(viewport);
        if !self.tabs.has_two() {
            let area = self.right_half(viewport);
            let can_go = self.tabs.len() > 1 || self.can_open_beside();
            return (x >= area.x && !is_in_row && can_go).then_some((Side::Right, 0));
        }
        // The keys can have gone to the other side meanwhile, as by F6.
        if island.side == self.tabs.side_of(index) {
            return None;
        }
        let place = if is_in_row {
            self.place_in_row(&island, x)
        } else {
            self.behind_shown(island.side)
        };
        Some((island.side, place))
    }

    /// The right half of the only island of the text.
    fn right_half(&self, viewport: &Viewport) -> Rect {
        let island = self.island(Side::Left, viewport).area();
        let half = (island.width / 2.0).round();
        Rect {
            x: island.x + half,
            width: island.width - half,
            ..island
        }
    }

    /// Lets go of the tab `held`; returns whether the window changed.
    pub(super) fn drop_tab(&mut self, held: HeldTab, viewport: &Viewport) -> bool {
        let Some(at) = held.over else {
            return false;
        };
        if let Some(index) = self.place_of_tab(held.id)
            && let Some((_, place)) = self.landing(index, at, viewport)
        {
            self.move_tab(index, place);
        }
        // The mark and the name go in any case.
        true
    }

    /// Draws the place for the held tab on the other side, and its name beside
    /// the pointer, while that is over the place.
    pub(super) fn draw_held_tab(&self, viewport: &Viewport, layer: &mut Layer) {
        let Some(Held::Tab(HeldTab {
            id, over: Some(at), ..
        })) = self.pointer.held
        else {
            return;
        };
        let Some(index) = self.place_of_tab(id) else {
            return;
        };
        let Some((side, _)) = self.landing(index, at, viewport) else {
            return;
        };
        let scaled = |pixels: f32| (pixels * viewport.scale).round();
        let whole = if self.tabs.has_two() {
            self.island(side, viewport).area()
        } else {
            self.right_half(viewport)
        };
        let (bar, around) = (Self::bar_height(viewport), scaled(AROUND));
        let place = Rect {
            x: whole.x + around,
            y: whole.y + bar,
            width: (whole.width - 2.0 * around).max(0.0),
            height: (whole.height - bar - around).max(0.0),
        };
        let (color, radius) = (viewport.palette().rail_mark, viewport.chrome.radius);
        let ground = Quad::round(place, color.with_alpha(VEIL), radius);
        let line = Quad::round(place, color, radius).filled(Fill::Edge(scaled(LINE)));
        layer.quads.extend([ground, line]);
        let here = Sign {
            icon: None,
            name: &self.language.pick("Move Here", "Hierher verschieben"),
        };
        let middle = (
            place.x + (place.width - here.width(viewport)) / 2.0,
            place.y + (place.height - row_height(viewport)) / 2.0,
        );
        here.draw(middle, viewport, layer);
        let tab = &self.tabs[index];
        let name = tab.name(self.language);
        let sign = Sign {
            icon: Some(tab.icon(&name)),
            name: &name,
        };
        let beside = (at.0 + scaled(BESIDE.0), at.1 + scaled(BESIDE.1));
        sign.draw(beside, viewport, layer);
    }
}
