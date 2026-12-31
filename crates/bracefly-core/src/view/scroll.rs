//! Where the window stands in the text: the row at its top, a line or with
//! wrapping a part of one ([`super::rows`]), and the cell at its left edge,
//! each with the part of it that is scrolled out of sight. The wheel and the
//! fingers move it by parts of a row, the commands and the keys to whole rows,
//! and what a key or an edit does to the cursor takes the window along, so that
//! the cursor keeps a row and three cells from its edge. A press of the mouse
//! moves nothing, and a drag beyond the edge scrolls on that way until the
//! pointer comes back or the button goes up. The scroll bars go as far as the
//! wheel does. While long lines are wrapped, nothing goes sideways.

use std::ops::Range;
use std::time::{Duration, Instant};

use super::rows::{Row, Rows};
use super::{TextView, Unit};
use crate::frame::{Rect, Viewport};
use crate::rope::Rope;
use crate::scroll::{Extent, Offset, count, split};
use crate::ui::{Command, Wheel};

/// The rows above and below the cursor that show with it.
const ROWS_AROUND: usize = 1;
/// The cells left and right of the cursor that show with it.
const CELLS_AROUND: usize = 3;
/// How many cells of the lines that show are measured for the lower scroll
/// bar in a frame, and of each line at least. The first part of a longer line
/// stands for the rest of it.
const MEASURED: usize = 16 * 1024;
const LEAST_MEASURED: usize = 256;
/// The time between two steps of a drag beyond the edge. A step goes to the
/// line and the cell under the pointer, as if the text went on out there, so
/// the window scrolls the faster the further out the pointer is.
const PACE: Duration = Duration::from_millis(50);

/// Where a window stands in its text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scroll {
    /// The line at the top of the window, counted from zero.
    line: usize,
    /// Where in that line the row at the top starts, in bytes; it counts only
    /// while long lines are wrapped. In a window of another width the row
    /// with this byte is at the top, so that the way back is exact.
    row: usize,
    /// The part of the row at the top that is out of sight, at least zero and
    /// less than one.
    part: f32,
    /// The cells left of the window; they count only while long lines are not
    /// wrapped.
    left: Offset,
}

impl Scroll {
    /// The start of `line`, or with wrapping of its row with byte `row`, all
    /// of it in sight.
    pub(crate) const fn at(line: usize, row: usize) -> Self {
        Self {
            line,
            row,
            part: 0.0,
            left: Offset::at(0),
        }
    }

    /// How far a page of rows of its own is scrolled, `down` and `across`.
    pub(crate) const fn of(down: Offset, across: Offset) -> Self {
        Self {
            line: down.whole,
            row: 0,
            part: down.part,
            left: across,
        }
    }

    /// The line at the top of the window, counted from zero.
    pub(crate) const fn first_line(&self) -> usize {
        self.line
    }

    /// Where in that line the row at the top starts, in bytes.
    pub(crate) const fn first_row(&self) -> usize {
        self.row
    }

    /// How far the window is scrolled down.
    pub(crate) const fn down(self) -> Self {
        Self {
            left: Offset::at(0),
            ..self
        }
    }

    /// How far it is scrolled to the right.
    pub(crate) const fn across(self) -> Self {
        Self {
            left: self.left,
            ..Self::at(0, 0)
        }
    }

    /// How many lines the window is scrolled down, without the rows of a
    /// wrapped one, and how many cells to the right.
    #[cfg(test)]
    pub(crate) fn places(&self) -> (f64, f64) {
        let down = Offset {
            whole: self.line,
            part: self.part,
        };
        (down.place(), self.left.place())
    }

    /// Has the row of `text` with byte `at` at the top, as much of it cut off
    /// as of the one that is there now: the row moved in the text, and the
    /// window goes with it.
    pub(super) fn follow(&mut self, text: &Rope, at: usize) {
        self.line = text.byte_to_line(at);
        self.row = at - text.line_to_byte(self.line);
    }
}

/// A drag of the mouse whose pointer is beyond the edge of the window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Beyond {
    /// Where the pointer is, in physical pixels of the window.
    at: (f32, f32),
    /// When the window scrolls on.
    due: Instant,
}

impl TextView {
    /// The line at the top of the window, counted from zero.
    #[cfg(test)]
    pub(crate) const fn first_line(&self) -> usize {
        self.scroll.first_line()
    }

    /// Where the window stands.
    pub(crate) const fn scrolled(&self) -> Scroll {
        self.scroll
    }

    /// Has `line` at the top of the window.
    #[cfg(test)]
    pub(crate) const fn scroll_to_line(&mut self, line: usize) {
        self.scroll = Scroll::at(line, 0);
    }

    /// The row at the top of the window and the part of it that is out of
    /// sight. In a window that would stand beyond the text it is the last
    /// one, of which no part can be out of sight.
    fn top(&self, rows: &Rows<'_>) -> (Row, Offset) {
        let line = self.scroll.line.min(self.text.len_lines() - 1);
        let row = rows.on_line(line, self.text.line_to_byte(line) + self.scroll.row);
        let part = if rows.is_last(&row) {
            0.0
        } else {
            self.scroll.part
        };
        (row, Offset { whole: 0, part })
    }

    /// Has `row` at the top of the window, with `part` of it out of sight.
    const fn stand(&mut self, row: &Row, part: f32) {
        self.scroll.line = row.line;
        self.scroll.row = row.bytes.start - row.line_start;
        self.scroll.part = part;
    }

    /// The place in the text that stands at the top of the window, in lines and parts
    /// of one, where a wrapped line is as long as its letters are many.
    #[expect(
        clippy::cast_precision_loss,
        reason = "lines and bytes are far below 2^52"
    )]
    pub(crate) fn place_at_top(&self, viewport: &Viewport) -> f64 {
        let rows = self.rows(viewport);
        let (row, offset) = self.top(&rows);
        let line = self.content(row.line);
        let before = (row.bytes.start - line.start) as f64;
        let own = row.bytes.len() as f64;
        let part = f64::from(offset.part);
        let part = if line.is_empty() {
            part
        } else {
            own.mul_add(part, before) / line.len() as f64
        };
        row.line as f64 + part.min(1.0)
    }

    /// Has the place `place` of the text at the top of the window, in lines and parts of
    /// one, as [`Self::place_at_top`] tells it.
    pub(crate) fn stand_at_place(&mut self, place: f64, viewport: &Viewport) {
        let (line, part) = split(place.max(0.0));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a line, never less than zero"
        )]
        let line = (line as usize).min(self.text.len_lines() - 1);
        let content = self.content(line);
        #[expect(clippy::cast_precision_loss, reason = "bytes are far below 2^52")]
        let way = f64::from(part) * content.len() as f64;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a byte of the line"
        )]
        let at = content.start + way as usize;
        let rows = self.rows(viewport);
        let row = rows.on_line(line, at);
        #[expect(clippy::cast_precision_loss, reason = "bytes are far below 2^52")]
        let (before, own) = (
            (row.bytes.start - content.start) as f64,
            row.bytes.len() as f64,
        );
        let within = if own > 0.0 {
            (way - before) / own
        } else {
            f64::from(part)
        };
        let is_last = rows.is_last(&row);
        #[expect(clippy::cast_possible_truncation, reason = "a part of one")]
        let within = if is_last {
            0.0
        } else {
            within.clamp(0.0, 0.999) as f32
        };
        self.stand(&row, within);
    }

    /// The byte that `scroll` has at the top of the window: the start of a
    /// line, or with wrapping one of the row there. The line can be another
    /// one since, with a character over the byte where the row began.
    pub(super) fn top_of(&self, scroll: &Scroll) -> usize {
        let line = scroll.line.min(self.text.len_lines() - 1);
        let content = self.content(line);
        if self.wraps() {
            let at = content.start.saturating_add(scroll.row);
            self.text.floor_char_boundary(at.min(content.end))
        } else {
            content.start
        }
    }

    /// The byte at the top of the window, as [`Self::top_of`].
    pub(super) fn top_byte(&self) -> usize {
        self.top_of(&self.scroll)
    }

    /// The window's room for rows, with the part of the last one.
    fn room_for_rows(viewport: &Viewport) -> f32 {
        if viewport.text.line_height <= 0.0 {
            return 1.0;
        }
        let height = viewport.area().height;
        height / viewport.text.line_height
    }

    /// The window's room for the cells of the text, with the part of the
    /// last one.
    fn room_for_cells(&self, viewport: &Viewport) -> f32 {
        if viewport.text.cell_width <= 0.0 {
            return 1.0;
        }
        let width = viewport.area().width;
        ((width - self.text_left(viewport)) / viewport.text.cell_width).max(0.0)
    }

    /// The number of cells that fit beside the line numbers entirely.
    pub(super) fn whole_cells(&self, viewport: &Viewport) -> usize {
        count(self.room_for_cells(viewport))
    }

    /// The number of rows that fit into the window entirely, at least one.
    pub(super) fn page(viewport: &Viewport) -> usize {
        count(Self::room_for_rows(viewport)).max(1)
    }

    /// How many rows the Page keys go: one of the page before stays.
    pub(super) fn page_step(viewport: &Viewport) -> usize {
        Self::page(viewport).saturating_sub(1).max(1)
    }

    /// The rows of which at least a part shows, each with its top edge in
    /// physical pixels from that of the window; never none, also in a window
    /// without height and in one that would stand beyond the text.
    pub(super) fn shown_rows(&self, viewport: &Viewport) -> impl Iterator<Item = (Row, f32)> {
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let shown = offset.shown_in(Self::room_for_rows(viewport)).len().max(1);
        let height = viewport.text.line_height;
        let cut = Self::cut(offset, viewport);
        rows.from(&top)
            .take(shown)
            .enumerate()
            .map(move |(index, row)| {
                #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
                let above = index as f32;
                (row, above * height - cut)
            })
    }

    /// How far the window is scrolled to the right.
    fn left(&self) -> Offset {
        if self.wraps() {
            Offset::at(0)
        } else {
            self.scroll.left
        }
    }

    /// The cells of which at least a part shows, and one more, because the
    /// text stands on whole pixels.
    pub(super) fn shown_cells(&self, viewport: &Viewport) -> Range<usize> {
        let shown = self.left().shown_in(self.room_for_cells(viewport));
        shown.start..shown.end + 1
    }

    /// How much is cut off of the row at the top, of which the part of
    /// `offset` is out of sight, in whole pixels.
    fn cut(offset: Offset, viewport: &Viewport) -> f32 {
        (offset.part * viewport.text.line_height).round()
    }

    /// How far the text is moved to the left, in whole pixels.
    pub(super) fn shift(&self, viewport: &Viewport) -> f64 {
        (self.left().place() * f64::from(viewport.text.cell_width)).round()
    }

    /// Whether the start of the lines is out of sight.
    pub(super) fn is_shifted(&self) -> bool {
        self.left() > Offset::at(0)
    }

    /// Scrolls so that the cursor shows, a row and three cells from the edge
    /// where the window has room for that. While an action runs for each
    /// cursor, the window waits for its end.
    pub(crate) fn reveal(&mut self, viewport: &Viewport) {
        if self.still {
            return;
        }
        self.bring_row(ROWS_AROUND, viewport);
        if !self.wraps() {
            let cell = self.column_of(self.cursor);
            self.show_cells(cell, cell, viewport);
        }
    }

    /// Whether the row with the cursor shows, or a part of it.
    pub(crate) fn shows_cursor(&self, viewport: &Viewport) -> bool {
        let mut rows = self.shown_rows(viewport);
        rows.any(|(row, _)| (row.bytes.start..=row.bytes.end).contains(&self.cursor))
    }

    /// Where a drag at the point `(x, y)` leads when it is beyond the edge of
    /// the window. The outermost pixels belong to the edge, because in a
    /// window that fills the screen the pointer goes no further, and
    /// sideways the pointer counts as a line further out, so that the window
    /// goes as fast there as up and down.
    fn beyond_edge(&self, (x, y): (f32, f32), viewport: &Viewport) -> Option<(f32, f32)> {
        let Rect { width, height, .. } = viewport.area();
        let further = viewport.text.line_height;
        let across = if x >= width - 1.0 {
            Some(x.max(width) + further)
        } else {
            (x < self.text_left(viewport)).then_some(x - further)
        };
        let down = if y >= height - 1.0 {
            Some(y.max(height))
        } else {
            (y < 0.0).then_some(y)
        };
        (across.is_some() || down.is_some()).then(|| (across.unwrap_or(x), down.unwrap_or(y)))
    }

    /// Follows a drag of the mouse to the point `at` at the time `now`: over
    /// the text the selection goes there, and beyond the edge the window
    /// scrolls on at its own pace, however often the pointer moves. Returns
    /// whether anything changed.
    pub(super) fn drag_to(&mut self, at: (f32, f32), now: Instant, viewport: &Viewport) -> bool {
        let Some(beyond) = self.beyond_edge(at, viewport) else {
            self.beyond = None;
            return self.select_to(at, viewport);
        };
        if let Some(waiting) = &mut self.beyond
            && waiting.due > now
        {
            waiting.at = at;
            return false;
        }
        let scroll = self.scroll;
        let changed = self.select_to(beyond, viewport);
        // Where the window has nowhere to go, as at the end of the text or
        // over the line numbers, the selection follows every move at once.
        self.beyond = (self.scroll != scroll).then_some(Beyond {
            at,
            due: now + PACE,
        });
        changed
    }

    /// Goes on with a drag beyond the edge when it is time, at `now`;
    /// returns whether anything changed.
    pub(crate) fn drag_on(&mut self, now: Instant, viewport: &Viewport) -> bool {
        match self.beyond {
            Some(Beyond { at, due }) if due <= now => self.drag_to(at, now, viewport),
            _ => false,
        }
    }

    /// How long it takes from `now` until a drag beyond the edge goes on.
    pub(crate) fn drag_wait(&self, now: Instant) -> Option<Duration> {
        self.beyond
            .map(|beyond| beyond.due.saturating_duration_since(now))
    }

    /// Follows the cursor of a drag of the mouse whose pointer, at the point
    /// `x`, `y`, is above, below or beside the text; a pointer over the text
    /// moves nothing.
    pub(super) fn follow_drag(&mut self, x: f32, y: f32, viewport: &Viewport) {
        let Rect { width, height, .. } = viewport.area();
        if y < 0.0 || y >= height {
            self.bring_row(0, viewport);
        }
        if !self.wraps() && (x < self.text_left(viewport) || x >= width) {
            let cell = self.column_of(self.cursor);
            self.bring_cells(cell, cell, 0, viewport);
        }
    }

    /// Scrolls just so far that the row of the cursor shows with `around`
    /// rows above and below it, as many as there is room for.
    fn bring_row(&mut self, around: usize, viewport: &Viewport) {
        let page = Self::page(viewport);
        let around = around.min((page - 1) / 2);
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let whole = offset.whole_in(Self::room_for_rows(viewport));
        let row = rows.at(self.cursor);
        let above = rows.up(&row, around);
        let target = if above.is_above(&rows.down(&top, whole.start)) {
            above
        } else if rows.between(&top, &row, whole.end) + around >= whole.end {
            rows.up(&row, page - 1 - around)
        } else {
            let at = top.line_start + self.scroll.row;
            if self.scroll.line != top.line || !top.holds(at) {
                // The text became too short for the place of the window.
                self.stand(&top, offset.part);
            }
            return;
        };
        self.stand(&target, 0.0);
    }

    /// Scrolls sideways just so far that the cells `from` to `to` show with
    /// `around` cells on both sides, for which there is room. Returns whether
    /// the window moved.
    fn bring_cells(&mut self, from: usize, to: usize, around: usize, viewport: &Viewport) -> bool {
        let room = self.room_for_cells(viewport);
        let cells = count(room).max(1);
        let whole = self.scroll.left.whole_in(room);
        let before = from.saturating_sub(around);
        let after = to + around;
        self.scroll.left = Offset::at(if before < whole.start {
            before
        } else if after >= whole.end {
            (after + 1).saturating_sub(cells)
        } else {
            return false;
        });
        true
    }

    /// Scrolls sideways so that the cells `from` to `to` show, three cells from
    /// the edge. When they show from the start of the lines, the window goes
    /// back there, so that the lines around show their start.
    fn show_cells(&mut self, from: usize, to: usize, viewport: &Viewport) {
        let cells = count(self.room_for_cells(viewport)).max(1);
        let around = CELLS_AROUND.min((cells - 1) / 2);
        if self.bring_cells(from, to, around, viewport) && to + around < cells {
            self.scroll.left = Offset::at(0);
        }
    }

    /// Scrolls so that `range`, with the cursor at its end, shows: a range
    /// whose lines are out of sight, or at the edge with more of the text
    /// beyond it, comes to the middle of the window. Sideways the whole range
    /// shows when it lies on one line and there is room for it, and otherwise
    /// its end.
    pub(super) fn center_on(&mut self, range: &Range<usize>, viewport: &Viewport) {
        let page = Self::page(viewport);
        let around = ROWS_AROUND.min((page - 1) / 2);
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let whole = offset.whole_in(Self::room_for_rows(viewport));
        let (first, last) = (rows.at(range.start), rows.at(range.end));
        let above = rows.up(&first, around);
        let below = rows.down(&last, around);
        if above.is_above(&rows.down(&top, whole.start))
            || rows.between(&top, &below, whole.end) >= whole.end
        {
            let target = Self::top_around(&rows, &first, &last, page);
            self.stand(&target, 0.0);
        }
        if self.wraps() {
            return;
        }
        let to = self.column_of(range.end);
        let from = if first.line == last.line {
            self.column_of(range.start)
        } else {
            to
        };
        let cells = count(self.room_for_cells(viewport));
        let fits = to - from + 2 * CELLS_AROUND < cells;
        self.show_cells(if fits { from } else { to }, to, viewport);
    }

    /// The row at the top of a window of `page` rows that has the rows from
    /// `first` to `last` in its middle, or as many of them as it shows.
    fn top_around(rows: &Rows<'_>, first: &Row, last: &Row, page: usize) -> Row {
        let span = rows.between(first, last, page) + 1;
        rows.up(first, page.saturating_sub(span) / 2)
    }

    /// Scrolls the cursor or the selection to the middle of the window; returns
    /// whether the window moved.
    pub(super) fn center(&mut self, viewport: &Viewport) -> bool {
        let before = self.scroll;
        let range = self.selection_or_cursor();
        let rows = self.rows(viewport);
        let (first, last) = (rows.at(range.start), rows.at(range.end));
        let target = Self::top_around(&rows, &first, &last, Self::page(viewport));
        self.stand(&target, 0.0);
        if !self.wraps() {
            let cell = self.column_of(self.cursor);
            self.show_cells(cell, cell, viewport);
        }
        self.scroll != before
    }

    /// Scrolls by a row, `down` or up, without moving the cursor; returns
    /// whether the window moved.
    pub(super) fn scroll_row(&mut self, down: bool, viewport: &Viewport) -> bool {
        let before = self.scroll;
        self.scroll_rows(if down { 1.0 } else { -1.0 }, viewport);
        self.scroll != before
    }

    /// Scrolls without moving the cursor: to the start of the text, to its last
    /// page, or by a page; returns whether the window moved.
    pub(super) fn scroll_to(&mut self, command: Command, viewport: &Viewport) -> bool {
        let before = self.scroll;
        match command {
            Command::ScrollToStart => self.scroll = Scroll::default(),
            Command::ScrollToEnd => {
                let rows = self.rows(viewport);
                let top = rows.up(&rows.last(), Self::page(viewport) - 1);
                self.stand(&top, 0.0);
            }
            Command::ScrollPageUp => self.turn_page(false, viewport),
            Command::ScrollPageDown => self.turn_page(true, viewport),
            _ => return false,
        }
        self.scroll != before
    }

    /// Scrolls by a page to a whole row: down so that the last row that
    /// showed whole is the first, and up so that the first one is the last.
    pub(super) fn turn_page(&mut self, down: bool, viewport: &Viewport) {
        let step = Self::page_step(viewport);
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let target = if down {
            rows.down(&top, step)
        } else {
            rows.up(&top, step - usize::from(offset.part > 0.0))
        };
        self.stand(&target, 0.0);
    }

    /// Scrolls by `by` rows, up when that is negative, until the first or the
    /// last row is at the top.
    fn scroll_rows(&mut self, by: f32, viewport: &Viewport) {
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let (whole, part) = split(offset.place() + f64::from(by));
        #[expect(clippy::cast_possible_truncation, reason = "a few pages of rows")]
        let steps = (whole as isize).unsigned_abs();
        let (row, missing) = if whole < 0.0 {
            rows.climb(&top, steps)
        } else {
            (rows.down(&top, steps), 0)
        };
        let ends = missing > 0 || rows.is_last(&row);
        self.stand(&row, if ends { 0.0 } else { part });
    }

    /// Scrolls by a turn of the wheel or a move of the fingers: down until the
    /// last row is at the top, and to the right as far as the longest of the
    /// lines that show reaches. Returns whether the window moved.
    pub(super) fn wheel(&mut self, wheel: &Wheel, viewport: &Viewport) -> bool {
        let before = self.scroll;
        let page = Self::page(viewport);
        let font = viewport.text;
        self.scroll_rows(wheel.rows(page, font.line_height), viewport);
        if font.cell_width > 0.0 && !self.wraps() {
            // As far sideways as the same turn goes down.
            let rows = wheel.sideways(page, font.line_height);
            let cells = rows * font.line_height / font.cell_width;
            if cells < 0.0 {
                self.scroll.left = before.left.moved(cells, before.left.whole + 1);
            } else if cells > 0.0 {
                let target = before.left.moved(cells, usize::MAX);
                let enough = target.whole.saturating_add(1);
                let target = target.moved(0.0, self.last_cell(enough, viewport));
                if target > before.left {
                    self.scroll.left = target;
                }
            }
        }
        self.scroll != before
    }

    /// The cell at the left edge of the window when the end of the longest
    /// line that shows is as far from the right edge as the cursor keeps
    /// there; any cell from `enough` on when that is beyond it.
    fn last_cell(&self, enough: usize, viewport: &Viewport) -> usize {
        let cells = self.whole_cells(viewport).max(1);
        let longest = self
            .shown_rows(viewport)
            .map(|(row, _)| {
                let last = enough.saturating_add(cells);
                self.cluster_in(&row, last).cells.end
            })
            .max()
            .unwrap_or(0);
        Self::last_cell_of(longest, cells)
    }

    /// The same for a line of `longest` cells in a window with room for
    /// `cells`, at least one.
    fn last_cell_of(longest: usize, cells: usize) -> usize {
        let around = CELLS_AROUND.min((cells - 1) / 2);
        (longest + around + 1).saturating_sub(cells)
    }

    /// How far the window is scrolled down and how far it can be, in rows:
    /// until the last row is at its top. With wrapping the number of rows is an
    /// estimate, see [`Rows::rank`]. `None` when the whole text is in sight.
    pub(crate) fn extent_down(&self, viewport: &Viewport) -> Option<Extent> {
        let room = Self::room_for_rows(viewport);
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        let last = rows.last();
        let fits = || rows.between(&top, &last, count(room)) < count(room);
        let at_start = top.bytes.start == 0 && offset == Offset::at(0);
        if last.bytes.start == 0 || at_start && fits() {
            return None;
        }
        let above = rows.rank(&top);
        let step = rows.rank(&rows.down(&top, 1)) - above;
        Some(Extent {
            shown: f64::from(room),
            place: above + offset.place() * step,
            last: rows.rank(&last),
        })
    }

    /// The same sideways, in cells: until the end of the longest line that
    /// shows is in sight, or as far as the window stands now. `None` when no
    /// line is wider than the window, or long lines are wrapped.
    pub(crate) fn extent_across(&self, viewport: &Viewport) -> Option<Extent> {
        if self.wraps() {
            return None;
        }
        let room = self.room_for_cells(viewport);
        let left = self.scroll.left;
        let longest = self.longest_shown(viewport);
        if longest <= count(room) && left == Offset::at(0) {
            return None;
        }
        #[expect(clippy::cast_precision_loss, reason = "cells are far below 2^52")]
        let last = Self::last_cell_of(longest, count(room).max(1)) as f64;
        let place = left.place();
        Some(Extent {
            shown: f64::from(room),
            place,
            last: last.max(place),
        })
    }

    /// The cells of the longest line that shows; for lines of more than
    /// [`MEASURED`] cells about as many.
    fn longest_shown(&self, viewport: &Viewport) -> usize {
        let mut left = MEASURED;
        self.shown_rows(viewport)
            .map(|(row, _)| {
                let measured = self.cluster_in(&row, left.max(LEAST_MEASURED));
                let cells = measured.cells.end;
                left = left.saturating_sub(cells);
                let bytes = measured.bytes.end - row.bytes.start;
                let rest = row.bytes.end - measured.bytes.end;
                cells + rest * cells / bytes.max(1)
            })
            .max()
            .unwrap_or(0)
    }

    /// Scrolls to `place`, in rows from the start of the text as
    /// [`Self::extent_down`] counts them, and with `whole` to the row nearest
    /// to it, as the scroll bar does; returns whether the window moved.
    pub(crate) fn scroll_down_to(&mut self, place: f64, whole: bool, viewport: &Viewport) -> bool {
        let before = self.scroll;
        let rows = self.rows(viewport);
        let mut row = rows.ranked(place);
        let mut part = 0.0;
        if !rows.is_last(&row) {
            let next = rows.down(&row, 1);
            let above = rows.rank(&row);
            let beyond = (place - above).max(0.0) / (rows.rank(&next) - above);
            let (steps, rest) = split(if whole { beyond.round() } else { beyond });
            if steps > 0.0 {
                row = next;
            }
            part = rest;
        }
        self.stand(&row, part);
        self.scroll != before
    }

    /// Scrolls to `place`, in cells from the start of the lines, at most as
    /// far to the right as the wheel does; returns whether the window moved.
    pub(crate) fn scroll_across_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        if self.wraps() {
            return false;
        }
        let before = self.scroll.left;
        let target = Offset::to(place, usize::MAX);
        self.scroll.left = if target > before {
            let enough = target.whole.saturating_add(1);
            let target = target.moved(0.0, self.last_cell(enough, viewport));
            if target > before { target } else { before }
        } else {
            target
        };
        self.scroll.left != before
    }

    /// The byte offset nearest to a point of the window, in physical pixels;
    /// above or below the text it is on the first or the last line.
    pub(super) fn position_at(&self, x: f32, y: f32, viewport: &Viewport) -> usize {
        match self.cell_at(x, y, viewport) {
            Some((row, cell)) => self.rows(viewport).place_near(&row, cell),
            None => self.cursor,
        }
    }

    /// The same for a press that selects by `unit`: by words and lines it is the place before
    /// the character below the point.
    pub(super) fn position_by(&self, unit: Unit, (x, y): (f32, f32), viewport: &Viewport) -> usize {
        if unit == Unit::Character {
            return self.position_at(x, y, viewport);
        }
        let half = viewport.text.cell_width / 2.0;
        match self.cell_at(x - half, y, viewport) {
            Some((row, cell)) => self.rows(viewport).place_under(&row, cell),
            None => self.cursor,
        }
    }

    /// Whether a cursor or its selection, both its ends included, is at the
    /// point `(x, y)` of the window.
    pub(crate) fn is_chosen_at(&self, (x, y): (f32, f32), viewport: &Viewport) -> bool {
        // As for a press, beside the text is its first cell that shows.
        let index = self.position_at(x.max(self.text_left(viewport)), y, viewport);
        self.all_cursors()
            .iter()
            .any(|cursor| (cursor.start()..=cursor.end()).contains(&index))
    }

    /// The point of the window right below the primary cursor, which comes into
    /// sight, in physical pixels.
    pub(crate) fn below_cursor(&mut self, viewport: &Viewport) -> (f32, f32) {
        self.reveal(viewport);
        // A window without room for a line shows it nowhere.
        let place = self.rect_of(self.cursor, viewport);
        place.map_or((self.text_left(viewport), 0.0), |place| {
            (place.x, place.y + place.height)
        })
    }

    /// The row and the cell nearest to a point of the window, in physical
    /// pixels; above or below the text the first or the last row, and right
    /// of a row's end the cell there. `None` without a font.
    pub(super) fn cell_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<(Row, usize)> {
        let font = viewport.text;
        if font.line_height <= 0.0 || font.cell_width <= 0.0 {
            return None;
        }
        let rows = self.rows(viewport);
        let (top, offset) = self.top(&rows);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a row of a window or near it"
        )]
        let way = ((y + Self::cut(offset, viewport)) / font.line_height).floor() as isize;
        let row = if way < 0 {
            rows.up(&top, way.unsigned_abs())
        } else {
            rows.down(&top, way.unsigned_abs())
        };
        let from_start = f64::from(x - self.text_left(viewport)) + self.shift(viewport);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cell of a line, not negative"
        )]
        let cell = (from_start / f64::from(font.cell_width)).max(0.0).round() as usize;
        Some((row, cell))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ViewState;
    use super::super::tests::{
        TestPlatform, command, command_on, press, press_with, typed, viewport,
    };
    use super::{Duration, Instant, PACE, TextView};
    use crate::frame::{FontMetrics, Viewport};
    use crate::rope::Rope;
    use crate::scroll::Extent;
    use crate::testing::{Random, glyphs_of, turn, unwrapped};
    use crate::theme::DARK;
    use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction, Wheel, WheelUnit};

    /// A view of `lines` lines of `cells` characters each, in windows of ten
    /// lines and 45 cells unless a test says otherwise.
    fn view_of(lines: usize, cells: usize) -> TextView {
        unwrapped(&vec!["x".repeat(cells); lines].join("\n"))
    }

    /// Where the window stands: the line at its top and the cell at its left
    /// edge, each with the part of it that is out of sight.
    fn place(view: &TextView) -> (f32, f32) {
        let number = |offset: super::Offset| {
            f32::from(u16::try_from(offset.whole / 256).unwrap()) * 256.0
                + f32::from(u16::try_from(offset.whole % 256).unwrap())
                + offset.part
        };
        let top = super::Offset {
            whole: view.scroll.line,
            part: view.scroll.part,
        };
        (number(top), number(view.scroll.left))
    }

    fn send(view: &mut TextView, event: &Event, viewport: &Viewport) -> bool {
        view.handle(event, viewport, &mut TestPlatform::default())
    }

    #[test]
    fn a_window_without_a_font_for_its_text_shows_nothing_of_it() {
        let mut view = view_of(3, 5);
        let window = Viewport {
            text: FontMetrics::default(),
            ..viewport(160)
        };
        assert_eq!(TextView::room_for_rows(&window), 1.0);
        assert_eq!(view.room_for_cells(&window), 1.0);
        let frame = view.frame(&window);
        assert!(frame.layers.is_empty() && frame.glyphs.is_empty() && frame.quads.is_empty());
        assert!(!view.frame(&viewport(160)).layers.is_empty());
    }

    #[test]
    fn sideways_a_drag_beyond_the_edge_counts_a_line_of_the_text_more() {
        let view = view_of(30, 5);
        let mut window = viewport(160);
        window.interface.line_height = 40.0;
        let beyond = |x, y| view.beyond_edge((x, y), &window);
        assert_eq!(beyond(-5.0, 50.0), Some((-21.0, 50.0)));
        assert_eq!(beyond(399.0, 50.0), Some((416.0, 50.0)));
        assert_eq!(beyond(420.0, -3.0), Some((436.0, -3.0)));
        assert_eq!(beyond(200.0, 159.0), Some((200.0, 160.0)));
        assert_eq!(beyond(200.0, 50.0), None);
    }

    fn mouse(view: &mut TextView, action: MouseAction, x: f32, y: f32) {
        let modifiers = Modifiers::default();
        let event = Event::Mouse {
            action,
            x,
            y,
            modifiers,
        };
        send(view, &event, &viewport(160));
    }

    /// A turn of the wheel by `down` and `right` lines.
    fn wheel(view: &mut TextView, down: f32, right: f32) -> bool {
        let wheel = Wheel {
            down,
            right,
            unit: WheelUnit::Notches(1.0),
        };
        send(
            view,
            &Event::Scroll {
                wheel,
                x: 0.0,
                y: 0.0,
            },
            &viewport(160),
        )
    }

    #[test]
    fn the_cursor_keeps_a_line_from_the_edge() {
        let mut view = view_of(40, 3);
        for line in 1_u8..40 {
            press(&mut view, Key::Down);
            // Ten lines show, the one below the cursor among them, and below
            // the last line an empty one.
            let top = f32::from(line + 2).max(10.0) - 10.0;
            assert_eq!(place(&view), (top, 0.0), "line {line}");
        }
        for line in (0_u8..39).rev() {
            press(&mut view, Key::Up);
            let top = f32::from(line).clamp(1.0, 32.0) - 1.0;
            assert_eq!(place(&view), (top, 0.0), "line {line}");
        }
        // An edit takes the window along as a key does.
        view.scroll_to_line(20);
        typed(&mut view, "y");
        assert_eq!(place(&view), (0.0, 0.0));
        command(&mut view, Command::SelectAll);
        view.scroll_to_line(3);
        press(&mut view, Key::Right);
        assert_eq!(place(&view), (31.0, 0.0));
    }

    #[test]
    fn a_low_window_keeps_what_room_it_has() {
        // Three lines leave one above and one below; of fewer the cursor's
        // line shows, and in a window lower than a line as much as fits.
        for (height, down, up) in [
            (48, 9.0, 3.0),
            (47, 9.0, 4.0),
            (16, 10.0, 4.0),
            (5, 10.0, 4.0),
        ] {
            let mut view = view_of(40, 3);
            let mut press = |key: Key, times: usize| {
                let modifiers = Modifiers::default();
                for _ in 0..times {
                    send(&mut view, &Event::Key { key, modifiers }, &viewport(height));
                }
                place(&view).0
            };
            let tops = (press(Key::Down, 10), press(Key::Up, 6));
            assert_eq!(tops, (down, up), "{height}");
        }
    }

    #[test]
    fn the_cursor_keeps_three_cells_from_the_edge() {
        let mut view = view_of(2, 100);
        for cell in 1_u8..=100 {
            press(&mut view, Key::Right);
            let left = f32::from(cell + 4).max(45.0) - 45.0;
            assert_eq!(place(&view), (0.0, left), "cell {cell}");
        }
        // Back the window goes at the third cell from its left edge, and to
        // the start of the lines as soon as the cursor shows from there.
        for cell in (0_u8..100).rev() {
            press(&mut view, Key::Left);
            let left = if cell < 42 {
                0.0
            } else {
                f32::from(cell).min(62.0) - 3.0
            };
            assert_eq!(place(&view), (0.0, left), "cell {cell}");
        }
        press(&mut view, Key::End);
        assert_eq!(place(&view), (0.0, 59.0));
        press(&mut view, Key::Home);
        assert_eq!(place(&view), (0.0, 0.0));
        // Typing at the end of a line, and a line break that leads back.
        press(&mut view, Key::End);
        typed(&mut view, "yz");
        assert_eq!(place(&view), (0.0, 61.0));
        press(&mut view, Key::Enter);
        assert_eq!(place(&view), (0.0, 0.0));
        press(&mut view, Key::Backspace);
        assert_eq!(place(&view), (0.0, 61.0));
        // A shorter line shows from its start.
        let mut view = unwrapped(&format!("{}\nshort", "x".repeat(200)));
        press(&mut view, Key::End);
        assert_eq!(place(&view), (0.0, 159.0));
        press(&mut view, Key::Down);
        assert_eq!((view.cursor, place(&view)), (206, (0.0, 0.0)));
    }

    #[test]
    fn a_narrow_window_keeps_what_room_it_has() {
        // Beside the gutter of 40 pixels: seven cells leave three on both
        // sides, four leave one, and of one or none the cursor's shows.
        for (width, around, cells) in [(96, 3, 7), (72, 1, 4), (48, 0, 1), (30, 0, 1)] {
            let window = Viewport {
                width,
                ..viewport(160)
            };
            let mut view = view_of(1, 60);
            let key = |key| Event::Key {
                key,
                modifiers: Modifiers::default(),
            };
            for _ in 0..30 {
                send(&mut view, &key(Key::Right), &window);
            }
            let right = view.scroll.left.whole;
            assert_eq!(right, 30 + around + 1 - cells, "{width}");
            for _ in 0..10 {
                send(&mut view, &key(Key::Left), &window);
            }
            assert_eq!(view.scroll.left.whole, 20 - around, "{width}");
        }
    }

    #[test]
    fn a_page_goes_by_whole_lines() {
        let mut view = view_of(100, 1);
        // From a line that is cut off: down, the last line that showed whole
        // is the first one; up, the first one that did is the last.
        wheel(&mut view, 20.25, 0.0);
        assert!(command(&mut view, Command::ScrollPageDown));
        assert_eq!(place(&view), (29.0, 0.0));
        wheel(&mut view, 0.25, 0.0);
        assert!(command(&mut view, Command::ScrollPageUp));
        assert_eq!(place(&view), (21.0, 0.0));
        // The cursor goes with the Page keys, by as many lines.
        view.scroll_to_line(0);
        for page in 1..=3 {
            press(&mut view, Key::PageDown);
            assert_eq!(view.text.byte_to_line(view.cursor), 9 * page);
            assert_eq!(view.first_line(), 9 * page - 1);
        }
        press(&mut view, Key::PageUp);
        assert_eq!(view.text.byte_to_line(view.cursor), 18);
        assert_eq!(view.first_line(), 17);
        // The commands stop at the first and the last line, and To Start
        // goes back to the start of the lines too.
        command(&mut view, Command::ScrollToEnd);
        assert_eq!(place(&view), (90.0, 0.0));
        command(&mut view, Command::ScrollPageDown);
        assert_eq!(place(&view), (99.0, 0.0));
        assert!(!command(&mut view, Command::ScrollPageDown));
        command(&mut view, Command::ScrollPageUp);
        assert_eq!(place(&view), (90.0, 0.0));
        let mut view = view_of(3, 100);
        wheel(&mut view, 0.0, 4.0);
        assert_eq!(place(&view), (0.0, 8.0));
        assert!(command(&mut view, Command::ScrollToStart));
        assert_eq!(place(&view), (0.0, 0.0));
    }

    #[test]
    fn the_wheel_moves_the_text_by_parts_of_a_line() {
        let mut view = view_of(30, 10);
        // Twelve steps of a twelfth of a notch are the notch.
        let step = Wheel {
            down: 1.0 / 12.0,
            right: 0.0,
            unit: WheelUnit::Notches(3.0),
        };
        for _ in 0..12 {
            assert!(send(
                &mut view,
                &Event::Scroll {
                    wheel: step,
                    x: 0.0,
                    y: 0.0
                },
                &viewport(160)
            ));
        }
        assert_eq!((place(&view), view.cursor), ((3.0, 0.0), 0));
        // Four lines and three pixels: the rows stand higher by them.
        wheel(&mut view, 1.1875, 0.0);
        assert_eq!(place(&view), (4.1875, 0.0));
        let grid = view.grid(&viewport(160));
        let rows: Vec<_> = grid
            .rows
            .iter()
            .map(|shown| (shown.row.line, shown.top))
            .collect();
        assert_eq!((rows[0], rows[1], rows.len()), ((4, -3.0), (5, 13.0), 11));
        assert_eq!(rows[10], (14, 157.0));
        // The last line goes up to the top, the first one back down.
        assert!(wheel(&mut view, 99.0, 0.0));
        assert_eq!(place(&view), (29.0, 0.0));
        assert_eq!(view.grid(&viewport(160)).rows.len(), 1);
        assert!(!wheel(&mut view, 0.5, 0.0));
        assert!(wheel(&mut view, -99.0, 0.0));
        assert!(!wheel(&mut view, -0.5, 0.0));
        assert_eq!(place(&view), (0.0, 0.0));
        // A key brings the cursor back, to a whole line.
        view.cursor = 5 * 11;
        wheel(&mut view, 4.5, 0.0);
        press(&mut view, Key::Left);
        assert_eq!((view.cursor, place(&view)), (54, (3.0, 0.0)));
        // And moves nothing while it is in sight.
        wheel(&mut view, -1.5, 0.0);
        press(&mut view, Key::Left);
        assert_eq!(place(&view), (1.5, 0.0));
    }

    #[test]
    fn a_line_shows_in_every_window() {
        let mut view = view_of(3, 5);
        for (height, expected) in [(0, 1), (5, 1), (16, 1), (17, 2), (99, 3)] {
            let rows = view.grid(&viewport(height)).rows.len();
            assert_eq!(rows, expected, "{height}");
        }
        view.scroll_to_line(9);
        let shown = view.grid(&viewport(160)).rows;
        assert_eq!((shown.len(), shown[0].row.line), (1, 2));
    }

    #[test]
    fn the_wheel_goes_sideways_as_far_as_the_longest_line() {
        let text = format!(
            "{}\n{}\n{}",
            "x".repeat(50),
            "y".repeat(80),
            "\u{4E2D}".repeat(60)
        );
        let mut view = unwrapped(&text);
        // A line is as high as two cells are wide.
        assert!(wheel(&mut view, 0.0, 1.25));
        assert_eq!(place(&view), (0.0, 2.5));
        // The end of the longest line stays three cells from the edge, where
        // the End key would put it.
        assert!(wheel(&mut view, 0.0, 99.0));
        assert_eq!(place(&view), (0.0, 120.0 + 4.0 - 45.0));
        assert!(!wheel(&mut view, 0.0, 1.0));
        assert!(wheel(&mut view, 0.0, -0.25));
        assert_eq!(place(&view), (0.0, 78.5));
        assert!(wheel(&mut view, 0.0, -0.0625));
        assert_eq!(place(&view), (0.0, 78.375));
        assert!(wheel(&mut view, 0.0, -99.0));
        assert_eq!(place(&view), (0.0, 0.0));
        // Only the lines that show count, and what is scrolled stays.
        let window = viewport(32);
        let right = |lines: f32| Event::Scroll {
            wheel: Wheel {
                down: 0.0,
                right: lines,
                unit: WheelUnit::Notches(1.0),
            },
            x: 0.0,
            y: 0.0,
        };
        assert!(send(&mut view, &right(99.0), &window));
        assert_eq!(place(&view), (0.0, 80.0 + 4.0 - 45.0));
        send(&mut view, &turn(1.0, 0.0, 0.0), &window);
        assert!(send(&mut view, &right(99.0), &window));
        assert_eq!(place(&view), (1.0, 79.0));
        send(&mut view, &turn(-1.0, 0.0, 0.0), &window);
        assert!(!send(&mut view, &right(1.0), &window));
        assert_eq!(place(&view), (0.0, 79.0));
        assert!(send(&mut view, &right(-1.0), &window));
        assert_eq!(place(&view), (0.0, 77.0));
        // Lines that fit do not move.
        let mut view = view_of(3, 41);
        assert!(!wheel(&mut view, 0.0, 5.0));
        let mut view = view_of(3, 42);
        assert!(wheel(&mut view, 0.0, 5.0));
        assert_eq!(place(&view), (0.0, 1.0));
    }

    #[test]
    fn a_bar_knows_how_far_the_text_goes() {
        // Ten lines and 45 cells fit.
        let extents = |view: &TextView| {
            let window = viewport(160);
            let numbers = |extent: Extent| (extent.shown, extent.place, extent.last);
            (
                view.extent_down(&window).map(numbers),
                view.extent_across(&window).map(numbers),
            )
        };
        assert_eq!(extents(&view_of(10, 45)), (None, None));
        let mut view = view_of(11, 46);
        let across = |place: f64| Some((45.0, place, 5.0));
        assert_eq!(extents(&view), (Some((10.0, 0.0, 10.0)), across(0.0)));
        wheel(&mut view, 1.25, 0.0);
        wheel(&mut view, 0.0, 1.25);
        assert_eq!(extents(&view), (Some((10.0, 1.25, 10.0)), across(2.5)));
        // It reaches as far as the wheel.
        wheel(&mut view, 99.0, 0.0);
        wheel(&mut view, 0.0, 99.0);
        assert_eq!(extents(&view), (Some((10.0, 10.0, 10.0)), across(5.0)));
        // A short text that is scrolled has one, and so has a window that
        // stands beyond the text.
        let mut view = view_of(3, 5);
        wheel(&mut view, 1.0, 0.0);
        assert_eq!(extents(&view), (Some((10.0, 1.0, 2.0)), None));
        view.scroll_to_line(9);
        assert_eq!(extents(&view).0, Some((10.0, 2.0, 2.0)));
        // A single line has none, however low the window is.
        for height in [160, 5, 0] {
            assert_eq!(view_of(1, 5).extent_down(&viewport(height)), None);
        }
        // Sideways the lines that show count, and what is scrolled stays.
        let text = format!("{}\n{}", "x".repeat(80), "y\n".repeat(40));
        let mut view = unwrapped(&text);
        assert_eq!(extents(&view).1, Some((45.0, 0.0, 39.0)));
        wheel(&mut view, 0.0, 10.0);
        wheel(&mut view, 5.0, 0.0);
        assert_eq!(extents(&view).1, Some((45.0, 20.0, 20.0)));
        wheel(&mut view, 0.0, -99.0);
        assert_eq!(extents(&view).1, None);
        // In a window that is hardly there a bar does no harm.
        let view = view_of(40, 100);
        for (width, height) in [(0, 0), (40, 5), (41, 16), (49, 17)] {
            let window = Viewport {
                width,
                ..viewport(height)
            };
            for extent in [view.extent_down(&window), view.extent_across(&window)] {
                let extent = extent.expect("something is out of sight");
                assert!(extent.last > 0.0, "{width} {height}");
                let (start, size) = extent.thumb(10.0, 24.0);
                assert_eq!((start, size), (0.0, 10.0), "{width} {height}");
            }
        }
    }

    #[test]
    fn a_bar_goes_no_further_than_the_wheel() {
        let mut view = view_of(40, 100);
        let window = viewport(160);
        assert!(view.scroll_down_to(7.5, false, &window));
        assert!(!view.scroll_down_to(7.5, false, &window));
        assert!(view.scroll_across_to(3.25, &window));
        assert_eq!(place(&view), (7.5, 3.25));
        // Where a pixel stands for more than a line, it is a whole one.
        assert!(view.scroll_down_to(7.5, true, &window));
        assert_eq!(place(&view), (8.0, 3.25));
        assert!(!view.scroll_down_to(8.49, true, &window));
        assert!(view.scroll_down_to(1e9, false, &window));
        assert!(view.scroll_across_to(1e9, &window));
        assert_eq!(place(&view), (39.0, 100.0 + 4.0 - 45.0));
        assert!(!view.scroll_across_to(1e9, &window));
        assert!(view.scroll_down_to(-3.0, false, &window));
        assert!(view.scroll_across_to(-3.0, &window));
        assert_eq!(place(&view), (0.0, 0.0));
        // Where the lines in sight are shorter than the window is scrolled,
        // it goes back and stays there.
        let text = format!("{}\n{}", "x".repeat(80), "y\n".repeat(40));
        let mut view = unwrapped(&text);
        assert!(view.scroll_across_to(30.0, &window));
        assert!(view.scroll_down_to(5.0, false, &window));
        assert!(view.scroll_across_to(20.0, &window));
        assert!(!view.scroll_across_to(25.0, &window));
        assert_eq!(place(&view), (5.0, 20.0));
    }

    #[test]
    fn the_start_of_a_very_long_line_stands_for_its_rest() {
        let window = viewport(160);
        let last = |text: &str| {
            let view = unwrapped(text);
            let extent = view.extent_across(&window).expect("a long line");
            extent.last + 45.0 - 4.0
        };
        // Lines of one kind come out right, however long they are.
        assert_eq!(last(&"x".repeat(300_000)), 300_000.0);
        let wide = last(&"\u{4E2D}".repeat(100_000));
        assert!((wide - 200_000.0).abs() <= 2.0, "{wide}");
        // The short lines around it are measured.
        let text = format!("{}\n{}", "\t".repeat(30), "x".repeat(66_000));
        assert_eq!(last(&text), 66_000.0);
        let text = format!("{}\n{}", "x".repeat(66_000), "\t".repeat(30_000));
        assert_eq!(last(&text), 120_000.0);
        // A line whose rest is of another kind comes out wrong; the window
        // still goes no further than its end.
        let text = "x".repeat(70_000) + &"\u{4E2D}".repeat(1000);
        assert_eq!(last(&text), 73_000.0);
        let mut view = unwrapped(&text);
        assert!(view.scroll_across_to(1e9, &window));
        assert_eq!(place(&view).1, 72_000.0 + 4.0 - 45.0);
        assert_eq!(last(&text), 73_000.0);
        // Many long lines have as many measured cells together, and each
        // one after them 256: enough for one that starts with a tab, too
        // few for one that starts with 64 of them.
        let long = format!("{}\n", "x".repeat(1000)).repeat(70);
        let window = viewport(80 * 16);
        let last = |line: &str| {
            let text = format!("{long}{line}\n");
            let view = unwrapped(&text);
            view.extent_across(&window).expect("long lines").last + 45.0 - 4.0
        };
        assert_eq!(last(&format!("\t{}", "x".repeat(500))), 1000.0);
        let tabs = "\t".repeat(64) + &"x".repeat(1000);
        assert_eq!(last(&tabs), 257.0 + f64::from(999 * 257 / 65));
    }

    #[test]
    fn a_menu_finds_the_cursor_and_the_selection_where_they_are_drawn() {
        let window = viewport(160);
        let mut view = view_of(40, 100);
        wheel(&mut view, 3.5, 0.0);
        wheel(&mut view, 0.0, 5.25);
        assert_eq!(place(&view), (3.5, 10.5));
        view.cursor = 6 * 101 + 20;
        let below = (40.0 + 9.5 * 8.0, 3.5 * 16.0);
        assert_eq!(view.below_cursor(&window), below);
        assert_eq!(place(&view), (3.5, 10.5));
        // Over the line numbers it is the first cell that shows, as for a
        // press.
        let mut chosen = |from: usize, to: usize| {
            (view.anchor, view.cursor) = (Some(6 * 101 + from), 6 * 101 + to);
            view.is_chosen_at((10.0, 45.0), &window)
        };
        assert!(chosen(11, 20));
        assert!(!chosen(2, 8));
    }

    #[test]
    fn a_press_moves_nothing_and_a_drag_only_from_outside() {
        let mut view = view_of(40, 100);
        wheel(&mut view, 3.5, 0.0);
        wheel(&mut view, 0.0, 5.25);
        assert_eq!(place(&view), (3.5, 10.5));
        // The first row is half out of sight, and so is the last one: line
        // 14, cell 11 at the left edge and 55 at the right one.
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 42.0, 155.0);
        let line = |line: usize, cell: usize| line * 101 + cell;
        assert_eq!((view.cursor, place(&view)), (line(13, 11), (3.5, 10.5)));
        mouse(&mut view, MouseAction::Drag, 398.0, 2.0);
        assert_eq!((view.cursor, place(&view)), (line(3, 55), (3.5, 10.5)));
        // Above the window the line above it shows, whole. Each step after
        // the first one waits for its time.
        let mut now = Instant::now();
        let mut later = |view: &mut TextView, x: f32, y: f32| {
            let before = (view.cursor, place(view));
            mouse(view, MouseAction::Drag, x, y);
            assert_eq!((view.cursor, place(view)), before);
            now += PACE * 2;
            assert!(view.drag_on(now, &viewport(160)));
        };
        mouse(&mut view, MouseAction::Drag, 200.0, -3.0);
        assert_eq!((view.cursor, place(&view)), (line(3, 31), (3.0, 10.5)));
        later(&mut view, 200.0, -3.0);
        assert_eq!((view.cursor, place(&view)), (line(2, 31), (2.0, 10.5)));
        // Below it and right of it.
        later(&mut view, 200.0, 161.0);
        assert_eq!((view.cursor, place(&view)), (line(12, 31), (3.0, 10.5)));
        later(&mut view, 420.0, 50.0);
        assert_eq!((view.cursor, place(&view)), (line(6, 60), (3.0, 16.0)));
        // Over the gutter what lies before the start of what shows.
        later(&mut view, 24.0, 50.0);
        assert_eq!((view.cursor, place(&view)), (line(6, 12), (3.0, 12.0)));
        mouse(&mut view, MouseAction::Release, 20.0, 50.0);
        assert_eq!(view.selection(), Some(line(6, 12)..line(13, 11)));
        // A click on a line number is a click at the start of what shows.
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 5.0, 50.0);
        assert_eq!((view.cursor, place(&view)), (line(6, 12), (3.0, 12.0)));
        mouse(&mut view, MouseAction::Release, 5.0, 50.0);
        // A press on the last row, half of which shows, scrolls nothing;
        // the key after it does.
        wheel(&mut view, 0.5, 0.0);
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 200.0, 158.0);
        assert_eq!(place(&view), (3.5, 12.0));
        mouse(&mut view, MouseAction::Release, 200.0, 158.0);
        press_with(&mut view, Key::Right, false);
        assert_eq!(place(&view), (5.0, 12.0));
    }

    #[test]
    fn a_drag_over_the_edge_brings_the_rest_of_what_is_cut_off() {
        // Two rows and a half, and 45 cells and a part of one.
        let window = Viewport {
            width: 403,
            ..viewport(40)
        };
        // For a range and for a rectangle.
        for alt in [false, true] {
            let drag = |view: &mut TextView, action: MouseAction, x: f32, y: f32| {
                let modifiers = Modifiers {
                    alt,
                    ..Modifiers::default()
                };
                let event = Event::Mouse {
                    action,
                    x,
                    y,
                    modifiers,
                };
                send(view, &event, &window)
            };
            for (inside, outside, expected, cells) in [
                ((100.0, 38.0), (100.0, 39.0), (1.0, 0.0), 0),
                ((401.0, 5.0), (402.0, 5.0), (0.0, 3.0), 2),
            ] {
                let mut view = view_of(40, 100);
                drag(&mut view, MouseAction::Press { clicks: 1 }, 60.0, 5.0);
                // The last pixel but one of the window scrolls nothing.
                assert!(drag(&mut view, MouseAction::Drag, inside.0, inside.1));
                assert!(!drag(&mut view, MouseAction::Drag, inside.0, inside.1));
                assert_eq!(place(&view), (0.0, 0.0));
                // The last one is the edge of the screen in a window that
                // fills it. Below, it finds the same place in the text, all
                // of which comes into sight: the picture changes, the cursor
                // does not. Sideways it goes as far as a line is high.
                let cursor = view.cursor + cells;
                assert!(drag(&mut view, MouseAction::Drag, outside.0, outside.1));
                assert_eq!((view.cursor, place(&view)), (cursor, expected));
            }
        }
    }

    #[test]
    fn a_drag_beyond_the_edge_scrolls_on_by_itself() {
        let window = viewport(160);
        // For a range and for a rectangle.
        for alt in [false, true] {
            let mut view = view_of(40, 100);
            let send = |view: &mut TextView, action: MouseAction, x: f32, y: f32| {
                let modifiers = Modifiers {
                    alt,
                    ..Modifiers::default()
                };
                let event = Event::Mouse {
                    action,
                    x,
                    y,
                    modifiers,
                };
                send(view, &event, &window)
            };
            let first = |view: &TextView| place(view).0;
            send(&mut view, MouseAction::Press { clicks: 1 }, 60.0, 5.0);
            assert_eq!(view.drag_wait(Instant::now()), None);
            // The first step comes with the event, the others in their time,
            // however often the pointer moves.
            let start = Instant::now();
            assert!(send(&mut view, MouseAction::Drag, 100.0, 170.0));
            assert_eq!(first(&view), 1.0);
            assert!(!send(&mut view, MouseAction::Drag, 108.0, 170.0));
            assert_eq!(first(&view), 1.0);
            let wait = view.drag_wait(start).expect("a wait");
            assert!(wait >= PACE && wait < PACE * 2, "{wait:?}");
            let mut now = start + wait;
            assert!(!view.drag_on(now.checked_sub(PACE / 10).unwrap(), &window));
            assert!(view.drag_on(now, &window));
            assert_eq!(first(&view), 2.0);
            assert_eq!(view.column_of(view.cursor), 9);
            assert_eq!(view.drag_wait(now), Some(PACE));
            assert_eq!(view.drag_wait(now + PACE * 3), Some(Duration::ZERO));
            // It goes the faster the further out the pointer is.
            send(&mut view, MouseAction::Drag, 108.0, 210.0);
            for expected in [6.0, 10.0] {
                now += PACE;
                assert!(view.drag_on(now, &window));
                assert_eq!(first(&view), expected);
            }
            // Over the text again it stops.
            send(&mut view, MouseAction::Drag, 108.0, 100.0);
            assert_eq!(view.drag_wait(now), None);
            assert!(!view.drag_on(now + PACE, &window));
            assert_eq!(first(&view), 10.0);
            // At the end of the text it stops as well, and the selection
            // follows the pointer.
            assert!(send(&mut view, MouseAction::Drag, 108.0, 900.0));
            now += PACE * 100;
            while view.drag_on(now, &window) {
                now += PACE;
            }
            assert_eq!((first(&view), view.drag_wait(now)), (30.0, None));
            for (x, cell) in [(116.0, 10), (124.0, 11), (84.0, 6)] {
                assert!(send(&mut view, MouseAction::Drag, x, 900.0));
                assert_eq!(view.column_of(view.cursor), cell);
                assert_eq!(view.drag_wait(now), None);
            }
            // The end of the press ends it, and so does another press.
            send(&mut view, MouseAction::Release, 108.0, 900.0);
            assert_eq!(view.drag_wait(now), None);
            assert!(!send(&mut view, MouseAction::Drag, 124.0, 50.0));
            send(&mut view, MouseAction::Press { clicks: 1 }, 60.0, 5.0);
            assert!(send(&mut view, MouseAction::Drag, 60.0, -5.0));
            assert_eq!(first(&view), 29.0);
            send(&mut view, MouseAction::Press { clicks: 1 }, 60.0, 5.0);
            assert_eq!(view.drag_wait(now), None);
            // What changes the text ends the drag.
            assert!(send(&mut view, MouseAction::Drag, 60.0, -5.0));
            typed(&mut view, "y");
            let cursor = view.cursor;
            assert!(!view.drag_on(now + PACE, &window));
            assert_eq!((view.cursor, view.drag_wait(now)), (cursor, None));
        }
    }

    #[test]
    fn a_drag_over_the_line_numbers_follows_every_move() {
        let mut view = view_of(40, 100);
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 100.0, 5.0);
        for row in [3_u8, 5, 4, 9, 0] {
            let y = f32::from(row) * 16.0 + 5.0;
            mouse(&mut view, MouseAction::Drag, 10.0, y);
            assert_eq!(view.cursor, usize::from(row) * 101);
            assert_eq!(view.drag_wait(Instant::now()), None);
        }
        // Where the window is scrolled, it goes back at its own pace.
        wheel(&mut view, 0.0, 10.0);
        mouse(&mut view, MouseAction::Drag, 30.0, 5.0);
        assert_eq!((view.cursor, place(&view).1), (17, 17.0));
        mouse(&mut view, MouseAction::Drag, 30.0, 37.0);
        assert_eq!((view.cursor, place(&view).1), (17, 17.0));
        assert!(view.drag_wait(Instant::now()).is_some());
    }

    #[test]
    fn a_drag_goes_on_in_its_own_window() {
        let window = viewport(160);
        let mut view = view_of(40, 100);
        let drag = |view: &mut TextView, action: MouseAction, y: f32| {
            mouse(view, action, 60.0, y);
        };
        drag(&mut view, MouseAction::Press { clicks: 1 }, 5.0);
        drag(&mut view, MouseAction::Drag, 170.0);
        let mut other = ViewState::default();
        view.swap_state(&mut other);
        let now = Instant::now() + PACE;
        assert_eq!((place(&view), view.drag_wait(now)), ((0.0, 0.0), None));
        assert!(!view.drag_on(now, &window));
        view.swap_state(&mut other);
        assert!(view.drag_on(now, &window));
        assert_eq!(place(&view), (2.0, 0.0));
    }

    #[test]
    fn a_range_comes_to_the_middle_when_it_is_out_of_sight() {
        let mut view = view_of(60, 100);
        let line = |line: usize, cell: usize| line * 101 + cell;
        let center = |view: &mut TextView, from: usize, to: usize| {
            view.center_on(&(from..to), &viewport(160));
            place(view)
        };
        // In sight with a line around it: nothing moves.
        assert_eq!(center(&mut view, line(8, 0), line(8, 5)), (0.0, 0.0));
        assert_eq!(center(&mut view, line(9, 0), line(9, 5)), (5.0, 0.0));
        // The first line of the window has more of the text above it.
        view.scroll_to_line(20);
        assert_eq!(center(&mut view, line(21, 0), line(21, 5)), (20.0, 0.0));
        assert_eq!(center(&mut view, line(20, 0), line(20, 5)), (16.0, 0.0));
        // Three lines leave seven: three above, four below.
        assert_eq!(center(&mut view, line(30, 90), line(32, 7)), (27.0, 0.0));
        // Of a range higher than the window the start shows.
        assert_eq!(center(&mut view, line(3, 0), line(40, 7)), (3.0, 0.0));
        // At the end of the text no line has to show below the last one.
        view.scroll_to_line(50);
        assert_eq!(center(&mut view, line(59, 0), line(59, 5)), (50.0, 0.0));
        view.scroll_to_line(49);
        assert_eq!(center(&mut view, line(59, 0), line(59, 5)), (55.0, 0.0));
        // Sideways the whole range, three cells from the edge, and of a
        // range too long for that its end.
        assert_eq!(center(&mut view, line(59, 50), line(59, 60)), (55.0, 19.0));
        assert_eq!(center(&mut view, line(59, 10), line(59, 40)), (55.0, 0.0));
        assert_eq!(center(&mut view, line(59, 50), line(59, 100)), (55.0, 59.0));
        assert_eq!(center(&mut view, line(59, 46), line(59, 84)), (55.0, 43.0));
        assert_eq!(center(&mut view, line(59, 45), line(59, 84)), (55.0, 43.0));
    }

    #[test]
    fn each_window_keeps_its_place_in_a_text_that_they_share() {
        let mut view = view_of(40, 100);
        wheel(&mut view, 20.25, 0.0);
        wheel(&mut view, 0.0, 3.25);
        let mut away = ViewState::default();
        view.swap_state(&mut away);
        assert_eq!(place(&view), (0.0, 0.0));
        // The other window adds two lines above and deletes the end.
        press(&mut view, Key::Enter);
        press(&mut view, Key::Enter);
        view.swap_state(&mut away);
        assert_eq!(place(&view), (22.25, 6.5));
        view.swap_state(&mut away);
        view.anchor = Some(5 * 101 + 2);
        view.cursor = view.text.len_bytes();
        press(&mut view, Key::Delete);
        view.swap_state(&mut away);
        // The last line has no part that is out of sight.
        assert_eq!((view.first_line(), view.text.len_lines()), (7, 8));
        assert_eq!(view.grid(&viewport(160)).rows[0].top, 0.0);
        assert!(wheel(&mut view, -0.5, 0.0));
        assert_eq!(place(&view), (6.5, 6.5));
        // A window goes back to a text that Undo makes shorter.
        let mut view = view_of(1, 3);
        let mut platform = TestPlatform {
            clipboard: Some("line\n".repeat(40)),
            ..TestPlatform::default()
        };
        command_on(&mut view, Command::Paste, &mut platform);
        wheel(&mut view, 99.0, 0.0);
        assert_eq!(place(&view), (40.0, 0.0));
        command(&mut view, Command::Undo);
        assert_eq!((place(&view), view.text.len_lines()), ((0.0, 0.0), 1));
        assert_eq!(view.grid(&viewport(160)).rows.len(), 1);
    }

    #[test]
    fn what_is_drawn_is_what_a_click_finds() {
        let mut random = Random(0x0144_0013);
        let parts = [
            "word ",
            "0123456789",
            "\t",
            "\u{4E2D}\u{6587}",
            "\u{E4}\u{F6}",
            "e\u{301}",
            "\u{2764}\u{FE0F}",
            " ",
            "x",
        ];
        let mut looked_at = 0;
        for _ in 0..200 {
            let lines: Vec<String> = (0..=random.below(30))
                .map(|_| {
                    let count = random.below(24);
                    (0..count).map(|_| random.pick(&parts)).collect()
                })
                .collect();
            let mut view = TextView::new(Rope::from(lines.join("\n").as_str()));
            view.set_wrapping(random.below(2) == 0);
            for _ in 0..4 {
                let amount = random.pick(&[0.0625, 0.4, 1.0, 2.7, 9.0, -0.3, -4.0]);
                if random.below(2) == 0 {
                    wheel(&mut view, amount, 0.0);
                } else {
                    wheel(&mut view, 0.0, amount);
                }
            }
            let glyphs = glyphs_of(&view.frame(&viewport(160)));
            for (index, glyph) in glyphs.iter().enumerate() {
                // On whole pixels, wherever the window stands.
                assert_eq!((glyph.x.fract(), glyph.baseline.fract()), (0.0, 0.0));
                // Not the line numbers, nor what is cut off, and only what
                // starts a cluster.
                let y = glyph.baseline - 4.0;
                if glyph.color != DARK.text || glyph.x < 40.0 || glyph.x >= 399.0 || y < 0.0 {
                    continue;
                }
                let at = view.position_at(glyph.x + 1.0, y, &viewport(160));
                let found = view
                    .text
                    .chunks(at..view.text.len_bytes())
                    .flat_map(str::chars)
                    .next();
                if index == 0 || !glyph.is_with(&glyphs[index - 1]) {
                    assert_eq!(
                        found,
                        Some(glyph.character),
                        "{:?} at {glyph:?}",
                        place(&view)
                    );
                    looked_at += 1;
                }
            }
        }
        assert!(looked_at > 20_000, "{looked_at}");
    }
}
