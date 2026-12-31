//! A line of a terminal: characters in cells, each with its colours, and the
//! same line in little memory once it has left the screen.

use std::ops::Range;

use crate::unicode::{self, GraphemeBreak};

/// The colour of a character or of its ground, as a program names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Paint {
    /// That of the terminal.
    #[default]
    Usual,
    /// One of the 256 with a number, of which the first sixteen have names.
    Numbered(u8),
    /// One by its parts of red, green and blue.
    Mixed(u8, u8, u8),
}

/// How a character looks beside its colours; several at once are possible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Marks(u8);

impl Marks {
    pub(crate) const BOLD: Self = Self(1);
    pub(crate) const FAINT: Self = Self(1 << 1);
    pub(crate) const UNDERLINED: Self = Self(1 << 2);
    pub(crate) const STRUCK: Self = Self(1 << 3);
    /// The colours of the character and of its ground change places.
    pub(crate) const REVERSED: Self = Self(1 << 4);
    pub(crate) const HIDDEN: Self = Self(1 << 5);

    pub(crate) const fn has(self, mark: Self) -> bool {
        self.0 & mark.0 != 0
    }

    pub(super) const fn set(&mut self, mark: Self, is_on: bool) {
        if is_on {
            self.0 |= mark.0;
        } else {
            self.0 &= !mark.0;
        }
    }
}

/// The colours and the marks of a character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Style {
    pub(crate) front: Paint,
    pub(crate) back: Paint,
    pub(crate) marks: Marks,
}

impl Style {
    /// What an erased cell keeps of it: the colour of the ground.
    pub(super) fn erased(self) -> Self {
        Self {
            back: self.back,
            ..Self::default()
        }
    }
}

/// What a cell holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A character of one cell.
    #[default]
    Narrow,
    /// The first half of one that takes two.
    Wide,
    /// Its second half.
    Rest,
    /// Nothing that belongs to the text. At the end of a line that goes on in
    /// the next one a character of two cells had no room, or the line was
    /// broken anew; and the console of Windows gives a mark a cell of its own
    /// behind the character that it stands over.
    Gap,
}

/// A cell of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) character: char,
    pub(crate) style: Style,
    pub(crate) kind: Kind,
    /// Whether marks without a cell of their own stand over the character,
    /// which its row keeps.
    has_more: bool,
}

impl Cell {
    /// An empty cell on the ground of `style`.
    fn empty(style: Style) -> Self {
        Self {
            character: ' ',
            style: style.erased(),
            kind: Kind::Narrow,
            has_more: false,
        }
    }

    /// Whether nothing of it shows on the ground of the terminal.
    fn is_empty(&self) -> bool {
        self.character == ' ' && self.style == Style::default() && self.kind != Kind::Rest
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self::empty(Style::default())
    }
}

/// How many bytes of marks a character can have over it. More are nothing that
/// anybody writes.
const MOST_MARKS: usize = 32;

/// How many cells `character` takes: none for a mark over the one before and
/// for what steers a text, two for most of East Asia and for emoji.
pub(super) fn width(character: char) -> usize {
    if unicode::is_plain(character) {
        return 1;
    }
    // The skin tones and the halves of flags have a look of their own, though
    // they belong to what stands beside them.
    if matches!(character, '\u{1F3FB}'..='\u{1F3FF}' | '\u{1F1E6}'..='\u{1F1FF}') {
        return 2;
    }
    match unicode::grapheme_break(character) {
        GraphemeBreak::Cr
        | GraphemeBreak::Lf
        | GraphemeBreak::Control
        | GraphemeBreak::Extend
        | GraphemeBreak::Zwj
        | GraphemeBreak::V
        | GraphemeBreak::T => 0,
        _ if unicode::is_wide(character) => 2,
        _ => 1,
    }
}

/// A line of the screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    cells: Vec<Cell>,
    /// Whether the text goes on in the next one, because it was too long.
    pub(super) wraps: bool,
    /// The marks over characters, with the column of each, in no order.
    marks: Vec<(usize, String)>,
}

impl Row {
    /// An empty line of `columns` cells on the ground of `style`.
    pub(super) fn new(columns: usize, style: Style) -> Self {
        Self {
            cells: vec![Cell::empty(style); columns],
            ..Self::default()
        }
    }

    /// The cells.
    pub(crate) fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The characters of the cell `column`: its own and the marks over it.
    pub(crate) fn text(&self, column: usize) -> impl Iterator<Item = char> {
        let cell = &self.cells[column];
        let marks = self.marks.iter().filter(|_| cell.has_more);
        let marks = marks.filter(move |(at, _)| *at == column);
        std::iter::once(cell.character).chain(marks.flat_map(|(_, marks)| marks.chars()))
    }

    /// Empties the line, on the ground of `style`.
    pub(super) fn clear(&mut self, style: Style) {
        self.cells.fill(Cell::empty(style));
        self.marks.clear();
        self.wraps = false;
    }

    /// Notes that the line goes on in the next one after its first `length`
    /// cells.
    pub(super) fn go_on(&mut self, length: usize) {
        self.cut(length);
        self.wraps = true;
        for cell in &mut self.cells[length..] {
            *cell = Cell {
                kind: Kind::Gap,
                ..Cell::empty(cell.style)
            };
        }
    }

    /// Takes away a wide character that would lie on both sides of `column`.
    fn cut(&mut self, column: usize) {
        if self
            .cells
            .get(column)
            .is_some_and(|cell| cell.kind == Kind::Rest)
        {
            self.drop_marks(column - 1..column);
            for cell in &mut self.cells[column - 1..=column] {
                *cell = Cell::empty(cell.style);
            }
        }
    }

    fn drop_marks(&mut self, columns: Range<usize>) {
        if !self.marks.is_empty() {
            self.marks.retain(|(at, _)| !columns.contains(at));
        }
    }

    /// Empties the cells `columns`, on the ground of `style`.
    pub(super) fn erase(&mut self, columns: Range<usize>, style: Style) {
        let columns = columns.start..columns.end.min(self.cells.len());
        if columns.is_empty() {
            return;
        }
        self.cut(columns.start);
        self.cut(columns.end);
        self.drop_marks(columns.clone());
        if columns.end == self.cells.len() {
            self.wraps = false;
        }
        self.cells[columns].fill(Cell::empty(style));
    }

    /// Writes `text`, characters of ASCII that all fit, from `column` on.
    pub(super) fn write(&mut self, column: usize, text: &[u8], style: Style) {
        let end = column + text.len();
        self.cut(column);
        self.cut(end);
        self.drop_marks(column..end);
        self.wraps &= end < self.cells.len();
        for (cell, byte) in self.cells[column..end].iter_mut().zip(text) {
            *cell = Cell {
                character: char::from(*byte),
                style,
                kind: Kind::Narrow,
                has_more: false,
            };
        }
    }

    /// Leaves the cell `column` empty for the mark over the character before it.
    pub(super) fn leave(&mut self, column: usize, style: Style) {
        self.put(column, ' ', 1, style.erased());
        self.cells[column].kind = Kind::Gap;
    }

    /// Writes `character`, which takes `cells` of them and fits, at `column`.
    pub(super) fn put(&mut self, column: usize, character: char, cells: usize, style: Style) {
        self.cut(column);
        self.cut(column + cells);
        self.drop_marks(column..column + cells);
        self.wraps &= column + cells < self.cells.len();
        let mut cell = Cell {
            character,
            style,
            kind: if cells > 1 { Kind::Wide } else { Kind::Narrow },
            has_more: false,
        };
        self.cells[column] = cell;
        if cells > 1 {
            cell.character = ' ';
            cell.kind = Kind::Rest;
            self.cells[column + 1] = cell;
        }
    }

    /// Puts `mark` over the character that the cell `column` belongs to.
    pub(super) fn mark(&mut self, column: usize, mark: char) {
        let mut own = self.cells[..=column].iter();
        let own = own.rposition(|cell| !matches!(cell.kind, Kind::Rest | Kind::Gap));
        let Some(column) = own else {
            return;
        };
        let mut known = self.marks.iter_mut();
        match known.find(|(at, _)| *at == column) {
            Some((_, marks)) if marks.len() < MOST_MARKS => marks.push(mark),
            Some(_) => {}
            None => self.marks.push((column, mark.to_string())),
        }
        self.cells[column].has_more = true;
    }

    /// Makes room for `count` cells at `column`; what goes beyond the end is
    /// lost.
    pub(super) fn insert(&mut self, column: usize, count: usize, style: Style) {
        let count = count.min(self.cells.len() - column);
        self.cut(column);
        self.cut(self.cells.len() - count);
        let end = self.cells.len() - count;
        self.drop_marks(end..self.cells.len());
        self.cells[column..].rotate_right(count);
        self.cells[column..column + count].fill(Cell::empty(style));
        for (at, _) in self.marks.iter_mut().filter(|(at, _)| *at >= column) {
            *at += count;
        }
        self.wraps = false;
    }

    /// Takes out `count` cells at `column`; the rest moves there.
    pub(super) fn remove(&mut self, column: usize, count: usize, style: Style) {
        let count = count.min(self.cells.len() - column);
        self.cut(column);
        self.cut(column + count);
        self.drop_marks(column..column + count);
        self.cells[column..].rotate_left(count);
        let end = self.cells.len() - count;
        self.cells[end..].fill(Cell::empty(style));
        for (at, _) in self.marks.iter_mut().filter(|(at, _)| *at >= column) {
            *at -= count;
        }
        self.wraps = false;
    }

    /// How many cells there are up to the last one in which something shows.
    pub(super) fn length(&self) -> usize {
        let last = self.cells.iter().rposition(|cell| !cell.is_empty());
        last.map_or(0, |last| last + 1)
    }

    /// How many cells the text of the line has: when it goes on in the next one,
    /// also the empty ones at its end count.
    pub(crate) fn text_length(&self) -> usize {
        if !self.wraps {
            return self.length();
        }
        let last = self.cells.iter().rposition(|cell| cell.kind != Kind::Gap);
        last.map_or(0, |last| last + 1)
    }

    /// Leaves out all cells from `length` on.
    pub(super) fn truncate(&mut self, length: usize) {
        self.cells.truncate(length);
    }

    /// Makes the line `columns` cells long; what lies beyond them is lost.
    pub(super) fn set_columns(&mut self, columns: usize) {
        self.cut(columns);
        self.drop_marks(columns..self.cells.len().max(columns));
        self.cells.resize(columns, Cell::default());
    }

    /// The line with `columns` cells, which goes on in the next one if it did before.
    pub(super) fn with_columns(mut self, columns: usize) -> Self {
        let (length, wraps) = (self.cells.len(), self.wraps);
        self.set_columns(columns);
        if wraps {
            self.go_on(length.min(columns));
        }
        self
    }

    /// Adds `next`, in which the text of this line goes on.
    pub(super) fn append(&mut self, next: &Self) {
        self.cells.truncate(self.text_length());
        let own = self.cells.len();
        self.cells.extend_from_slice(&next.cells);
        let marks = next.marks.iter();
        self.marks
            .extend(marks.map(|(at, marks)| (at + own, marks.clone())));
        self.wraps = next.wraps;
    }

    /// Where each line begins when this one, which may be of any length, is
    /// broken into lines of `columns` cells. No wide character is cut.
    pub(super) fn breaks(&self, columns: usize) -> Vec<usize> {
        let mut starts = vec![0];
        let mut start = 0;
        while start + columns < self.cells.len() {
            start += columns;
            if columns > 1 && self.cells[start].kind == Kind::Rest {
                start -= 1;
            }
            starts.push(start);
        }
        starts
    }

    /// The line as lines of `columns` cells that begin at `starts`; the last
    /// one of them goes on in the next line if this one does.
    pub(super) fn split(&self, columns: usize, starts: &[usize]) -> Vec<Self> {
        let all = self.cells.len();
        let ends = starts[1..].iter().copied().chain([all]);
        let part = |(&start, end): (&usize, usize)| Self {
            cells: self.cells[start..end].to_vec(),
            ..Self::default()
        };
        let mut parts: Vec<Self> = starts.iter().zip(ends.clone()).map(part).collect();
        // Each mark goes to its line, instead of each line through all marks: a program
        // can write a line of any length with a mark at every letter.
        for (at, marks) in self.marks.iter().filter(|(at, _)| *at < all) {
            let index = starts.partition_point(|start| start <= at) - 1;
            parts[index].marks.push((at - starts[index], marks.clone()));
        }
        for (part, end) in parts.iter_mut().zip(ends) {
            let length = part.cells.len();
            part.cells.resize(columns, Cell::default());
            if end < all || self.wraps {
                part.go_on(length);
            }
        }
        parts
    }
}

/// Cells of the same look, one after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    cells: u16,
    style: Style,
}

/// What stands in the text of a [`Line`] for a cell that belongs to no character, as the
/// console of Windows has one for a mark. No cell of the screen holds this character.
const GAP: char = '\0';

/// A line that has left the screen: its characters as a text, and the looks in
/// it. What is empty at its end and usual there is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    text: Box<str>,
    runs: Box<[Run]>,
    pub(super) wraps: bool,
}

impl From<&Row> for Line {
    fn from(row: &Row) -> Self {
        let length = row.text_length();
        let mut text = String::with_capacity(length);
        let mut runs: Vec<Run> = Vec::new();
        for (column, cell) in row.cells[..length].iter().enumerate() {
            match runs.last_mut().filter(|run| run.style == cell.style) {
                Some(run) if run.cells < u16::MAX => run.cells += 1,
                _ => runs.push(Run {
                    cells: 1,
                    style: cell.style,
                }),
            }
            match cell.kind {
                Kind::Rest => continue,
                Kind::Gap => {
                    text.push(GAP);
                    continue;
                }
                Kind::Narrow | Kind::Wide => text.push(cell.character),
            }
            if cell.has_more {
                text.extend(row.text(column).skip(1));
            }
        }
        while runs.last().is_some_and(|run| run.style == Style::default()) {
            runs.pop();
        }
        Self {
            text: text.into_boxed_str(),
            runs: runs.into_boxed_slice(),
            wraps: row.wraps,
        }
    }
}

impl Line {
    /// How many cells it takes at most.
    pub(super) fn most_cells(&self) -> usize {
        // No character takes more cells than bytes.
        self.text.len()
    }

    /// The line as one of the screen, as long as its text.
    pub(super) fn unpacked(&self) -> Row {
        let mut row = Row {
            cells: Vec::with_capacity(self.text.len()),
            wraps: self.wraps,
            marks: Vec::new(),
        };
        for character in self.text.chars() {
            if character == GAP {
                row.cells.push(Cell {
                    kind: Kind::Gap,
                    ..Cell::default()
                });
                continue;
            }
            let kind = match width(character) {
                0 if !row.cells.is_empty() => {
                    row.mark(row.cells.len() - 1, character);
                    continue;
                }
                2 => Kind::Wide,
                _ => Kind::Narrow,
            };
            let cell = Cell {
                character,
                kind,
                ..Cell::default()
            };
            row.cells.push(cell);
            if kind == Kind::Wide {
                row.cells.push(Cell {
                    character: ' ',
                    kind: Kind::Rest,
                    ..cell
                });
            }
        }
        let mut cells = row.cells.iter_mut();
        for run in &self.runs {
            for cell in cells.by_ref().take(usize::from(run.cells)) {
                cell.style = run.style;
            }
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, Kind, Line, Marks, Paint, Row, Style, width};

    /// A line of ten cells with `text` from its start.
    fn row(text: &str) -> Row {
        let mut row = Row::new(10, Style::default());
        let mut column = 0;
        for character in text.chars() {
            match width(character) {
                0 => row.mark(column - 1, character),
                cells => {
                    row.put(column, character, cells, Style::default());
                    column += cells;
                }
            }
        }
        row
    }

    /// The line as a text, with a dot for an empty cell and a bar for the
    /// second half of a wide character.
    fn shown(row: &Row) -> String {
        let cells = row.cells().iter().enumerate();
        let texts = cells.map(|(column, cell)| match cell {
            Cell {
                kind: Kind::Rest, ..
            } => "|".to_owned(),
            Cell { character: ' ', .. } => ".".to_owned(),
            _ => row.text(column).collect(),
        });
        texts.collect()
    }

    fn colored(number: u8) -> Style {
        Style {
            back: Paint::Numbered(number),
            ..Style::default()
        }
    }

    #[test]
    fn a_character_takes_no_cell_one_or_two() {
        for (character, cells) in [
            ('a', 1),
            (' ', 1),
            ('\u{E4}', 1),
            ('\u{2500}', 1),
            ('\u{65E5}', 2),
            ('\u{1F600}', 2),
            ('\u{AC00}', 2),
            ('\u{1F3FD}', 2),
            ('\u{1F1E8}', 2),
            ('\u{301}', 0),
            ('\u{200D}', 0),
            ('\u{FE0F}', 0),
            ('\u{200B}', 0),
            ('\u{85}', 0),
        ] {
            assert_eq!(width(character), cells, "{character:?}");
        }
        assert!(size_of::<Cell>() <= 16);
    }

    #[test]
    fn half_a_wide_character_never_stays() {
        let text = "a\u{65E5}\u{672C}b";
        assert_eq!(shown(&row(text)), "a\u{65E5}|\u{672C}|b....");
        // Written over the first half, the second one, and both sides.
        for (column, expected) in [
            (1, "ax.\u{672C}|b...."),
            (2, "a.x\u{672C}|b...."),
            (3, "a\u{65E5}|x.b...."),
        ] {
            let mut row = row(text);
            row.write(column, b"x", Style::default());
            assert_eq!(shown(&row), expected, "{column}");
        }
        let mut one = row(text);
        one.put(2, '\u{8A9E}', 2, Style::default());
        assert_eq!(shown(&one), "a.\u{8A9E}|.b....");
        let mut one = row(text);
        one.erase(2..4, Style::default());
        assert_eq!(shown(&one), "a....b....");
        let mut one = row(text);
        one.set_columns(4);
        assert_eq!(shown(&one), "a\u{65E5}|.");
    }

    #[test]
    fn cells_can_be_put_in_and_taken_out() {
        let mut one = row("ab\u{65E5}c\u{301}d");
        one.insert(1, 2, colored(4));
        assert_eq!(shown(&one), "a..b\u{65E5}|c\u{301}d..");
        assert_eq!(one.cells()[1].style, colored(4));
        assert_eq!(one.cells()[3].style, Style::default());
        one.insert(4, 3, Style::default());
        assert_eq!(shown(&one), "a..b...\u{65E5}|c\u{301}");
        // A wide one that would lie over the end goes.
        one.insert(0, 1, Style::default());
        assert_eq!(shown(&one), ".a..b...\u{65E5}|");
        one.insert(0, 1, Style::default());
        assert_eq!(shown(&one), "..a..b....");
        let mut one = row("ab\u{65E5}c\u{301}d");
        one.remove(1, 2, colored(4));
        assert_eq!(shown(&one), "a.c\u{301}d......");
        assert_eq!(one.cells()[9].style, colored(4));
        one.remove(2, 99, Style::default());
        assert_eq!(shown(&one), "a.........");
    }

    #[test]
    fn marks_stand_over_their_character_and_go_with_it() {
        let mut one = row("e\u{301}\u{302}x\u{65E5}\u{301}");
        assert_eq!(shown(&one), "e\u{301}\u{302}x\u{65E5}\u{301}|......");
        // Behind the second half of a wide one they belong to it as well.
        one.mark(3, '\u{302}');
        assert_eq!(one.text(2).count(), 3);
        one.write(0, b"o", Style::default());
        assert_eq!(shown(&one)[..2], *"ox");
        one.erase(2..3, Style::default());
        assert_eq!(shown(&one), "ox........");
        assert!(one.marks.is_empty());
        // There is an end to them.
        for _ in 0..100 {
            one.mark(0, '\u{301}');
        }
        assert!(one.text(0).count() < 20);
    }

    #[test]
    fn a_line_comes_back_from_its_small_form() {
        let mut one = row("a\u{65E5}e\u{301} ");
        let red = Style {
            front: Paint::Mixed(1, 2, 3),
            marks: Marks::BOLD,
            ..Style::default()
        };
        one.write(6, b"xy", red);
        let line = Line::from(&one);
        assert_eq!(&*line.text, "a\u{65E5}e\u{301}  xy");
        assert_eq!(line.runs.len(), 2);
        let mut back = line.unpacked();
        assert_eq!(back.cells().len(), 8);
        back.set_columns(10);
        assert_eq!(back, one);
        // Both halves of a wide character at the end stay.
        let wide = row("a\u{65E5}");
        assert_eq!(
            (wide.length(), Line::from(&wide).unpacked().cells().len()),
            (3, 3)
        );
        // The ground of an empty cell shows, so it stays.
        let mut ground = Row::new(10, Style::default());
        ground.erase(0..3, colored(2));
        let line = Line::from(&ground);
        assert_eq!((&*line.text, line.runs.len()), ("   ", 1));
        // An empty line takes nothing.
        let line = Line::from(&Row::new(200, Style::default()));
        assert_eq!((line.text.len(), line.runs.len()), (0, 0));
    }

    /// The line broken into lines of `columns` cells.
    fn broken(row: &Row, columns: usize) -> Vec<Row> {
        row.split(columns, &row.breaks(columns))
    }

    #[test]
    fn a_long_line_splits_and_joins_again() {
        let mut long = row("0123456789");
        long.wraps = true;
        long.append(&row("ab\u{65E5}e\u{301}f"));
        long.truncate(16);
        let parts = broken(&long, 4);
        let texts: Vec<String> = parts.iter().map(shown).collect();
        assert_eq!(texts, ["0123", "4567", "89ab", "\u{65E5}|e\u{301}f"]);
        let wraps: Vec<bool> = parts.iter().map(|part| part.wraps).collect();
        assert_eq!(wraps, [true, true, true, false]);
        let mut joined = parts[0].clone();
        for part in &parts[1..] {
            joined.append(part);
        }
        assert_eq!(joined, long);
        // A wide one that would be cut goes to the next line, and the gap that
        // it leaves is no space.
        let mut wide = row("ab\u{65E5}c");
        wide.truncate(5);
        let parts = broken(&wide, 3);
        let texts: Vec<String> = parts.iter().map(shown).collect();
        assert_eq!(texts, ["ab.", "\u{65E5}|c"]);
        assert_eq!(parts[0].cells()[2].kind, Kind::Gap);
        assert_eq!(&*Line::from(&parts[0]).text, "ab");
        let mut joined = parts[0].clone();
        joined.append(&parts[1]);
        assert_eq!(joined, wide);
        // A space at the end of a line that goes on is one.
        let mut spaced = row("abcdefghi");
        spaced.wraps = true;
        assert_eq!(&*Line::from(&spaced).text, "abcdefghi ");
        // Where a line has one cell, a wide one takes two lines.
        assert_eq!(broken(&wide, 1).len(), 5);
    }

    #[test]
    fn a_line_that_goes_on_early_leaves_no_half_character() {
        let mut one = row("abcdefg\u{65E5}");
        one.go_on(8);
        assert_eq!(shown(&one), "abcdefg...");
        assert_eq!((one.wraps, one.text_length()), (true, 8));
    }

    #[test]
    fn what_is_written_at_the_end_of_a_line_ends_it() {
        let mut one = row("0123456789");
        one.wraps = true;
        one.write(3, b"x", Style::default());
        assert!(one.wraps);
        one.write(9, b"x", Style::default());
        assert!(!one.wraps);
        one.wraps = true;
        one.put(8, '\u{65E5}', 2, Style::default());
        assert!(!one.wraps);
        one.wraps = true;
        one.erase(9..10, Style::default());
        assert!(!one.wraps);
    }
}
