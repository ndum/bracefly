//! The screen of a terminal: what the control sequences of the programs in it
//! do, after the terminals of DEC and xterm, for which programs are written
//! that know `xterm-256color`.
//!
//! There are two screens. The first one has a past, the lines that have left it
//! upwards; the second one is for programs that fill the window, such as an
//! editor or a pager, and leaves the first one as it was.
//!
//! Lines have numbers that go through the past and the screen, so that a
//! selection stays with its text while more comes.

use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

use super::Size;
use super::parser::{Actions, Parser, Sequence};
use super::past::Past;
use super::row::{Kind, Marks, Paint, Row, Style, width};

/// How far apart the places of the tab are at first.
const TAB: usize = 8;
/// The narrowest terminal, in which a wide character still has room.
const LEAST_COLUMNS: usize = 2;
/// How long a program may hold a frame back that it says is not whole.
const LONGEST_HOLD: Duration = Duration::from_millis(150);

/// The shape of the cursor, as far as a program chose one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shape {
    /// That of the terminal.
    #[default]
    Usual,
    Block,
    Underline,
    Bar,
}

/// Which moves of the mouse a program wants to know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MouseUse {
    /// None: the mouse is for the terminal.
    #[default]
    None,
    /// Its buttons.
    Buttons,
    /// Its moves as well, while a button is held.
    Drags,
    /// Every move.
    Moves,
}

/// What a program has switched on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Modes {
    /// Text goes on in the next line at the end of one.
    wraps: bool,
    /// Text moves what stands behind it.
    inserts: bool,
    /// Places count from the region that scrolls.
    from_region: bool,
    /// A line feed goes to the start of the line, too.
    returns: bool,
    shows_cursor: bool,
    /// The whole screen has its two colours changed.
    pub(crate) is_reversed: bool,
    /// The arrow keys send what programs that fill the screen expect.
    pub(crate) has_own_arrows: bool,
    /// Pasted text comes between marks.
    pub(crate) marks_pasted: bool,
    /// The program wants to know when the terminal gets and loses the keys.
    pub(crate) wants_focus: bool,
    pub(crate) mouse: MouseUse,
    /// Places of the mouse come as numbers, which know no last column.
    pub(crate) has_wide_mouse: bool,
    /// The wheel sends the arrow keys on the second screen.
    pub(crate) wheel_is_arrows: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            wraps: true,
            inserts: false,
            from_region: false,
            returns: false,
            shows_cursor: true,
            is_reversed: false,
            has_own_arrows: false,
            marks_pasted: false,
            wants_focus: false,
            mouse: MouseUse::None,
            has_wide_mouse: false,
            wheel_is_arrows: true,
        }
    }
}

/// The colours that a program can ask for, each as red, green and blue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tones {
    pub(crate) front: [u8; 3],
    pub(crate) back: [u8; 3],
    pub(crate) cursor: [u8; 3],
    /// The sixteen with a name.
    pub(crate) named: [[u8; 3]; 16],
}

/// Where the next character goes and how it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cursor {
    row: usize,
    column: usize,
    /// Whether it stands behind the last cell of its line: the next character
    /// goes to the next line.
    is_behind: bool,
    style: Style,
    /// Whether each of the two sets of characters is that with the lines.
    has_lines: [bool; 2],
    /// Which of them counts.
    set: usize,
}

/// A place in the lines: the number of a line and a column in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    pub(crate) line: u64,
    pub(crate) column: usize,
}

/// The screen.
#[derive(Debug)]
pub(crate) struct Screen {
    /// Whether the console of Windows stands between the program and this
    /// screen: see [`Running::has_console`](super::Running::has_console).
    has_console: bool,
    columns: usize,
    rows: Vec<Row>,
    /// The lines of the screen that does not show.
    others: Vec<Row>,
    is_second: bool,
    past: Past,
    cursor: Cursor,
    /// What a program kept of the cursor on each screen, with whether places
    /// counted from the region.
    kept: [(Cursor, bool); 2],
    /// The lines that scroll.
    region: Range<usize>,
    /// Whether the tab stops at each column.
    stops: Vec<bool>,
    modes: Modes,
    shape: Shape,
    tones: Tones,
    /// The last character, which a sequence can repeat.
    last: Option<char>,
    /// What the program is told for what it asked.
    answers: Vec<u8>,
    /// Since when it holds its frame back.
    held: Option<Instant>,
}

/// The parser and the screen that it fills.
#[derive(Debug)]
pub(crate) struct Emulator {
    parser: Parser,
    pub(crate) screen: Screen,
}

impl Emulator {
    pub(crate) fn new(size: Size, tones: Tones, has_console: bool) -> Self {
        Self {
            parser: Parser::default(),
            screen: Screen::new(size, tones, has_console),
        }
    }

    /// Shows what a program wrote, and returns what it is told in return.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.feed(bytes, &mut self.screen);
        std::mem::take(&mut self.screen.answers)
    }
}

fn lines(columns: usize, rows: usize) -> Vec<Row> {
    vec![Row::new(columns, Style::default()); rows]
}

fn stops(columns: Range<usize>) -> impl Iterator<Item = bool> {
    columns.map(|column| column.is_multiple_of(TAB))
}

/// The columns and the rows of a terminal of `size`.
fn counts(size: Size) -> (usize, usize) {
    let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
    (columns.max(LEAST_COLUMNS), rows.max(1))
}

impl Screen {
    fn new(size: Size, tones: Tones, has_console: bool) -> Self {
        let (columns, rows) = counts(size);
        Self {
            has_console,
            columns,
            rows: lines(columns, rows),
            others: Vec::new(),
            is_second: false,
            past: Past::default(),
            cursor: Cursor::default(),
            kept: <[(Cursor, bool); 2]>::default(),
            region: 0..rows,
            stops: stops(0..columns).collect(),
            modes: Modes::default(),
            shape: Shape::Usual,
            tones,
            last: None,
            answers: Vec::new(),
            held: None,
        }
    }

    pub(crate) const fn modes(&self) -> &Modes {
        &self.modes
    }

    /// Whether a program fills the screen.
    pub(crate) const fn is_second(&self) -> bool {
        self.is_second
    }

    /// Whether the program says that it is not done with its frame yet.
    pub(crate) fn is_held(&self) -> bool {
        self.held
            .is_some_and(|since| since.elapsed() < LONGEST_HOLD)
    }

    pub(crate) const fn set_tones(&mut self, tones: Tones) {
        self.tones = tones;
    }

    /// The numbers of all lines: those of the past and those of the screen. On
    /// the second screen there is no past.
    pub(crate) fn lines(&self) -> Range<u64> {
        let first = if self.is_second {
            self.top()
        } else {
            self.past.first()
        };
        first..self.top() + self.rows.len() as u64
    }

    /// The number of the first line on the screen.
    pub(crate) fn top(&self) -> u64 {
        self.past.end()
    }

    /// Line `number`, which has as many cells as the screen or as its text.
    pub(crate) fn line(&self, number: u64) -> Option<Cow<'_, Row>> {
        if let Some(line) = self.past.line(number) {
            return Some(Cow::Owned(line.unpacked()));
        }
        let row = usize::try_from(number.checked_sub(self.top())?).ok()?;
        self.rows.get(row).map(Cow::Borrowed)
    }

    /// The place and the shape of the cursor, unless the program hides it.
    pub(crate) fn cursor(&self) -> Option<(Place, Shape)> {
        let place = Place {
            line: self.top() + self.cursor.row as u64,
            column: self.cursor.column,
        };
        self.modes.shows_cursor.then_some((place, self.shape))
    }

    /// The text from `from` up to `to`. Lines that belong together have no line
    /// feed between them, and spaces at the end of a line are left out, but not
    /// those in the middle of one where the text ends.
    pub(crate) fn text(&self, from: Place, to: Place) -> String {
        let mut text = String::new();
        for number in from.line..=to.line {
            let Some(row) = self.line(number) else {
                continue;
            };
            let length = row.text_length();
            let start = if number == from.line { from.column } else { 0 };
            let end = if number == to.line { to.column } else { length };
            for column in start.min(length)..end.min(length) {
                let cell = row.cells()[column];
                // What nobody sees is not copied, because it could be a command.
                if cell.style.marks.has(Marks::HIDDEN) {
                    text.push(' ');
                } else if !matches!(cell.kind, Kind::Rest | Kind::Gap) {
                    text.extend(row.text(column));
                }
            }
            let goes_on = number < to.line;
            if !row.wraps && (goes_on || end >= length) {
                text.truncate(text.trim_end_matches(' ').len());
                text.extend(goes_on.then_some('\n'));
            }
        }
        text
    }

    /// Keeps at most the last `most` lines above the screen from now on.
    pub(crate) fn keep(&mut self, most: usize) {
        self.past.keep(most);
    }

    /// Forgets the lines of the past.
    pub(crate) fn forget_past(&mut self) {
        self.past.clear();
    }

    /// Gives the screen another size. The lines of the first screen break anew,
    /// with other numbers at another width;
    /// what has no room any more goes into the past, and comes back from there
    /// when the screen grows. Behind the console of Windows the lines that are
    /// new stay empty: it draws its screen again after a change of its size and
    /// knows nothing of the past.
    pub(crate) fn resize(&mut self, size: Size) {
        let (columns, rows) = counts(size);
        if (columns, rows) == (self.columns, self.rows.len()) {
            return;
        }
        if columns != self.columns {
            self.past.reflow(columns, self.rows.len());
        }
        let mut first = std::mem::take(if self.is_second {
            &mut self.others
        } else {
            &mut self.rows
        });
        let mut cursor = if self.is_second {
            self.kept[0].0
        } else {
            self.cursor
        };
        self.break_anew(&mut first, &mut cursor, (columns, rows));
        if self.is_second {
            self.others = first;
            self.kept[0].0 = cursor;
            // Who fills the screen draws it again.
            for row in &mut self.rows {
                row.set_columns(columns);
            }
            self.rows.resize(rows, Row::new(columns, Style::default()));
            self.cursor.row = self.cursor.row.min(rows - 1);
            self.cursor.column = self.cursor.column.min(columns - 1);
            self.cursor.is_behind = false;
        } else {
            self.rows = first;
            self.others.clear();
            self.cursor = cursor;
        }
        let known = self.stops.len();
        self.stops.extend(stops(known..columns.max(known)));
        self.columns = columns;
        self.region = 0..rows;
    }

    /// Breaks the lines `rows` of the first screen anew for one of `columns`
    /// and `count` lines, with `cursor` at the same character.
    fn break_anew(
        &mut self,
        rows: &mut Vec<Row>,
        cursor: &mut Cursor,
        (columns, count): (usize, usize),
    ) {
        let old = std::mem::take(rows);
        let was_full =
            old.last().is_some_and(|row| row.length() > 0) || cursor.row + 1 == old.len();
        // The empty lines at the end are no text.
        let last = old.iter().rposition(|row| row.length() > 0);
        let used = last.map_or(0, |last| last + 1).max(cursor.row + 1);
        let mut open: Option<Row> = None;
        // Where the cursor stands in the line that is open.
        let mut at = None;
        for (index, row) in old.into_iter().take(used).enumerate() {
            let is_last = index + 1 == used;
            let wraps = row.wraps && !is_last;
            let mut whole = open.take().unwrap_or_default();
            let begins = whole.text_length();
            whole.append(&row);
            if index == cursor.row {
                at = Some(begins + cursor.column + usize::from(cursor.is_behind));
            }
            if wraps {
                open = Some(whole);
                continue;
            }
            // Behind the text only the cells before the cursor count.
            let cells = whole.length().max(at.unwrap_or(0));
            whole.wraps = false;
            whole.truncate(cells);
            let starts = whole.breaks(columns);
            if let Some(at) = at.take() {
                let line = starts.partition_point(|start| *start <= at) - 1;
                cursor.row = rows.len() + line;
                let column = at - starts[line];
                cursor.is_behind = column >= columns;
                cursor.column = column.min(columns - 1);
            }
            rows.extend(whole.split(columns, &starts));
        }
        // The cursor stays in sight.
        let over = rows.len().saturating_sub(count).min(cursor.row);
        for row in rows.drain(..over) {
            self.past.push(&row);
        }
        cursor.row -= over;
        rows.truncate(count);
        if was_full && !self.has_console {
            while rows.len() < count
                && let Some(line) = self.past.pop()
            {
                let mut row = line.unpacked();
                let length = row.cells().len();
                row.set_columns(columns);
                if line.wraps {
                    row.go_on(length.min(columns));
                }
                rows.insert(0, row);
                cursor.row += 1;
            }
        }
        rows.resize(count, Row::new(columns, Style::default()));
    }

    /// The row that the cursor is in.
    fn row(&mut self) -> &mut Row {
        &mut self.rows[self.cursor.row]
    }

    /// Goes to the next line when the last character took the last cell.
    fn wrap_if_behind(&mut self) {
        if std::mem::take(&mut self.cursor.is_behind) && self.modes.wraps {
            let columns = self.columns;
            self.wrap(columns);
        }
    }

    /// Goes on in the next line, behind the first `length` cells of this one.
    fn wrap(&mut self, length: usize) {
        self.row().go_on(length);
        self.cursor.column = 0;
        self.line_feed();
    }

    /// Writes `text`, characters of ASCII.
    fn write(&mut self, mut text: &[u8]) {
        while !text.is_empty() {
            self.wrap_if_behind();
            let Cursor {
                row, column, style, ..
            } = self.cursor;
            let (now, later) = text.split_at(text.len().min(self.columns - column));
            let row = &mut self.rows[row];
            if self.modes.inserts {
                row.insert(column, now.len(), style);
            }
            row.write(column, now, style);
            self.advance(now.len());
            text = later;
        }
    }

    /// Writes `character`.
    fn put(&mut self, character: char) {
        // A control character of eight bits means nothing here.
        if character.is_control() {
            return;
        }
        let cells = width(character);
        if cells == 0 {
            // What selects the look of an emoji has room for that only where it
            // gets a cell.
            let is_nothing = !self.has_console && matches!(character, '\u{FE00}'..='\u{FE0F}');
            let before = self.cursor.column.checked_sub(1);
            let behind = self.cursor.is_behind.then_some(self.cursor.column);
            if let Some(column) = behind.or(before).filter(|_| !is_nothing) {
                self.row().mark(column, character);
            }
            if self.has_console {
                self.wrap_if_behind();
                let Cursor { column, style, .. } = self.cursor;
                self.row().leave(column, style);
                self.advance(1);
            }
            return;
        }
        self.wrap_if_behind();
        if self.cursor.column + cells > self.columns {
            if self.modes.wraps {
                let length = self.cursor.column;
                self.wrap(length);
            } else {
                self.cursor.column = self.columns - cells;
            }
        }
        let Cursor {
            row, column, style, ..
        } = self.cursor;
        let row = &mut self.rows[row];
        if self.modes.inserts {
            row.insert(column, cells, style);
        }
        row.put(column, character, cells, style);
        self.advance(cells);
    }

    /// Moves the cursor behind `cells` cells that were written.
    fn advance(&mut self, cells: usize) {
        let column = self.cursor.column + cells;
        self.cursor.is_behind = column >= self.columns;
        self.cursor.column = column.min(self.columns - 1);
    }

    fn line_feed(&mut self) {
        self.cursor.is_behind = false;
        if self.cursor.row + 1 == self.region.end {
            self.scroll_up(1);
        } else if self.cursor.row + 1 < self.rows.len() {
            self.cursor.row += 1;
        }
    }

    fn reverse_line_feed(&mut self) {
        self.cursor.is_behind = false;
        if self.cursor.row == self.region.start {
            self.scroll_down(self.region.start, 1);
        } else {
            self.cursor.row = self.cursor.row.saturating_sub(1);
        }
    }

    /// Moves the lines of the region up by `count`. Those that leave the top of
    /// the first screen go into the past.
    fn scroll_up(&mut self, count: usize) {
        let count = count.min(self.region.len());
        if self.region.start == 0 && !self.is_second {
            for row in &self.rows[..count] {
                self.past.push(row);
            }
        }
        self.take_lines(self.region.start, count);
    }

    /// Takes `count` lines of the region out at `row`; those below move up.
    fn take_lines(&mut self, row: usize, count: usize) {
        let moving = &mut self.rows[row..self.region.end];
        let count = count.min(moving.len());
        moving.rotate_left(count);
        let left = moving.len() - count;
        for row in &mut moving[left..] {
            row.clear(self.cursor.style);
        }
    }

    /// Puts `count` empty lines into the region at `row`; those below move
    /// down, and the last ones are lost.
    fn scroll_down(&mut self, row: usize, count: usize) {
        let moving = &mut self.rows[row..self.region.end];
        let count = count.min(moving.len());
        moving.rotate_right(count);
        for row in &mut moving[..count] {
            row.clear(self.cursor.style);
        }
    }

    /// Goes to `row` and `column`, which count from the region where a program
    /// wants that.
    fn go_to(&mut self, row: usize, column: usize) {
        let (first, last) = if self.modes.from_region {
            (self.region.start, self.region.end - 1)
        } else {
            (0, self.rows.len() - 1)
        };
        self.cursor.row = (first + row).min(last);
        self.cursor.column = column.min(self.columns - 1);
        self.cursor.is_behind = false;
    }

    /// Moves by `down` lines and `right` columns; the edges of the region stop
    /// a move that begins inside of it.
    fn go_by(&mut self, down: isize, right: isize) {
        let Cursor { row, column, .. } = self.cursor;
        let first = if row >= self.region.start {
            self.region.start
        } else {
            0
        };
        let last = if row < self.region.end {
            self.region.end - 1
        } else {
            self.rows.len() - 1
        };
        self.cursor.row = row.saturating_add_signed(down).clamp(first, last);
        let column = column.saturating_add_signed(right);
        self.cursor.column = column.min(self.columns - 1);
        self.cursor.is_behind = false;
    }

    /// Goes to the next place of the tab, `count` times.
    fn tab(&mut self, count: usize) {
        for _ in 0..count.min(self.columns) {
            let mut behind = self.cursor.column + 1..self.columns;
            let next = behind.find(|column| self.stops[*column]);
            self.cursor.column = next.unwrap_or(self.columns - 1);
        }
    }

    fn tab_back(&mut self, count: usize) {
        for _ in 0..count.min(self.columns) {
            let mut before = (0..self.cursor.column).rev();
            self.cursor.column = before.find(|column| self.stops[*column]).unwrap_or(0);
        }
        self.cursor.is_behind = false;
    }

    /// Erases a part of the line: behind the cursor with 0, before it with 1,
    /// all of it with 2.
    fn erase_in_line(&mut self, part: u16) {
        let Cursor { column, style, .. } = self.cursor;
        let columns = match part {
            0 => column..self.columns,
            1 => 0..column + 1,
            2 => 0..self.columns,
            _ => return,
        };
        self.row().erase(columns, style);
    }

    /// Erases a part of the screen in the same way, or with 3 the past.
    fn erase_in_screen(&mut self, part: u16) {
        let Cursor { row, style, .. } = self.cursor;
        let rows = match part {
            0 => row + 1..self.rows.len(),
            1 => 0..row,
            2 => 0..self.rows.len(),
            3 => {
                self.past.clear();
                return;
            }
            _ => return,
        };
        for row in &mut self.rows[rows] {
            row.clear(style);
        }
        if part < 2 {
            self.erase_in_line(part);
        }
    }

    fn keep_cursor(&mut self) {
        self.kept[usize::from(self.is_second)] = (self.cursor, self.modes.from_region);
    }

    fn give_cursor_back(&mut self) {
        let (cursor, from_region) = self.kept[usize::from(self.is_second)];
        self.cursor = Cursor {
            row: cursor.row.min(self.rows.len() - 1),
            column: cursor.column.min(self.columns - 1),
            ..cursor
        };
        self.modes.from_region = from_region;
    }

    /// Shows the second screen, which begins empty, or the first one again.
    fn show_second(&mut self, is_second: bool) {
        if is_second == self.is_second {
            return;
        }
        self.is_second = is_second;
        std::mem::swap(&mut self.rows, &mut self.others);
        if is_second {
            // The memory of the second one is there only while it shows.
            self.rows = lines(self.columns, self.others.len());
        } else {
            self.others = Vec::new();
        }
        self.region = 0..self.rows.len();
    }

    /// Everything as at the start, but for the past.
    fn reset(&mut self) {
        self.show_second(false);
        for row in &mut self.rows {
            row.clear(Style::default());
        }
        self.cursor = Cursor::default();
        self.kept = <[(Cursor, bool); 2]>::default();
        self.region = 0..self.rows.len();
        self.stops = stops(0..self.columns).collect();
        self.modes = Modes::default();
        self.shape = Shape::Usual;
        self.held = None;
    }

    /// Switches the mode `number` of the terminal's own; what this one does
    /// not know stays without a trace.
    fn switch(&mut self, number: u16, is_on: bool) {
        let modes = &mut self.modes;
        let mouse = |kind: MouseUse| if is_on { kind } else { MouseUse::None };
        match number {
            1 => modes.has_own_arrows = is_on,
            5 => modes.is_reversed = is_on,
            6 => {
                modes.from_region = is_on;
                self.go_to(0, 0);
            }
            7 => modes.wraps = is_on,
            25 => modes.shows_cursor = is_on,
            47 | 1047 => self.show_second(is_on),
            1048 if is_on => self.keep_cursor(),
            1048 => self.give_cursor_back(),
            1049 if is_on && !self.is_second => {
                self.keep_cursor();
                self.show_second(true);
            }
            1049 if !is_on && self.is_second => {
                self.show_second(false);
                self.give_cursor_back();
            }
            1000 => modes.mouse = mouse(MouseUse::Buttons),
            1002 => modes.mouse = mouse(MouseUse::Drags),
            1003 => modes.mouse = mouse(MouseUse::Moves),
            1004 => modes.wants_focus = is_on,
            1006 => modes.has_wide_mouse = is_on,
            1007 => modes.wheel_is_arrows = is_on,
            2004 => modes.marks_pasted = is_on,
            2026 => self.held = is_on.then(Instant::now),
            _ => {}
        }
    }

    /// Whether the mode `number` is on; `None` for one that is not known.
    fn mode(&self, number: u16) -> Option<bool> {
        let modes = &self.modes;
        Some(match number {
            1 => modes.has_own_arrows,
            5 => modes.is_reversed,
            6 => modes.from_region,
            7 => modes.wraps,
            25 => modes.shows_cursor,
            47 | 1047 | 1049 => self.is_second,
            1000 => modes.mouse == MouseUse::Buttons,
            1002 => modes.mouse == MouseUse::Drags,
            1003 => modes.mouse == MouseUse::Moves,
            1004 => modes.wants_focus,
            1006 => modes.has_wide_mouse,
            1007 => modes.wheel_is_arrows,
            2004 => modes.marks_pasted,
            2026 => self.is_held(),
            _ => return None,
        })
    }

    fn answer(&mut self, text: &str) {
        self.answers.extend_from_slice(text.as_bytes());
    }

    /// Changes the look of the characters that come next.
    fn change_style(&mut self, sequence: &Sequence) {
        let numbers = sequence.numbers();
        let style = &mut self.cursor.style;
        let mut index = 0;
        while let Some(number) = numbers.get(index).copied() {
            // The numbers behind colons belong to the one before them.
            let start = index;
            index += 1;
            while sequence.is_joined(index) && index < numbers.len() {
                index += 1;
            }
            let own = &numbers[start + 1..index];
            let marks = &mut style.marks;
            match number {
                0 => *style = Style::default(),
                1 => marks.set(Marks::BOLD, true),
                2 => marks.set(Marks::FAINT, true),
                4 => marks.set(Marks::UNDERLINED, own.first() != Some(&0)),
                7 => marks.set(Marks::REVERSED, true),
                8 => marks.set(Marks::HIDDEN, true),
                9 => marks.set(Marks::STRUCK, true),
                21 => marks.set(Marks::UNDERLINED, true),
                22 => {
                    marks.set(Marks::BOLD, false);
                    marks.set(Marks::FAINT, false);
                }
                24 => marks.set(Marks::UNDERLINED, false),
                27 => marks.set(Marks::REVERSED, false),
                28 => marks.set(Marks::HIDDEN, false),
                29 => marks.set(Marks::STRUCK, false),
                30..=37 => style.front = named(number - 30),
                39 => style.front = Paint::Usual,
                40..=47 => style.back = named(number - 40),
                49 => style.back = Paint::Usual,
                90..=97 => style.front = named(number - 90 + 8),
                100..=107 => style.back = named(number - 100 + 8),
                38 | 48 | 58 => {
                    let paint = if own.is_empty() {
                        let (paint, taken) = mixed(&numbers[index..]);
                        index += taken;
                        paint
                    } else {
                        // Between colons the name of a space can stand before
                        // the three parts.
                        let own = match own {
                            [2, _, parts @ ..] if parts.len() >= 3 => &[&[2], parts].concat(),
                            _ => own,
                        };
                        mixed(own).0
                    };
                    match (number, paint) {
                        (38, Some(paint)) => style.front = paint,
                        (48, Some(paint)) => style.back = paint,
                        // An underline has the colour of its character.
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    /// A colour as an answer: each part with four digits.
    fn tone(tone: [u8; 3]) -> String {
        let [red, green, blue] = tone.map(|part| format!("{part:02x}{part:02x}"));
        format!("rgb:{red}/{green}/{blue}")
    }
}

/// The colour with the number `number` among those with a name.
fn named(number: u16) -> Paint {
    Paint::Numbered(u8::try_from(number).unwrap_or_default())
}

/// The colour that `numbers` tell behind a 38 or a 48, and how many of them
/// that takes.
fn mixed(numbers: &[u16]) -> (Option<Paint>, usize) {
    let part = |number: u16| u8::try_from(number).ok();
    match *numbers {
        [5, number, ..] => (part(number).map(Paint::Numbered), 2),
        [2, red, green, blue, ..] => {
            let parts = part(red).zip(part(green)).zip(part(blue));
            (parts.map(|((r, g), b)| Paint::Mixed(r, g, b)), 4)
        }
        _ => (None, numbers.len()),
    }
}

/// The sign that `character` stands for in the set with the lines, which
/// older programs draw their boxes with.
const fn line_sign(character: char) -> char {
    match character {
        '`' => '\u{25C6}',
        'a' => '\u{2592}',
        'f' => '\u{B0}',
        'g' => '\u{B1}',
        'j' => '\u{2518}',
        'k' => '\u{2510}',
        'l' => '\u{250C}',
        'm' => '\u{2514}',
        'n' => '\u{253C}',
        'o' => '\u{23BA}',
        'p' => '\u{23BB}',
        'q' => '\u{2500}',
        'r' => '\u{23BC}',
        's' => '\u{23BD}',
        't' => '\u{251C}',
        'u' => '\u{2524}',
        'v' => '\u{2534}',
        'w' => '\u{252C}',
        'x' => '\u{2502}',
        'y' => '\u{2264}',
        'z' => '\u{2265}',
        '{' => '\u{3C0}',
        '|' => '\u{2260}',
        '}' => '\u{A3}',
        '~' => '\u{B7}',
        other => other,
    }
}

impl Actions for Screen {
    fn print(&mut self, text: &str) {
        let has_lines = self.cursor.has_lines[self.cursor.set];
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let plain = rest.bytes().position(|byte| !byte.is_ascii());
            let plain = plain.unwrap_or(rest.len());
            if plain > 0 && !has_lines {
                let (now, later) = rest.split_at(plain);
                self.write(now.as_bytes());
                rest = later;
            } else {
                self.put(if has_lines { line_sign(first) } else { first });
                rest = &rest[first.len_utf8()..];
            }
        }
        self.last = text.chars().next_back();
    }

    fn control(&mut self, byte: u8) {
        match byte {
            0x08 => self.go_by(0, -1),
            b'\t' => self.tab(1),
            b'\n' | 0x0B | 0x0C => {
                self.line_feed();
                if self.modes.returns {
                    self.cursor.column = 0;
                }
            }
            b'\r' => {
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            0x0E => self.cursor.set = 1,
            0x0F => self.cursor.set = 0,
            // The bell among them: this terminal is a quiet one.
            _ => {}
        }
    }

    fn escape(&mut self, between: u8, last: u8) {
        match (between, last) {
            (0, b'7') => self.keep_cursor(),
            (0, b'8') => self.give_cursor_back(),
            (0, b'D') => self.line_feed(),
            (0, b'E') => {
                self.line_feed();
                self.cursor.column = 0;
            }
            (0, b'H') => self.stops[self.cursor.column] = true,
            (0, b'M') => self.reverse_line_feed(),
            (0, b'Z') => self.answer(ABOUT),
            (0, b'c') => self.reset(),
            (b'(', set) => self.cursor.has_lines[0] = set == b'0',
            (b')', set) => self.cursor.has_lines[1] = set == b'0',
            (b'#', b'8') => {
                for row in &mut self.rows {
                    row.clear(Style::default());
                    row.write(0, &vec![b'E'; self.columns], Style::default());
                }
            }
            _ => {}
        }
    }

    fn sequence(&mut self, sequence: &Sequence, last: u8) {
        let signed = |index: usize| isize::try_from(sequence.steps(index)).unwrap_or(isize::MAX);
        let place = |index: usize| sequence.steps(index) - 1;
        let part = sequence.or(0, 0);
        let style = self.cursor.style;
        match (sequence.mark, sequence.between, last) {
            (0, 0, b'@') => {
                let column = self.cursor.column;
                self.row().insert(column, sequence.steps(0), style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'A') => self.go_by(-signed(0), 0),
            (0, 0, b'B' | b'e') => self.go_by(signed(0), 0),
            (0, 0, b'C' | b'a') => self.go_by(0, signed(0)),
            (0, 0, b'D') => self.go_by(0, -signed(0)),
            (0, 0, b'E') => {
                self.go_by(signed(0), 0);
                self.cursor.column = 0;
            }
            (0, 0, b'F') => {
                self.go_by(-signed(0), 0);
                self.cursor.column = 0;
            }
            (0, 0, b'G' | b'`') => {
                self.cursor.column = place(0).min(self.columns - 1);
                self.cursor.is_behind = false;
            }
            (0, 0, b'H' | b'f') => self.go_to(place(0), place(1)),
            (0, 0, b'I') => self.tab(sequence.steps(0)),
            (0, 0, b'J') | (b'?', 0, b'J') => self.erase_in_screen(part),
            (0, 0, b'K') | (b'?', 0, b'K') => self.erase_in_line(part),
            (0, 0, b'L') if self.region.contains(&self.cursor.row) => {
                self.scroll_down(self.cursor.row, sequence.steps(0));
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            (0, 0, b'M') if self.region.contains(&self.cursor.row) => {
                self.take_lines(self.cursor.row, sequence.steps(0));
                self.cursor.column = 0;
                self.cursor.is_behind = false;
            }
            (0, 0, b'P') => {
                let column = self.cursor.column;
                self.row().remove(column, sequence.steps(0), style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'S') => self.scroll_up(sequence.steps(0)),
            (0, 0, b'T') => self.scroll_down(self.region.start, sequence.steps(0)),
            (0, 0, b'X') => {
                let column = self.cursor.column;
                let end = column.saturating_add(sequence.steps(0));
                self.row().erase(column..end, style);
                self.cursor.is_behind = false;
            }
            (0, 0, b'Z') => self.tab_back(sequence.steps(0)),
            (0, 0, b'b') => {
                // Programs repeat a character within its line.
                let most = self.columns;
                if let Some(last) = self.last {
                    let text = last.to_string().repeat(sequence.steps(0).min(most));
                    self.print(&text);
                }
            }
            (0, 0, b'c') if part == 0 => self.answer(ABOUT),
            (b'>', 0, b'c') if part == 0 => self.answer(ABOUT_MORE),
            (0, 0, b'd') => {
                let column = self.cursor.column;
                self.go_to(place(0), column);
            }
            (0, 0, b'g') => match part {
                0 => self.stops[self.cursor.column] = false,
                3 => self.stops.fill(false),
                _ => {}
            },
            (0, 0, b'h' | b'l') => {
                for number in sequence.numbers() {
                    match number {
                        4 => self.modes.inserts = last == b'h',
                        20 => self.modes.returns = last == b'h',
                        _ => {}
                    }
                }
            }
            (b'?', 0, b'h' | b'l') => {
                for number in sequence.numbers() {
                    self.switch(*number, last == b'h');
                }
            }
            (0, 0, b'm') => self.change_style(sequence),
            (0, 0, b'n') if part == 5 => self.answer("\x1B[0n"),
            (0 | b'?', 0, b'n') if part == 6 => {
                let Cursor { row, column, .. } = self.cursor;
                let first = if self.modes.from_region {
                    self.region.start
                } else {
                    0
                };
                let mark = if sequence.mark == 0 { "" } else { "?" };
                let row = row + 1 - first;
                self.answer(&format!("\x1B[{mark}{row};{}R", column + 1));
            }
            (0, b'!', b'p') => {
                self.modes = Modes {
                    mouse: self.modes.mouse,
                    has_wide_mouse: self.modes.has_wide_mouse,
                    ..Modes::default()
                };
                self.region = 0..self.rows.len();
                self.cursor.style = Style::default();
                self.cursor.has_lines = [false; 2];
                self.cursor.set = 0;
                self.kept[usize::from(self.is_second)] = (Cursor::default(), false);
            }
            (b'?', b'$', b'p') => {
                let state = match self.mode(part) {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                };
                self.answer(&format!("\x1B[?{part};{state}$y"));
            }
            (b'>', 0, b'q') if part == 0 => {
                let version = crate::VERSION;
                self.answer(&format!("\x1BP>|Bracefly {version}\x1B\\"));
            }
            (0, b' ', b'q') => {
                self.shape = match part {
                    1 | 2 => Shape::Block,
                    3 | 4 => Shape::Underline,
                    5 | 6 => Shape::Bar,
                    _ => Shape::Usual,
                }
            }
            (0, 0, b'r') => {
                let rows = self.rows.len();
                let (start, end) = (place(0), usize::from(sequence.or(1, u16::MAX)).min(rows));
                if start + 1 < end {
                    self.region = start..end;
                    self.go_to(0, 0);
                }
            }
            (0, 0, b's') => self.keep_cursor(),
            (0, 0, b'u') => self.give_cursor_back(),
            (0, 0, b't') if part == 18 => {
                let (rows, columns) = (self.rows.len(), self.columns);
                self.answer(&format!("\x1B[8;{rows};{columns}t"));
            }
            _ => {}
        }
    }

    /// Answers a program that asks for a colour, by which it learns whether the
    /// ground is light or dark. Everything else is about the window, which is
    /// the editor's.
    fn command(&mut self, text: &[u8]) {
        let Ok(text) = str::from_utf8(text) else {
            return;
        };
        let mut parts = text.split(';');
        let number = parts.next().unwrap_or_default();
        let tones = &self.tones;
        match number {
            "4" => {
                let mut answer = String::new();
                while let (Some(index), Some("?")) = (parts.next(), parts.next()) {
                    if let Ok(index) = index.parse::<u8>() {
                        let tone = Self::tone(tone_of(tones, index));
                        answer += &format!("\x1B]4;{index};{tone}\x1B\\");
                    }
                }
                self.answer(&answer);
            }
            "10" | "11" | "12" if parts.next() == Some("?") => {
                let tone = Self::tone(match number {
                    "10" => tones.front,
                    "11" => tones.back,
                    _ => tones.cursor,
                });
                self.answer(&format!("\x1B]{number};{tone}\x1B\\"));
            }
            _ => {}
        }
    }
}

/// What the terminal says it is: one with the sequences of the VT220 and with
/// colours.
const ABOUT: &str = "\x1B[?62;22c";
/// And which version of that, as xterm says it, by which programs tell what
/// they can use of the mouse.
const ABOUT_MORE: &str = "\x1B[>0;276;0c";

/// The colour with the number `index` among the 256: sixteen with a name, a
/// cube of 6 by 6 by 6, and 24 grays.
pub(crate) fn tone_of(tones: &Tones, index: u8) -> [u8; 3] {
    match index {
        0..=15 => tones.named[usize::from(index)],
        16..=231 => {
            let index = index - 16;
            let step = |part: u8| if part == 0 { 0 } else { 55 + 40 * part };
            [index / 36, index / 6 % 6, index % 6].map(step)
        }
        232.. => [8 + 10 * (index - 232); 3],
    }
}

#[cfg(test)]
mod tests;
