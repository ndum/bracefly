//! The three buttons at the right end of the tabs that show the text of a file in
//! Markdown, its preview, or both.

use super::Mode;
use crate::access::{Part, Role};
use crate::frame::{Frame, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::workspace::Workspace;
use crate::workspace::fields::contains;
use crate::workspace::overlay::icon_in;
use crate::workspace::pointer::Spot;
use crate::workspace::sides::Island;

/// The width and the height of a button in pixels at 100 %, the gap between two, and
/// the side of its icon.
const WIDTH: f32 = 30.0;
const HEIGHT: f32 = 28.0;
const GAP: f32 = 2.0;
const ICON: f32 = 16.0;

/// The buttons, each with where it lies from the edge of its island on.
pub(in crate::workspace) type Buttons = [(Mode, Rect); 3];

/// The icon of the button for `mode`.
const fn icon_of(mode: Mode) -> Icon {
    match mode {
        Mode::Text => Icon::Lines,
        Mode::Both => Icon::Halves,
        Mode::Preview => Icon::Preview,
    }
}

impl Workspace {
    /// Where they lie in the row of tabs of `island`; `None` for a text without a
    /// preview, and where the tabs would keep less than half of the row.
    pub(in crate::workspace) fn preview_buttons(&self, island: &Island) -> Option<Buttons> {
        let index = self.tabs.shown(island.side)?;
        if !self.can_preview(index) {
            return None;
        }
        let viewport = &island.viewport;
        let whole = |pixels: f32| (pixels * viewport.scale).round();
        let (width, height, gap) = (whole(WIDTH), whole(HEIGHT), whole(GAP));
        let bar = Self::bar_height(viewport);
        let starter = self.starter_beside_tabs(island);
        let right = starter.map_or(viewport.area().width, |starter| starter.left());
        let right = right - viewport.chrome.gap.max(gap);
        let left = right - 3.0f32.mul_add(width, 2.0 * gap);
        if left < viewport.area().width / 2.0 {
            return None;
        }
        let height = height.min(bar);
        let mut x = left;
        let buttons = [Mode::Text, Mode::Both, Mode::Preview].map(|mode| {
            let area = Rect {
                x,
                y: ((bar - height) / 2.0).round(),
                width,
                height,
            };
            x += width + gap;
            (mode, area)
        });
        Some(buttons)
    }

    /// The one at the point `(x, y)` of the window, with the island whose row it is in.
    pub(in crate::workspace) fn preview_button_at(
        &self,
        (x, y): (f32, f32),
        viewport: &Viewport,
    ) -> Option<(Island, Mode)> {
        let island = self.island_at(x, viewport);
        let buttons = self.preview_buttons(&island)?;
        let mut buttons = buttons.into_iter();
        let (mode, _) = buttons.find(|(_, area)| contains(area, x - island.left, y))?;
        Some((island, mode))
    }

    /// Draws them into `frame`; the one of what shows is marked.
    pub(in crate::workspace) fn draw_preview_buttons(&self, island: &Island, frame: &mut Frame) {
        let Some(buttons) = self.preview_buttons(island) else {
            return;
        };
        let viewport = &island.viewport;
        let palette = viewport.palette();
        let corner = viewport.chrome.corner;
        let shown = self.mode_on(island.side);
        if viewport.describes {
            let buttons = buttons.iter().map(|(mode, area)| {
                let (english, german) = match mode {
                    Mode::Text => ("Text Only", "Nur Text"),
                    Mode::Both => ("Text and Preview", "Text und Vorschau"),
                    Mode::Preview => ("Preview Only", "Nur Vorschau"),
                };
                let own = Part::new(Role::Toggle, self.word(english, german), *area);
                own.on(*mode == shown).unnamed("")
            });
            frame.parts.extend(buttons);
        }
        for (mode, area) in buttons {
            let is_shown = mode == shown;
            let ground = if is_shown {
                Some(palette.chosen)
            } else {
                let is_under_pointer = self.pointer.is_on(Spot::Mode(island.side, mode));
                is_under_pointer.then_some(palette.hover)
            };
            if let Some(ground) = ground {
                frame.quads.push(Quad::round(area, ground, corner));
            }
            let color = if is_shown {
                palette.rail_mark
            } else {
                palette.dim
            };
            let size = (ICON * viewport.scale).round().min(area.height);
            frame.icons.push(icon_in(&area, icon_of(mode), size, color));
        }
    }
}
