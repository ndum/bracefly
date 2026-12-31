//! The place and the look of the boxes that lie over the window: the one at its
//! top centre, with a field and a list below it, and the list of a search
//! field; the choice of a row in such a list; and what every part of the window
//! has: the measures of a row in a list, an icon on a button, and the colours
//! of a scheme.

use super::bars::{List, strip_width};
use crate::frame::{Color, Fill, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::scroll::{Extent, Rest};
use crate::theme::schemes::Scheme;
use crate::ui::Key;

/// The most rows the list shows at once.
pub(super) const ROWS: usize = 12;
/// The width of the box in cells, at most.
const WIDTH: f32 = 72.0;

/// The height of a row of a list, in physical pixels: its text and the room
/// around it.
pub(super) fn row_height(viewport: &Viewport) -> f32 {
    viewport.interface.line_height + viewport.chrome.air
}

/// The row at `y`, from the top of a list that shows `rows` of them.
pub(super) fn row_at(y: f32, rows: usize, viewport: &Viewport) -> Option<usize> {
    if y < 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a row of the list, not negative"
    )]
    let row = (y / row_height(viewport)).floor() as usize;
    (row < rows).then_some(row)
}

/// How far below the top of a row the baseline of its text lies.
pub(super) fn text_in_row(viewport: &Viewport) -> f32 {
    (viewport.chrome.air / 2.0).round() + viewport.interface.ascent
}

/// The room of the icon of a file before its name.
pub(super) fn beside_icon(viewport: &Viewport) -> f32 {
    (viewport.chrome.icon * 1.4).round()
}

/// `icon` in the middle of `area`, `size` pixels wide and high.
pub(super) fn icon_in(area: &Rect, icon: Icon, size: f32, color: Color) -> Mark {
    let middle = |start: f32, length: f32| start + ((length - size) / 2.0).round();
    Mark {
        icon,
        x: middle(area.x, area.width),
        y: middle(area.y, area.height),
        size,
        color,
    }
}

/// Draws the ground of `scheme` with its text and six of its colours into the row of a
/// list that begins at `top` and whose texts end at `right`; returns where that begins.
pub(super) fn draw_colors(
    scheme: &Scheme,
    (right, top): (f32, f32),
    viewport: &Viewport,
    layer: &mut Layer,
) -> f32 {
    let row = row_height(viewport);
    let side = (row * 0.32).round().max(1.0);
    let gap = (side / 2.0).round().max(1.0);
    let height = side + 2.0 * gap;
    let [red, green, yellow, blue, magenta, cyan] =
        [1, 2, 3, 4, 5, 6].map(|at| scheme.numbered[at]);
    let colors = [scheme.text, red, green, yellow, blue, magenta, cyan];
    #[expect(clippy::cast_precision_loss, reason = "seven colours")]
    let width = colors.len() as f32 * (side + gap) + gap;
    let ground = Rect {
        x: (right - width).round(),
        y: top + ((row - height) / 2.0).round(),
        width,
        height,
    };
    let corner = viewport.chrome.corner.min(gap);
    layer.quads.push(Quad::round(ground, scheme.ground, corner));
    // The ground can be that of the list.
    let thin = viewport.scale.round().max(1.0);
    let edge = Quad::round(ground, viewport.palette().border, corner);
    layer.quads.push(edge.filled(Fill::Edge(thin)));
    let mut x = ground.x + gap;
    for color in colors {
        let area = Rect {
            x,
            y: ground.y + gap,
            width: side,
            height: side,
        };
        layer.quads.push(Quad::new(area, color));
        x += side + gap;
    }
    ground.x
}

/// Where the parts of a box are, in physical pixels.
pub(super) struct Places {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) padding: f32,
    /// The top of the first row of the list.
    pub(super) list_top: f32,
    /// How many rows the list shows.
    pub(super) rows: usize,
}

impl Places {
    /// The places of a box whose list has `count` rows, in `viewport`.
    pub(super) fn new(count: usize, viewport: &Viewport) -> Self {
        let font = viewport.interface;
        let (window_width, window_height) = (viewport.area().width, viewport.area().height);
        let cells = (window_width / font.cell_width - 4.0).clamp(20.0, WIDTH);
        let width = (cells * font.cell_width).round();
        let left = ((window_width - width) / 2.0).round();
        let top = (font.line_height / 2.0).round();
        let row = row_height(viewport);
        let padding = (4.0 * viewport.scale).round().max(viewport.chrome.inset);
        // The field is a row, too, with a line below it.
        let list_top = top + padding + row + padding;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small number of rows, not negative"
        )]
        let fits = ((window_height - list_top - padding) / row).max(0.0) as usize;
        let rows = count.min(ROWS).min(fits);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let height = list_top - top + rows as f32 * row + padding;
        Self {
            left,
            top,
            width,
            height,
            padding,
            list_top,
            rows,
        }
    }

    /// The places of a list of `count` rows without a field, as wide as `beside`
    /// and right below it, or above it where there is more room and below too
    /// little. It keeps between `top` and `bottom`.
    pub(super) fn beside(
        beside: &Rect,
        count: usize,
        (top, bottom): (f32, f32),
        viewport: &Viewport,
    ) -> Self {
        let line = row_height(viewport);
        let padding = (4.0 * viewport.scale).round();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small number of rows, not negative"
        )]
        let fits = |room: f32| ((room - 2.0 * padding) / line).max(0.0) as usize;
        let wanted = count.min(ROWS);
        let edge = beside.y + beside.height;
        let (below, above) = (fits(bottom - edge), fits(beside.y - top));
        let is_below = below >= wanted || below >= above;
        let rows = wanted.min(if is_below { below } else { above }).max(1);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let height = rows as f32 * line + 2.0 * padding;
        let top = if is_below { edge } else { beside.y - height };
        Self {
            left: beside.x,
            top,
            width: beside.width,
            height,
            padding,
            list_top: top + padding,
            rows,
        }
    }

    /// Whether the point `(x, y)` lies in the box.
    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.top + self.height).contains(&y)
    }

    /// The row of the list at `y`, counted from the first row shown.
    pub(super) fn row_at(&self, y: f32, viewport: &Viewport) -> Option<usize> {
        row_at(y - self.list_top, self.rows, viewport)
    }

    /// The top of the row `row` shown, counted from the first.
    pub(super) fn row_top(&self, row: usize, viewport: &Viewport) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let offset = row as f32 * row_height(viewport);
        self.list_top + offset
    }

    /// The left and right edges of the text in the box.
    pub(super) fn text_edges(&self, viewport: &Viewport) -> (f32, f32) {
        let room = self.padding + viewport.chrome.inset;
        (self.left + room, self.left + self.width - room)
    }

    /// The top of the text in the field.
    pub(super) fn field_top(&self, viewport: &Viewport) -> f32 {
        self.top + self.padding + (viewport.chrome.air / 2.0).round()
    }

    /// The right edge of the texts in the rows, which leave the strip of the
    /// scroll bar free: it shows under a text.
    pub(super) fn rows_end(&self, viewport: &Viewport) -> f32 {
        self.left + self.width - strip_width(viewport)
    }

    /// The box in the window.
    pub(super) const fn area(&self) -> Rect {
        Rect {
            x: self.left,
            y: self.top,
            width: self.width,
            height: self.height,
        }
    }

    /// The list with its scroll bar; `choice` says which of the `count` rows
    /// shows first.
    pub(super) fn list(&self, choice: Choice, count: usize, viewport: &Viewport) -> List {
        let end = self.row_top(self.rows, viewport);
        List {
            rows: Rect {
                y: self.list_top,
                height: end - self.list_top,
                ..self.area()
            },
            extent: choice.extent(count, self.rows),
        }
    }
}

/// Draws the box of `places` into `layer`.
pub(super) fn draw_frame(places: &Places, viewport: &Viewport, layer: &mut Layer) {
    draw_box(places.area(), viewport.chrome.radius, viewport, layer);
}

/// Draws a box over the window, whose corners have the radius `radius`: its
/// shadow, its edge and its ground.
pub(super) fn draw_box(area: Rect, radius: f32, viewport: &Viewport, layer: &mut Layer) {
    let palette = viewport.palette();
    let line = viewport.scale.round().max(1.0);
    if radius > 0.0 {
        let shadow = Rect {
            y: area.y + (radius * 0.6).round(),
            ..area
        };
        let fades = Fill::Shadow((radius * 1.8).round());
        layer
            .quads
            .push(Quad::round(shadow, palette.shadow, radius).filled(fades));
    }
    let edge = Rect {
        x: area.x - line,
        y: area.y - line,
        width: area.width + 2.0 * line,
        height: area.height + 2.0 * line,
    };
    layer
        .quads
        .push(Quad::round(edge, palette.border, radius + line));
    layer.quads.push(Quad::round(area, palette.panel, radius));
}

/// The chosen row of a list and the first row shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Choice {
    pub(super) chosen: usize,
    pub(super) first: usize,
    /// What the wheel scrolled besides whole rows.
    rest: Rest,
}

impl Choice {
    /// Row `chosen` of a list that shows its first row.
    pub(super) fn of(chosen: usize) -> Self {
        Self {
            chosen,
            ..Self::default()
        }
    }

    /// Keeps the last page full of a list of `count` rows, of which `shown`
    /// show, after the list became shorter or the window higher.
    pub(super) fn settle(&mut self, count: usize, shown: usize) {
        self.first = self.first.min(count.saturating_sub(shown));
    }

    /// Chooses row `row` of a list of `count` rows, kept in the `shown`
    /// rows.
    pub(super) fn choose(&mut self, row: usize, count: usize, shown: usize) {
        self.chosen = row.min(count.saturating_sub(1));
        if self.chosen < self.first {
            self.first = self.chosen;
        } else if shown > 0 && self.chosen >= self.first + shown {
            self.first = self.chosen + 1 - shown;
        }
    }

    /// Moves the choice by Up, Down, Page Up or Page Down; returns whether `key` is
    /// one of these.
    pub(super) fn key(&mut self, key: Key, count: usize, shown: usize) -> bool {
        let page = shown.max(2) - 1;
        let row = match key {
            Key::Up => self.chosen.saturating_sub(1),
            Key::Down => self.chosen + 1,
            Key::PageUp => self.chosen.saturating_sub(page),
            Key::PageDown => self.chosen + page,
            _ => return false,
        };
        self.choose(row, count, shown);
        true
    }

    /// Scrolls the list of `count` rows, of which `shown` show, by `rows`;
    /// returns whether it moved.
    pub(super) fn scroll(&mut self, rows: f32, count: usize, shown: usize) -> bool {
        let last = count.saturating_sub(shown);
        self.rest.scroll(&mut self.first, rows, last)
    }

    /// Has the row nearest to `place` at the top of the list of `count`
    /// rows, of which `shown` show, as the scroll bar does; returns whether
    /// it moved.
    pub(super) fn go(&mut self, place: f64, count: usize, shown: usize) -> bool {
        let last = count.saturating_sub(shown);
        self.rest.go(&mut self.first, place, last)
    }

    /// How far the list of `count` rows, of which `shown` show, is scrolled;
    /// `None` when all of them show.
    pub(super) fn extent(&self, count: usize, shown: usize) -> Option<Extent> {
        Extent::of_rows(self.first, shown, count)
    }
}

/// Marks the row `row` shown, counted from the first, as the chosen one.
pub(super) fn draw_chosen(places: &Places, row: usize, viewport: &Viewport, layer: &mut Layer) {
    let chrome = viewport.chrome;
    let area = Rect {
        x: places.left + chrome.inset,
        y: places.row_top(row, viewport),
        width: places.width - 2.0 * chrome.inset,
        height: row_height(viewport),
    };
    let color = viewport.palette().chosen;
    layer.quads.push(Quad::round(area, color, chrome.corner));
}
