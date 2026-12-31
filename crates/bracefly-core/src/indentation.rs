//! The indentation of a text: whether a level is a tab or so many spaces, and
//! how wide a tab shows.
//!
//! What the user chose for the file comes first, then what its `.editorconfig`
//! files say, then what its lines show, and at last what is usual in its
//! language: two spaces in YAML, JSON, Dart, HCL, R and Ruby, tabs in Go and
//! Makefiles, and in every other one what the settings say. YAML never gets
//! tabs, because its specification forbids them, and a Makefile never gets
//! spaces, because its recipes begin with a tab.
//!
//! The lines are judged by the rule of VS Code (`indentationGuesser.ts`): the
//! kind of most of the indented lines wins, and the size by which most of
//! them go in or out against the line before. A line that is only aligned
//! under the text of a line ending with a comma does not count, and two
//! spaces win over four from two thirds of their number on.

use std::cell::LazyCell;
use std::cmp::Ordering;

use crate::Rope;
use crate::editorconfig::Properties;
use crate::lang::{Language, Usual};
use crate::settings::ForFiles;
use crate::ui;

/// The widest tab and the most spaces of a level.
pub(crate) const WIDEST: usize = 16;

/// The widest tab and the most spaces of a level to choose from.
const WIDEST_CHOICE: usize = 8;

/// How many lines are looked at, from the first on.
const LINES: usize = 10_000;

/// How many bytes of a line are looked at. A line with nothing but blanks in
/// them counts as an empty one.
const HEAD: usize = 512;

/// The sizes of a level that the lines can show; of several with the same
/// number of lines the first one wins.
const SIZES: [usize; 7] = [2, 4, 6, 8, 3, 5, 7];

/// The blanks at the start of `line`, which are its indentation, and the
/// text behind them.
pub(crate) fn split(line: &str) -> (&str, &str) {
    let text = line.trim_start_matches([' ', '\t']);
    line.split_at(line.len() - text.len())
}

/// One level of indentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    /// So many spaces.
    Spaces(usize),
    /// A tab, which shows as wide as so many cells.
    Tab(usize),
}

impl Level {
    /// What a text in `language` starts with when nothing else is known of it;
    /// `settings` says it for most languages.
    fn usual(language: Language, settings: &ForFiles) -> Self {
        match language.definition().level {
            Usual::Spaces(size) | Usual::OnlySpaces(size) => Self::Spaces(size),
            Usual::Tab | Usual::OnlyTab => Self::Tab(settings.tab_width),
            Usual::Settings if settings.use_tabs => Self::Tab(settings.tab_width),
            Usual::Settings => Self::Spaces(settings.tab_width),
        }
    }

    /// The levels to choose from for a text in `language`, `others` with
    /// them, in their order.
    pub(crate) fn choices(language: Language, others: [Self; 2]) -> Vec<Self> {
        let sizes = 1..=WIDEST_CHOICE;
        let usual = sizes.clone().map(Self::Spaces).chain(sizes.map(Self::Tab));
        let all = usual.chain(others);
        let mut levels: Vec<Self> = all.filter(|level| level.suits(language)).collect();
        levels.sort_unstable();
        levels.dedup();
        levels
    }

    /// Whether texts in `language` can have it.
    pub(crate) fn suits(self, language: Language) -> bool {
        match language.definition().level {
            Usual::OnlySpaces(_) => matches!(self, Self::Spaces(_)),
            Usual::OnlyTab => matches!(self, Self::Tab(_)),
            _ => true,
        }
    }

    /// How many cells it takes.
    const fn cells(self) -> usize {
        match self {
            Self::Spaces(cells) | Self::Tab(cells) => cells,
        }
    }

    /// Its name for the user.
    pub(crate) fn name(self, language: ui::Language) -> String {
        match self {
            Self::Spaces(1) => language.pick("1 space", "1 Leerzeichen").into_owned(),
            Self::Spaces(size) => format!("{size} {}", language.pick("spaces", "Leerzeichen")),
            Self::Tab(width) => {
                format!(
                    "{} {width}",
                    language.pick("Tabs, width", "Tabulatoren, Breite")
                )
            }
        }
    }
}

/// How a text is indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Indentation {
    level: Level,
    /// The cells from one tab stop to the next.
    tab_width: usize,
}

impl Default for Indentation {
    /// That of a plain text with the default settings.
    fn default() -> Self {
        let settings = ForFiles::default();
        let level = Level::usual(Language::PlainText, &settings);
        Self::new(level, settings.tab_width)
    }
}

impl Indentation {
    /// The indentation with `level`; a tab shows `tab_width` cells wide when
    /// the level is none.
    const fn new(level: Level, tab_width: usize) -> Self {
        let tab_width = match level {
            Level::Spaces(_) => tab_width,
            Level::Tab(width) => width,
        };
        Self { level, tab_width }
    }

    /// The indentation of `text` in `language` without a choice of the user;
    /// `properties` is what the `.editorconfig` files and the settings say of
    /// its file.
    pub(crate) fn of(text: &Rope, language: Language, properties: &Properties) -> Self {
        let settings = &properties.settings;
        let usual = Level::usual(language, settings);
        // The lines are looked at only where the files leave something open.
        let guess = LazyCell::new(|| Guess::of(text, usual));
        let tab_width = properties.tab_width().unwrap_or(settings.tab_width);
        let tabs = properties.tabs.or_else(|| guess.tabs);
        let tabs = tabs.unwrap_or(matches!(usual, Level::Tab(_)));
        let tab = Level::Tab(tab_width);
        let level = if tab.suits(language) && (tabs || !Level::Spaces(1).suits(language)) {
            tab
        } else {
            let size = properties.spaces().or_else(|| guess.size);
            Level::Spaces(size.unwrap_or(usual.cells()))
        };
        Self::new(level, tab_width)
    }

    /// This indentation with `level` instead of its own, as the user chose
    /// it.
    pub(crate) const fn with(self, level: Level) -> Self {
        Self::new(level, self.tab_width)
    }

    /// One level of it.
    pub(crate) const fn level(self) -> Level {
        self.level
    }

    /// How many cells it takes from one tab stop to the next.
    pub(crate) const fn tab_width(self) -> usize {
        self.tab_width
    }

    /// What the Tab key gives in cell `cell` of a line: a tab, or spaces up
    /// to the next multiple of a level.
    pub(crate) fn step(self, cell: usize) -> String {
        match self.level {
            Level::Spaces(size) => " ".repeat(size - cell % size),
            Level::Tab(_) => "\t".to_owned(),
        }
    }

    /// The cell behind `blanks` at the start of a line.
    pub(crate) fn cell_after(self, blanks: &str) -> usize {
        blanks.bytes().fold(0, |cell, byte| match byte {
            b'\t' => cell + self.tab_width - cell % self.tab_width,
            _ => cell + 1,
        })
    }

    /// The last place in `blanks` at the start of a line that is not behind
    /// `cell`.
    pub(crate) fn place_at(self, blanks: &str, cell: usize) -> usize {
        let places = (1..=blanks.len()).rev();
        let mut fitting = places.filter(|&place| self.cell_after(&blanks[..place]) <= cell);
        fitting.next().unwrap_or(0)
    }

    /// The blanks up to cell `cell`: tabs as far as they reach and spaces
    /// for the rest, or spaces alone.
    fn blanks(self, cell: usize) -> String {
        let tabs = match self.level {
            Level::Spaces(_) => 0,
            Level::Tab(width) => cell / width,
        };
        let spaces = cell - tabs * self.tab_width;
        "\t".repeat(tabs) + &" ".repeat(spaces)
    }

    /// The indentation of a line that has `blanks` now with one level more.
    pub(crate) fn deeper(self, blanks: &str) -> String {
        self.blanks(self.cell_after(blanks) + self.level.cells())
    }

    /// The indentation of a line that has `blanks` now with one level less.
    pub(crate) fn less_deep(self, blanks: &str) -> String {
        self.blanks(self.cell_after(blanks).saturating_sub(self.level.cells()))
    }
}

/// What the lines of a text show of its indentation; `None` where they show
/// nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Guess {
    /// Whether most of the indented lines have tabs.
    tabs: Option<bool>,
    /// How many spaces a level has, unless the text has tabs.
    size: Option<usize>,
}

impl Guess {
    /// Looks at the first lines of `text`; `usual` is what holds when they
    /// show nothing.
    fn of(text: &Rope, usual: Level) -> Self {
        let mut lines = Lines::new(text, usual);
        let end = match text.len_lines() {
            count if count > LINES => text.line_to_byte(LINES),
            _ => text.len_bytes(),
        };
        let mut head = String::new();
        let chunks = text.chunks(0..end);
        let pieces = chunks.flat_map(|chunk| chunk.split_inclusive('\n'));
        // The last line has no line feed of its own.
        for piece in pieces.chain(std::iter::once("\n")) {
            let content = piece.strip_suffix('\n');
            let part = content.unwrap_or(piece);
            let room = HEAD.saturating_sub(head.len());
            head.push_str(&part[..part.floor_char_boundary(room)]);
            if content.is_some() {
                lines.take(&mut head);
            }
        }
        lines.result()
    }
}

/// The count of the lines of a text, one after another.
struct Lines<'a> {
    text: &'a Rope,
    usual: Level,
    /// The number of the line that comes next.
    next: usize,
    /// The last line that counted: its number, how it starts and how many
    /// blanks that is.
    previous: (usize, String, usize),
    with_tabs: usize,
    with_spaces: usize,
    /// How many lines go in or out by so many spaces.
    steps: [usize; 9],
}

impl<'a> Lines<'a> {
    const fn new(text: &'a Rope, usual: Level) -> Self {
        Self {
            text,
            usual,
            next: 0,
            previous: (0, String::new(), 0),
            with_tabs: 0,
            with_spaces: 0,
            steps: [0; 9],
        }
    }

    /// Counts the next line, which starts with `head`; that is empty
    /// afterwards.
    fn take(&mut self, head: &mut String) {
        let line = self.next;
        self.next += 1;
        let (blanks, content) = split(head);
        if matches!(content, "" | "\r") {
            head.clear();
            return;
        }
        if blanks.contains('\t') {
            self.with_tabs += 1;
        } else if blanks.len() > 1 {
            self.with_spaces += 1;
        }
        let blanks = blanks.len();
        let step = self.step(head, blanks);
        if let Some(step) = step {
            if let Some(count) = self.steps.get_mut(step) {
                *count += 1;
            }
            self.previous.0 = line;
            self.previous.2 = blanks;
            std::mem::swap(&mut self.previous.1, head);
        }
        head.clear();
    }

    /// By how many spaces for each tab, or without tabs by how many, a line
    /// that starts with `head`, of which `blanks` bytes are blanks, goes in
    /// or out against the one before; zero when that is no even step. `None`
    /// for a line that is only aligned under the text of the one before.
    fn step(&self, head: &str, blanks: usize) -> Option<usize> {
        let (before, blanks_before) = (&self.previous.1, self.previous.2);
        let (now, then) = (
            &head.as_bytes()[..blanks],
            &before.as_bytes()[..blanks_before],
        );
        let same = now.iter().zip(then).take_while(|(a, b)| a == b).count();
        // How many spaces and tabs differ behind that.
        let count = |bytes: &[u8]| {
            let tabs = bytes.iter().filter(|byte| **byte == b'\t').count();
            (bytes.len() - tabs, tabs)
        };
        let ((spaces, tabs), (spaces_before, tabs_before)) =
            (count(&now[same..]), count(&then[same..]));
        if spaces > 0 && tabs > 0 || spaces_before > 0 && tabs_before > 0 {
            return Some(0);
        }
        let by_tabs = tabs.abs_diff(tabs_before);
        let by_spaces = spaces.abs_diff(spaces_before);
        if by_tabs > 0 {
            let even = by_spaces.is_multiple_of(by_tabs);
            return Some(if even { by_spaces / by_tabs } else { 0 });
        }
        let is_aligned = by_spaces > 0
            && spaces > 0
            && head.chars().nth(spaces).is_some_and(|next| next != ' ')
            && before.chars().nth(spaces - 1) == Some(' ')
            && self.ends_with_comma(self.previous.0);
        // A list in YAML goes in under the text of its entry, too.
        (!is_aligned || self.usual == Level::Spaces(by_spaces)).then_some(by_spaces)
    }

    /// Whether the last character of `line` is a comma.
    fn ends_with_comma(&self, line: usize) -> bool {
        let range = self.text.line_range(line);
        let mut last = range.rev().map(|at| self.text.byte(at));
        let last = last.find(|byte| *byte != Some(b'\r'));
        last == Some(Some(b','))
    }

    /// What the lines show.
    fn result(&self) -> Guess {
        let tabs = match self.with_tabs.cmp(&self.with_spaces) {
            Ordering::Less => Some(false),
            Ordering::Equal => None,
            Ordering::Greater => Some(true),
        };
        if tabs.unwrap_or(matches!(self.usual, Level::Tab(_))) {
            return Guess { tabs, size: None };
        }
        let mut most = (0, None);
        for size in SIZES {
            if self.steps[size] > most.0 {
                most = (self.steps[size], Some(size));
            }
        }
        let twos = self.steps[2];
        let size = match most.1 {
            Some(4) if twos > 0 && twos * 3 >= self.steps[4] * 2 => Some(2),
            size => size,
        };
        Guess { tabs, size }
    }
}

#[cfg(test)]
mod tests;
