//! Where the parts of the page with the earlier states of a file lie: the list of
//! the times at the left, the row of buttons above the texts, what says which text
//! stands below, and the texts, beside each other or in one column.

use super::Kind;
use crate::frame::{Rect, Viewport};
use crate::leveled::Columns;
use crate::scroll::count;
use crate::workspace::fields::contains;
use crate::workspace::label;

/// The width from which both texts have a column of their own, in pixels at
/// 100 %, as all measures here. Each has room for about forty characters then.
const WIDE: f32 = 960.0;
/// The width of the list, where there is room and otherwise.
const TIMES: (f32, f32) = (188.0, 150.0);
/// The same of the list of the commits, whose rows say what each of them did.
const COMMITS: (f32, f32) = (300.0, 200.0);
/// The heights of the row of buttons, of the row below it and of a row of the
/// list.
const TOOLS: f32 = 40.0;
const HEADS: f32 = 26.0;
const STEP: f32 = 26.0;
/// The side of a small button, and the room between buttons.
const BUTTON: f32 = 28.0;
const BETWEEN: f32 = 4.0;
/// The width that a button with words has at least. One with less room is left out.
const WORDS: f32 = 72.0;
/// The strip between two columns, and the arrow in it that brings a place back.
const STRIP: f32 = 30.0;
const ARROW: (f32, f32) = (24.0, 19.0);
/// How far the parts stand from the edges.
const EDGE: f32 = 10.0;

/// How wide the list of a page with texts from where `kind` says is, in physical pixels.
pub(super) fn width_of_list(viewport: &Viewport, kind: Kind) -> f32 {
    let scaled = |pixels: f32| (pixels * viewport.scale).round();
    let width = viewport.area().width;
    let (when_wide, otherwise) = match kind {
        Kind::Local => TIMES,
        _ => COMMITS,
    };
    let list = scaled(if width >= scaled(WIDE) {
        when_wide
    } else {
        otherwise
    });
    list.min((width / 2.0).round())
}

/// The places, counted from the corner of the page, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub(super) columns: Columns,
    /// What stands above the list; without a height where that is nothing.
    pub(super) about: Rect,
    /// The list of the times, and the height of a row in it.
    pub(super) times: Rect,
    pub(super) step: f32,
    /// The row of buttons, and the buttons.
    pub(super) tools: Rect,
    pub(super) previous: Rect,
    pub(super) next: Rect,
    pub(super) whole: Rect,
    /// What says which text stands below.
    pub(super) heads: Rect,
    /// The rows of the texts with their numbers.
    pub(super) body: Rect,
    /// The height of such a row.
    pub(super) line: f32,
    /// Where the numbers of the lines of both texts end.
    pub(super) numbers: [f32; 2],
    /// Where the signs of one column stand.
    pub(super) signs: f32,
    /// The two texts. In one column they have the same place.
    pub(super) texts: [Rect; 2],
    /// The left edges of the arrows, and their size.
    arrows: (f32, (f32, f32)),
    /// The two columns with their numbers; the whole of the rows where there is
    /// one.
    halves: [Rect; 2],
}

impl Layout {
    /// The page in its part `viewport` of the window, with texts from where `kind`
    /// says and, unless it has none, a list with `rows` rows of text above it, with numbers that have as many digits
    /// as `digits` says, and with the label `whole` of the button that brings all of a
    /// text back, where there is one.
    pub(super) fn new(
        viewport: &Viewport,
        (kind, rows, has_list): (Kind, usize, bool),
        digits: [usize; 2],
        whole: Option<&str>,
    ) -> Self {
        let scaled = |pixels: f32| (pixels * viewport.scale).round();
        let Rect { width, height, .. } = viewport.area();
        let is_wide = width >= scaled(WIDE);
        let times = if has_list {
            width_of_list(viewport, kind)
        } else {
            0.0
        };
        let thin = viewport.scale.round().max(1.0);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let above = if rows > 0 {
            (rows as f32).mul_add(viewport.interface.line_height, 2.0 * scaled(EDGE))
        } else {
            0.0
        };
        let left = if has_list { times + thin } else { 0.0 };
        let right = (width - left).max(0.0);
        let tools = Rect {
            x: left,
            y: 0.0,
            width: right,
            height: scaled(TOOLS),
        };
        let button = |x: f32, width: f32| Rect {
            x: x.round(),
            y: ((tools.height - scaled(BUTTON)) / 2.0).round(),
            width,
            height: scaled(BUTTON),
        };
        let side = scaled(BUTTON);
        let previous = button(left + scaled(EDGE), side);
        let next = button(previous.x + side + scaled(BETWEEN), side);
        let font = &viewport.interface;
        let cells = whole.map_or(0.0, |whole| label::width(font, whole) + 3.0);
        let wished = (cells * font.cell_width).round();
        let from = next.x + side + scaled(EDGE);
        let end = width - scaled(EDGE);
        let wished = match end - from {
            room if room >= wished => wished,
            room if room >= scaled(WORDS) => room,
            _ => 0.0,
        };
        let whole = button(end - wished, wished);
        let heads = Rect {
            y: tools.height + thin,
            height: scaled(HEADS),
            ..tools
        };
        let top = heads.y + heads.height;
        let body = Rect {
            y: top,
            height: (height - top).max(0.0),
            ..tools
        };
        let cell = viewport.text.cell_width;
        let margin = scaled(8.0);
        #[expect(clippy::cast_precision_loss, reason = "a few digits")]
        let cells = digits.map(|digits| digits.max(2) as f32 * cell);
        let columns = if is_wide { Columns::Two } else { Columns::One };
        let half = ((right - scaled(STRIP)) / 2.0).floor().max(0.0);
        let halves = match columns {
            Columns::One => [body; 2],
            Columns::Two => {
                let second = left + half + scaled(STRIP);
                [(left, half), (second, (width - second).max(0.0))].map(|(x, width)| Rect {
                    x,
                    width,
                    ..body
                })
            }
        };
        let (numbers, signs, texts, arrows) = match columns {
            Columns::Two => {
                let numbers = [0, 1].map(|side: usize| halves[side].x + margin + cells[side]);
                let texts = [0, 1].map(|side: usize| {
                    let x = (numbers[side] + 2.0 * cell).round();
                    Rect {
                        x,
                        width: (halves[side].x + halves[side].width - x).max(0.0),
                        ..body
                    }
                });
                let arrows = left + half + ((scaled(STRIP) - scaled(ARROW.0)) / 2.0).round();
                (numbers, 0.0, texts, arrows)
            }
            Columns::One => {
                let first = left + margin + cells[0];
                let second = first + cell + cells[1];
                let signs = second + cell;
                let x = (signs + 2.0 * cell).round();
                let text = Rect {
                    x,
                    width: (width - x).max(0.0),
                    ..body
                };
                let arrows = (width - scaled(EDGE) - scaled(ARROW.0)).max(left);
                ([first, second], signs, [text; 2], arrows)
            }
        };
        Self {
            columns,
            about: Rect {
                x: 0.0,
                y: 0.0,
                width: times,
                height: above,
            },
            times: Rect {
                x: 0.0,
                y: above,
                width: times,
                height: (height - above).max(0.0),
            },
            step: scaled(STEP),
            tools,
            previous,
            next,
            whole,
            heads,
            body,
            line: viewport.text.line_height.max(1.0),
            numbers,
            signs,
            texts,
            arrows: (arrows, (scaled(ARROW.0), scaled(ARROW.1))),
            halves,
        }
    }

    /// The arrow in the row of the texts that begins at `top`.
    pub(super) fn arrow(&self, top: f32) -> Rect {
        let (x, (width, height)) = self.arrows;
        let height = height.min(self.line);
        Rect {
            x,
            y: top + ((self.line - height) / 2.0).round(),
            width,
            height,
        }
    }

    /// How many rows of the texts there is room for.
    pub(super) fn room(&self) -> f32 {
        self.body.height / self.line
    }

    /// How many rows of the list show whole.
    pub(super) fn listed(&self) -> usize {
        count(self.times.height / self.step)
    }

    /// The column of the text on `side` with its numbers; the whole of the rows
    /// where both share one.
    pub(super) const fn column(&self, side: usize) -> Rect {
        self.halves[side]
    }

    /// Whether the point `(x, y)` lies on the list of the times.
    pub(super) fn is_on_times(&self, x: f32, y: f32) -> bool {
        contains(&self.times, x, y)
    }
}
