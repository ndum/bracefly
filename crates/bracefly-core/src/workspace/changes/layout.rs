//! Where the parts of the view of the changes lie: the files at the top, the message
//! with its buttons below them, and the commits in what is left.

use crate::frame::{Rect, Viewport};
use crate::scroll::count;
use crate::workspace::fields::contains;
use crate::workspace::label;
use crate::workspace::overlay::row_height;

/// The room between two parts, the height of a button and the room beside its text, and
/// the room around the message, in pixels at 100 %, as all measures here.
const BETWEEN: f32 = 8.0;
const BUTTON: f32 = 28.0;
const BESIDE: f32 = 12.0;
const AROUND: f32 = 7.0;
/// The side of a box to tick.
const BOX: f32 = 14.0;
/// The fewest and the most lines that the message shows.
const LINES: (usize, usize) = (3, 8);
/// Which part of the rows the files have at most when there are commits to show, and
/// the rows that these get at least.
const SHARE: usize = 60;
const COMMITS: usize = 3;

/// The places, counted from the corner of the island, in physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout {
    /// The height of a row.
    pub(super) row: f32,
    /// The heading.
    pub(super) head: Rect,
    /// What the repository is in the middle of, with its buttons; without a height where
    /// that is nothing.
    pub(super) state: Rect,
    /// The rows of the files.
    pub(super) files: Rect,
    /// What stands above the message.
    pub(super) label: Rect,
    /// The field of the message, and the text in it.
    pub(super) field: Rect,
    pub(super) message: Rect,
    /// The row of the buttons.
    pub(super) buttons: Rect,
    /// What stands above the commits or the requests, and their rows.
    pub(super) log_head: Rect,
    pub(super) log: Rect,
}

/// What the layout depends on besides the window.
#[derive(Clone, Copy, Debug)]
pub(super) struct Contents {
    /// How many files there are, and lines of the message.
    pub(super) files: usize,
    pub(super) lines: usize,
    pub(super) has_state: bool,
    /// Whether two words stand above the commits, of which one brings the requests.
    pub(super) has_requests: bool,
    /// How wide the buttons for a commit are beside each other.
    pub(super) buttons: f32,
}

/// The view in an island that is `width` pixels wide.
pub(super) fn places(width: f32, contents: Contents, viewport: &Viewport) -> Layout {
    let scaled = |pixels: f32| (pixels * viewport.scale).round();
    let chrome = viewport.chrome;
    let row = row_height(viewport);
    let (left, inner) = (chrome.inset, (width - 2.0 * chrome.inset).max(0.0));
    let part = |y: f32, height: f32| Rect {
        x: left,
        y,
        width: inner,
        height,
    };
    #[expect(clippy::cast_precision_loss, reason = "a few rows and lines")]
    let of = |count: usize| count as f32;
    let head = part(0.0, chrome.head.max(row));
    let gap = scaled(BETWEEN);
    let button = scaled(BUTTON);
    let state = if contents.has_state {
        row + button + gap
    } else {
        0.0
    };
    let state = part(head.height, state);
    let lines = contents.lines.clamp(LINES.0, LINES.1);
    let line = viewport.interface.line_height;
    let field = of(lines).mul_add(line, 2.0 * scaled(AROUND));
    // In a narrow view one button stands below the other.
    let below = if contents.buttons > inner {
        gap + button
    } else {
        0.0
    };
    let words = if contents.has_requests {
        button + (gap / 2.0).round()
    } else {
        row
    };
    // The rows share what the parts of one height leave.
    let fixed = state.y + state.height + gap + row + field + gap + button + below + gap + words;
    let room = viewport.area().height - chrome.inset - fixed;
    let rows = count((room / row).max(0.0));
    let most = (rows * SHARE / 100).max(rows.saturating_sub(COMMITS.max(1)).min(1));
    let shown = contents.files.clamp(1, most.max(1));
    let files = part(state.y + state.height, of(shown) * row);
    let label = part(files.y + files.height + gap, row);
    let field = part(label.y + label.height, field);
    let around = scaled(AROUND);
    let message = Rect {
        x: field.x + around,
        y: field.y + around,
        width: (field.width - 2.0 * around).max(0.0),
        height: (field.height - 2.0 * around).max(0.0),
    };
    let buttons = part(field.y + field.height + gap, button + below);
    let log_head = part(
        buttons.y + buttons.height + gap,
        if contents.has_requests { button } else { row },
    );
    let top = buttons.y + buttons.height + gap + words;
    let left_over = (viewport.area().height - chrome.inset - top).max(0.0);
    let log = part(top, (left_over / row).floor() * row);
    Layout {
        row,
        head,
        state,
        files,
        label,
        field,
        message,
        buttons,
        log_head,
        log,
    }
}

impl Layout {
    /// The two words above the list, side by side.
    pub(super) fn words_of_log(&self) -> [Rect; 2] {
        let half = (self.log_head.width / 2.0).round();
        let word = |x: f32, width: f32| Rect {
            x,
            width,
            ..self.log_head
        };
        let left = self.log_head.x;
        [
            word(left, half),
            word(left + half, self.log_head.width - half),
        ]
    }

    /// How many files and how many commits show.
    pub(super) fn shown_files(&self) -> usize {
        count(self.files.height / self.row)
    }

    pub(super) fn shown_commits(&self) -> usize {
        count(self.log.height / self.row)
    }

    /// The area of row `index` of `list`, the files or the commits.
    pub(super) const fn row_of(&self, list: &Rect, index: usize) -> Rect {
        #[expect(clippy::cast_precision_loss, reason = "a row of a window")]
        let above = index as f32;
        Rect {
            y: above.mul_add(self.row, list.y),
            height: self.row,
            ..*list
        }
    }

    /// The row of `list` at the point `(x, y)`.
    pub(super) fn row_at(&self, list: &Rect, (x, y): (f32, f32)) -> Option<usize> {
        contains(list, x, y).then(|| count((y - list.y) / self.row))
    }

    /// The box to tick in the row `area`.
    pub(super) fn tick_in(area: &Rect, viewport: &Viewport) -> Rect {
        let side = (BOX * viewport.scale).round();
        Rect {
            x: area.x + viewport.chrome.inset,
            y: area.y + ((area.height - side) / 2.0).round(),
            width: side,
            height: side,
        }
    }

    /// The buttons of what the repository is in the middle of.
    pub(super) fn buttons_of_state(&self, viewport: &Viewport) -> Rect {
        Rect {
            y: self.state.y + self.row,
            height: (BUTTON * viewport.scale).round(),
            ..self.state
        }
    }

    /// How wide buttons with `texts` are beside each other.
    pub(super) fn width_of_buttons(texts: &[String], viewport: &Viewport) -> f32 {
        let (widths, gap) = widths(texts, viewport);
        #[expect(clippy::cast_precision_loss, reason = "a few buttons")]
        let between = gap * texts.len().saturating_sub(1) as f32;
        widths.iter().sum::<f32>() + between
    }

    /// Buttons with `texts` in `area`, from the left on or, with `at_end`, up to its right
    /// edge; one below the other where that is higher than one. One without enough room
    /// is as wide as is left.
    pub(super) fn buttons_in(
        area: &Rect,
        texts: &[String],
        at_end: bool,
        viewport: &Viewport,
    ) -> Vec<Rect> {
        let (widths, gap) = widths(texts, viewport);
        let height = (BUTTON * viewport.scale).round();
        let is_high = area.height > height;
        let height = height.min(area.height);
        let end = area.x + area.width;
        let mut x = if at_end {
            (end - Self::width_of_buttons(texts, viewport)).max(area.x)
        } else {
            area.x
        };
        let mut y = area.y;
        let place = |width: f32| {
            let own = Rect {
                x,
                y,
                width: width.min((end - x).max(0.0)),
                height,
            };
            if is_high {
                y += height + gap;
            } else {
                x += width + gap;
            }
            own
        };
        widths.into_iter().map(place).collect()
    }
}

/// How wide each button with one of `texts` is, and the room between two.
fn widths(texts: &[String], viewport: &Viewport) -> (Vec<f32>, f32) {
    let scaled = |pixels: f32| (pixels * viewport.scale).round();
    let font = &viewport.interface;
    let width = |text: &String| {
        let own = label::width(font, text) * font.cell_width;
        2.0f32.mul_add(scaled(BESIDE), own).ceil()
    };
    (texts.iter().map(width).collect(), scaled(BETWEEN))
}
