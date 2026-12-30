//! The section of the languages: for each what runs, formats and debugs it on this
//! computer, and what of it is missing. A row opens with a press. There stand the
//! paths, the commands by which files and projects run, and the buttons that name
//! another program for all projects or bring one that is missing.
//!
//! What is there tells [`crate::needs`] on a thread. The window looks when the
//! section shows, when the settings changed, and when the user comes back to it from
//! another window or from the terminal, where they can have installed something.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use super::content::Writer;
use super::{BACK, Keys, Page, Part, Row, Target, Workspace};
use crate::access::{self, Role};
use crate::frame::{Color, Rect, Viewport};
use crate::icons::Icon;
use crate::needs::{self, Need, Purpose, State, Whose};
use crate::programs::Environment;
use crate::programs::sources::Source;
use crate::settings::Section;
use crate::ui::{Command, Event, Language, Platform};
use crate::workspace::controls::Control;
use crate::workspace::installing::Absent;
use crate::workspace::running::NO_DEBUGGER;
use crate::workspace::sheet::{Card, Style};
use crate::workspace::slot::Slot;

/// The heights of the head of the table and of a row, and the width below which only
/// the column of what runs a language has room.
const HEAD: f32 = 34.0;
const LINE: f32 = 40.0;
const NARROW: f32 = 560.0;
/// The room beside the texts of a row and at its end for the mark that opens it.
const SIDE: f32 = 16.0;
const TURN: f32 = 36.0;
/// The side of the icon of a language, and the room behind it.
const ICON: f32 = 17.0;
const BEHIND: f32 = 9.0;
/// The part of the width that the names of the languages have, with all columns and
/// in a narrow page.
const NAMES: [f32; 2] = [0.335, 0.46];
/// How the columns share the rest: what formats has the longest names.
const COLUMNS: [f32; 3] = [0.285, 0.41, 0.305];
/// The room above the line that says what the marks mean, and that between two of its
/// texts.
const LEGEND: f32 = 14.0;
const APART: f32 = 18.0;
/// The mark before the name of a program: its side, the room behind it, and how thick
/// its line is where the program is missing.
const MARK: f32 = 8.0;
const AFTER: f32 = 8.0;
const THICK: f32 = 1.7;
/// Where the texts of an open row begin, the width of the words before them, the
/// room between those and the texts, and that above and below each.
const INSIDE: f32 = 42.0;
const WORD: f32 = 92.0;
const GAP: f32 = 14.0;
const ABOVE: f32 = 9.0;
/// The least room for the texts beside the buttons, and that between two buttons.
const TEXTS: f32 = 170.0;
const BETWEEN: f32 = 8.0;

/// What a button in an open row does with a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Task {
    /// Names another one for all projects.
    Choose,
    /// Brings one that is missing.
    Install,
}

/// What a look found, and what the programs were found with.
type Found = (Vec<Vec<Need>>, Environment);

/// What the page knows of the languages.
#[derive(Debug, Default)]
pub(super) struct Languages {
    pub(super) rows: Vec<needs::Row>,
    /// What each of them needs, and behind them what the work with Git needs; nothing
    /// before the first look came back.
    needs: Vec<Vec<Need>>,
    /// The look that runs.
    look: Option<Slot<Found>>,
    /// The revision of the settings and the folder that the last one was for.
    seen: Option<(u64, PathBuf)>,
    /// Whether the page had the keys at the last event.
    had_keys: bool,
    /// The row that is open.
    pub(super) open: Option<usize>,
}

impl Languages {
    /// The names of the languages of row `index`.
    pub(super) fn name(&self, index: usize, language: Language) -> String {
        let own = self.rows.get(index).map(|row| row.languages.as_slice());
        let names = own.unwrap_or_default().iter().map(|own| own.name(language));
        names.collect::<Vec<_>>().join(", ")
    }

    /// All that the row `index` says, for the search.
    pub(super) fn said(&self, index: usize, language: Language) -> String {
        let row = &self.rows[index];
        let ids = row.languages.iter().map(|own| own.id());
        let more = row.helpers.iter().map(String::as_str).chain(ids);
        let needs = self.needs.get(index).into_iter().flatten();
        let names = needs.flat_map(|need| need.names.iter().map(String::as_str));
        let all: Vec<&str> = more.chain(names).collect();
        format!("{} {}", self.name(index, language), all.join(" "))
    }

    /// Opens or closes the row `index`; returns whether that changed anything.
    pub(super) fn set_open(&mut self, index: usize, is_open: bool) -> bool {
        let open = match (self.open == Some(index), is_open) {
            (false, true) => Some(index),
            (true, false) => None,
            _ => return false,
        };
        self.open = open;
        true
    }

    pub(super) fn is_open(&self, index: usize) -> bool {
        self.open == Some(index)
    }
}

/// What a cell of the table says of `need`: the name of the program, with its version
/// where it is known, and whether it is there, which the mark before it shows.
fn in_short(need: &Need, language: Language) -> (String, bool) {
    let name = need.names.first().map(String::as_str).unwrap_or_default();
    match (&need.state, &need.version) {
        (State::There(..), Some(version)) => (format!("{name} {version}"), true),
        (State::There(..), None) => (name.to_owned(), true),
        (State::Itself, _) => (language.pick("built-in", "integriert").into_owned(), true),
        (State::Wrong(_) | State::Missing(_) | State::Waits(_), _) => (name.to_owned(), false),
    }
}

/// `names` with a word before the last one.
fn either(names: &[String], language: Language) -> String {
    let or = language.pick("or", "oder");
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} {or} {last}", first.join(", ")),
        names => names.concat(),
    }
}

/// The word for `purpose`.
fn word_of(purpose: Purpose, language: Language) -> Cow<'static, str> {
    let (english, german) = match purpose {
        Purpose::Run => ("Run", "Ausführen"),
        Purpose::Format => ("Format", "Formatieren"),
        Purpose::Debug => ("Debug", "Debuggen"),
    };
    language.pick(english, german)
}

/// The texts of `need` in an open row, each with how it is set; the folder of the
/// window is `root`.
fn texts_of(need: &Need, root: &std::path::Path, language: Language) -> Vec<(String, bool)> {
    let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
    let mut texts = Vec::new();
    match &need.state {
        State::There(path, whose) => {
            let inside = path.strip_prefix(root).ok();
            let own = inside.filter(|_| *whose == Whose::Project).unwrap_or(path);
            texts.push((own.to_string_lossy().into_owned(), true));
            match whose {
                Whose::Computer => {}
                Whose::Project => texts.push((
                    pick(
                        "From this project (takes precedence).",
                        "Aus diesem Projekt (hat Vorrang).",
                    ),
                    false,
                )),
                Whose::Settings => texts.push((
                    pick(
                        "Selected in the settings.",
                        "In den Einstellungen ausgewählt.",
                    ),
                    false,
                )),
            }
        }
        State::Wrong(program) => {
            texts.push((program.clone(), true));
            texts.push((
                pick(
                    "The program specified in the settings was not found.",
                    "Das in den Einstellungen angegebene Programm wurde nicht gefunden.",
                ),
                false,
            ));
        }
        State::Missing(_) => {
            let names = either(&need.names, language);
            // Only a program of its own is looked for there.
            let (english, german) = if need.key.is_some() {
                ("in PATH", "im PATH")
            } else {
                ("installed", "installiert")
            };
            texts.push((
                pick(
                    &format!("{names} is not {english}."),
                    &format!("{names} ist nicht {german}."),
                ),
                false,
            ));
        }
        State::Waits(name) => texts.push((
            pick(&format!("Requires {name}."), &format!("Erfordert {name}.")),
            false,
        )),
        State::Itself => texts.push((
            pick("Built into the editor.", "Im Editor integriert."),
            false,
        )),
    }
    if !need.file.is_empty() {
        let then = pick(", then ", ", dann ");
        let line = need.file.join(&then);
        texts.push((format!("{}: {line}", pick("File", "Datei")), false));
    }
    if !need.projects.is_empty() {
        let line = need.projects.join(", ");
        texts.push((format!("{}: {line}", pick("Project", "Projekt")), false));
    }
    texts
}

impl Writer<'_> {
    /// The table of the languages, of those that run and of those that are only
    /// formatted.
    pub(super) fn languages(&mut self) {
        let language = self.around.language;
        let rows = &self.page.languages.rows;
        let split = rows.partition_point(|row| row.runs);
        let only = language.pick("Formatting only", "Nur Formatierung");
        for (heading, part) in [("", 0..split), (&*only, split..rows.len())] {
            if part.is_empty() {
                continue;
            }
            let runs = part.start == 0;
            if runs {
                self.legend();
            }
            let mut card = self.card(heading);
            if runs {
                self.head_of_languages(&mut card);
            }
            for index in part {
                self.language_row(&mut card, index);
                if self.page.languages.is_open(index) {
                    self.open_language(&mut card, index);
                }
            }
            self.top = self.sheet.end(&card);
        }
    }

    /// The line above the table that says what its marks mean.
    fn legend(&mut self) {
        let language = self.around.language;
        let dim = self.sheet.palette.dim;
        let mut area = Rect {
            x: self.left + self.sheet.px(2.0),
            y: self.top + self.sheet.px(LEGEND),
            width: self.width,
            height: self.sheet.px(Style::SMALL.line),
        };
        self.top = area.y + area.height - self.sheet.px(LEGEND) / 2.0;
        for (is_there, text) in [
            (Some(true), language.pick("Installed", "Installiert")),
            (
                Some(false),
                language.pick("Not installed", "Nicht installiert"),
            ),
            (None, language.pick("Not available", "Nicht verfügbar")),
        ] {
            let x = self.mark(is_there, area);
            self.sheet.write(&text, Style::SMALL, x, area, dim);
            self.sheet.say(&text, area);
            area.x = x + self.sheet.width(&text, Style::SMALL) + self.sheet.px(APART);
        }
    }

    /// Where the columns of the table begin in `area`, and where the last one ends.
    fn columns(&self, area: Rect) -> Vec<f32> {
        let is_narrow = area.width < self.sheet.px(NARROW);
        let start = area.x + (area.width * NAMES[usize::from(is_narrow)]).round();
        let end = area.x + area.width - self.sheet.px(TURN);
        let shares: &[f32] = if is_narrow { &[1.0] } else { &COLUMNS };
        let mut places = vec![start];
        for share in shares {
            let last = places[places.len() - 1];
            places.push((end - start).max(0.0).mul_add(*share, last).round());
        }
        places
    }

    /// The words over the columns.
    fn head_of_languages(&mut self, card: &mut Card) {
        let language = self.around.language;
        let height = self.sheet.px(HEAD);
        let area = self.sheet.next_row(card, height);
        let color = self.sheet.palette.dim;
        let x = area.x + self.sheet.px(SIDE);
        let name = language.pick("Language", "Sprache");
        let columns = self.columns(area);
        let own = Rect {
            width: (columns[0] - self.sheet.px(BEHIND) - area.x).max(0.0),
            ..area
        };
        self.sheet.write(&name, Style::SMALL, x, own, color);
        self.sheet.say(&name, area);
        let purposes = [Purpose::Run, Purpose::Format, Purpose::Debug];
        for (place, purpose) in columns.windows(2).zip(purposes) {
            let text = word_of(purpose, language);
            let own = Rect {
                x: place[0],
                width: place[1] - place[0],
                ..area
            };
            self.sheet.write(&text, Style::SMALL, own.x, own, color);
            self.sheet.say(&text, own);
        }
    }

    /// The row `index`: the languages, what they need in short, and the mark that
    /// opens it.
    fn language_row(&mut self, card: &mut Card, index: usize) {
        let (page, language) = (self.page, self.around.language);
        let row = Row::Language(index);
        let target = Target::Row(row, Part::Itself);
        let height = self.sheet.px(LINE);
        let area = self.sheet.next_row(card, height);
        let palette = self.sheet.palette;
        if self.sheet.is_over(target) {
            self.sheet.fill(area, palette.hover, 0.0);
        }
        self.sheet.place(area, target);
        self.sheet.stop(target, area);
        let mut columns = self.columns(area);
        let of = &page.languages.rows[index];
        if !of.runs {
            // Its tool has the room of all columns.
            columns = vec![columns[0], columns[columns.len() - 1]];
        }
        let icon = Rect {
            x: area.x + self.sheet.px(SIDE),
            width: self.sheet.px(ICON),
            ..area
        };
        if let Some(first) = of.languages.first() {
            self.sheet
                .icon(icon, Icon::Code(*first), ICON, palette.secondary);
        }
        let x = icon.x + icon.width + self.sheet.px(BEHIND);
        let name = Rect {
            x,
            width: (columns[0] - self.sheet.px(BEHIND) - x).max(0.0),
            ..area
        };
        let text = page.languages.name(index, language);
        self.sheet.write(&text, Style::PLAIN, x, name, palette.name);
        let needs = page.languages.needs.get(index);
        let purposes: &[Purpose] = if of.runs {
            &[Purpose::Run, Purpose::Format, Purpose::Debug]
        } else {
            &[Purpose::Format]
        };
        let mut said = Vec::new();
        for (place, purpose) in columns.windows(2).zip(purposes) {
            let own = Rect {
                x: place[0],
                width: (place[1] - place[0] - self.sheet.px(BEHIND)).max(0.0),
                ..area
            };
            if let Some(needs) = needs {
                let cell = self.cell(needs, *purpose, own);
                said.push(format!("{}: {cell}", word_of(*purpose, language)));
            }
        }
        let is_open = page.languages.is_open(index);
        let has_keys = self.has_ring(row);
        self.sheet.tell(area, || {
            let own = access::Part::new(Role::TreeItem, text.as_str(), area);
            let own = own.keyed(index).about(said.join(", ")).open(is_open);
            own.focused(has_keys)
        });
        let turn = Rect {
            x: area.x + area.width - self.sheet.px(TURN),
            width: self.sheet.px(TURN),
            ..area
        };
        let mark = if page.languages.is_open(index) {
            Icon::Opened
        } else {
            Icon::Closed
        };
        self.sheet.icon(turn, mark, 15.0, palette.dim);
        if self.has_ring(row) {
            let inside = self.sheet.px(6.0);
            let own = Rect {
                x: area.x + inside,
                y: area.y + inside,
                width: 2.0f32.mul_add(-inside, area.width),
                height: 2.0f32.mul_add(-inside, area.height),
            };
            self.sheet.ring(own, 6.0);
        }
    }

    /// What there is for `purpose`, with its mark before it; returns both in words.
    fn cell(&mut self, needs: &[Need], purpose: Purpose, area: Rect) -> String {
        let language = self.around.language;
        let palette = self.sheet.palette;
        let own = needs.iter().filter(|need| need.purpose == purpose);
        let said: Vec<(String, bool)> = own.map(|need| in_short(need, language)).collect();
        // What is missing counts more than what is there.
        let first = said.iter().find(|(_, is_there)| !is_there);
        let first = first.or_else(|| said.first());
        let x = self.mark(first.map(|(_, is_there)| *is_there), area);
        let Some((text, is_there)) = first else {
            return language
                .pick("not available", "nicht verfügbar")
                .into_owned();
        };
        let color = if *is_there { palette.name } else { palette.dim };
        self.sheet.write(text, Style::PLAIN, x, area, color);
        if *is_there {
            text.clone()
        } else {
            let missing = language.pick("not installed", "nicht installiert");
            format!("{text}, {missing}")
        }
    }

    /// Draws the mark at the beginning of `area`: a dot for a program that is there, a
    /// ring for one that is missing, and a line where the editor knows none. Returns
    /// where the text behind it begins.
    fn mark(&mut self, is_there: Option<bool>, area: Rect) -> f32 {
        let palette = self.sheet.palette;
        let side = self.sheet.px(MARK);
        let mark = Rect {
            x: area.x,
            y: area.y + ((area.height - side) / 2.0).round(),
            width: side,
            height: side,
        };
        let thick = self.sheet.px(THICK).max(1.0);
        match is_there {
            Some(true) => self.sheet.fill(mark, palette.start, MARK / 2.0),
            Some(false) => self.sheet.edge(mark, palette.dim, MARK / 2.0, thick),
            None => {
                let line = Rect {
                    y: (mark.y + (side - thick) / 2.0).round(),
                    height: thick,
                    ..mark
                };
                self.sheet.fill(line, palette.dim, 0.0);
            }
        }
        area.x + side + self.sheet.px(AFTER)
    }

    /// What the row `index` shows below it while it is open.
    fn open_language(&mut self, card: &mut Card, index: usize) {
        let page = self.page;
        let language = self.around.language;
        let runs = page.languages.rows[index].runs;
        let needs = page.languages.needs.get(index);
        let Some(needs) = needs else {
            return;
        };
        let purposes = [Purpose::Run, Purpose::Format, Purpose::Debug];
        let mut is_first = true;
        for purpose in purposes {
            let own = needs.iter().enumerate();
            let own: Vec<_> = own.filter(|(_, need)| need.purpose == purpose).collect();
            let mut word = word_of(purpose, language);
            for (place, need) in &own {
                let texts = texts_of(need, &self.around.root, language);
                let controls = self.buttons_of(*place, need);
                let is_wrong = matches!(need.state, State::Wrong(_));
                let line = (&*word, is_first, INSIDE);
                self.need(card, line, &texts, is_wrong, controls);
                // It stands before the first one alone.
                word = Cow::Borrowed("");
                is_first = false;
            }
            let (text, command) = match purpose {
                Purpose::Run => continue,
                Purpose::Format => (
                    language.pick(
                        "No formatter is available for this language.",
                        "Für diese Sprache ist kein Formatierer verfügbar.",
                    ),
                    Command::AddFormatter,
                ),
                Purpose::Debug => (
                    language.pick(NO_DEBUGGER.0, NO_DEBUGGER.1),
                    Command::AddDebugger,
                ),
            };
            if own.is_empty() && runs {
                let add = Control::Button {
                    text: language.pick("Add\u{2026}", "Hinzufügen \u{2026}"),
                    target: Target::Row(Row::Offer(command), Part::Main),
                };
                let texts = [(text.into_owned(), false)];
                let controls = vec![(add, Some(Row::Offer(command)))];
                let line = (&*word, is_first, INSIDE);
                self.need(card, line, &texts, false, controls);
                is_first = false;
            }
        }
        let below = self.sheet.px(6.0);
        let end = card.next_part(below);
        // The row reaches as far as what is open below it.
        let target = Target::Row(Row::Language(index), Part::Itself);
        self.sheet.reach(target, end.y + end.height);
    }

    /// The card with the program that the section of Git is about.
    pub(super) fn program_of_git(&mut self) {
        let (page, language) = (self.page, self.around.language);
        let mut card = self.card(&language.pick("Program", "Programm"));
        if let Some(need) = page.shown_needs().first() {
            let version = need.version.as_ref();
            let name = version.map_or_else(|| "Git".into(), |own| format!("Git {own}"));
            let texts = texts_of(need, &self.around.root, language);
            let controls = self.buttons_of(0, need);
            let is_wrong = matches!(need.state, State::Wrong(_));
            self.need(&mut card, (&name, true, SIDE), &texts, is_wrong, controls);
        }
        self.top = self.sheet.end(&card);
    }

    /// The buttons for `need`, the one at `place` of the open row, each with the stop
    /// for the keys that it is.
    fn buttons_of(
        &self,
        place: usize,
        need: &Need,
    ) -> Vec<(Control<'static, Target>, Option<Row>)> {
        let language = self.around.language;
        let pick = |english: &'static str, german: &'static str| language.pick(english, german);
        let choose = Row::Need(place, Task::Choose);
        let button = |text: Cow<'static, str>, row: Row| {
            let target = Target::Row(row, Part::Main);
            (Control::Button { text, target }, Some(row))
        };
        let another = pick("Change\u{2026}", "Ändern \u{2026}");
        let mut buttons = Vec::new();
        match &need.state {
            State::Missing(source) => {
                if *source != Source::default() {
                    let install = Row::Need(place, Task::Install);
                    let text = pick("Install\u{2026}", "Installieren \u{2026}");
                    buttons.push(button(text, install));
                }
                if need.key.is_some() {
                    buttons.push(button(pick("Select\u{2026}", "Auswählen \u{2026}"), choose));
                }
            }
            State::There(_, Whose::Computer) if need.key.is_some() => {
                buttons.push(button(another, choose));
            }
            State::There(_, Whose::Settings) | State::Wrong(_) => {
                let word = language.pick(BACK.0, BACK.1);
                let back = Control::Back(word, Target::Row(choose, Part::Back));
                buttons.push((back, None));
                buttons.push(button(another, choose));
            }
            State::There(..) | State::Waits(_) | State::Itself => {}
        }
        buttons
    }

    /// A line of an open row: the word before it, whether it is the first one, and how
    /// far inside the card it begins; the texts, of which those that name a path are in
    /// the font of code; and the buttons at the end or below them.
    fn need(
        &mut self,
        card: &mut Card,
        (word, is_first, inside): (&str, bool, f32),
        texts: &[(String, bool)],
        is_wrong: bool,
        controls: Vec<(Control<'static, Target>, Option<Row>)>,
    ) {
        let palette = self.sheet.palette;
        let (side, inside) = (self.sheet.px(SIDE), self.sheet.px(inside));
        let is_narrow = card.width() < self.sheet.px(NARROW);
        let inside = if is_narrow { side } else { inside };
        let words = self.sheet.px(WORD) + self.sheet.px(GAP);
        let whole = (card.width() - inside - side).max(0.0);
        let mut buttons = 0.0;
        for (control, _) in &controls {
            buttons += control.width(&self.sheet) + self.sheet.px(BETWEEN);
        }
        let beside = whole - words - buttons;
        let is_beside = controls.is_empty() || beside >= self.sheet.px(TEXTS);
        let room = if is_beside { beside } else { whole - words }.max(0.0);
        let style = |is_path: bool| if is_path { Style::CODE } else { Style::SMALL };
        let mut height = 0.0;
        for (text, is_path) in texts {
            let style = style(*is_path);
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let rows = self.sheet.rows_of(text, style, room).len() as f32;
            height += rows * self.sheet.px(style.line);
        }
        let tallest = controls.iter().map(|(own, _)| own.height(&self.sheet));
        let tallest = tallest.fold(0.0, f32::max);
        let content = if is_beside {
            height.max(tallest)
        } else {
            height + self.sheet.px(6.0) + tallest
        };
        let above = self.sheet.px(ABOVE);
        let area = card.next_part(2.0f32.mul_add(above, content));
        if !is_first {
            let line = Rect {
                x: area.x + inside,
                width: whole,
                height: self.sheet.thin(),
                ..area
            };
            self.sheet.fill(line, palette.card_line, 0.0);
        }
        let mut top = area.y + above;
        if is_beside {
            top += ((content - height) / 2.0).round();
        }
        let label = Rect {
            x: area.x + inside,
            y: top,
            width: self.sheet.px(WORD),
            height: self.sheet.px(Style::SMALL.line),
        };
        self.sheet
            .write(word, Style::SMALL, label.x, label, palette.dim);
        let left = label.x + words;
        for (text, is_path) in texts {
            let color: Color = match (is_path, is_wrong) {
                (true, true) => palette.failed,
                (true, false) => palette.secondary,
                (false, _) => palette.dim,
            };
            top = self
                .sheet
                .write_rows(text, style(*is_path), (left, top), room, color);
        }
        let (mut x, middle) = if is_beside {
            let start = area.x + area.width - side - buttons + self.sheet.px(BETWEEN);
            (start, area.y + area.height / 2.0)
        } else {
            (left, area.y + area.height - above - tallest / 2.0)
        };
        let about: Vec<&str> = texts.iter().map(|(text, _)| text.as_ref()).collect();
        let about = about.join(", ");
        self.sheet.tell(area, || {
            let own = access::Part::new(Role::Label, word, area).keyed((word, &about));
            own.about(about.as_str()).wrong(is_wrong)
        });
        for (control, row) in controls {
            let own = Rect {
                x,
                y: (middle - control.height(&self.sheet) / 2.0).round(),
                width: control.width(&self.sheet),
                height: control.height(&self.sheet),
            };
            if self.sheet.viewport.describes {
                let has_keys = row.is_some_and(|row| self.has_ring(row));
                let part = control.described(&self.sheet, own, (word, &about));
                self.sheet.tell(own, || part.focused(has_keys));
            }
            control.draw(&mut self.sheet, own);
            if let Some(row) = row {
                let target = Target::Row(row, Part::Itself);
                self.sheet.stop(target, area);
                if self.has_ring(row) {
                    self.sheet.ring(own, control.corner());
                }
            }
            x += own.width + self.sheet.px(BETWEEN);
        }
    }
}

impl Page {
    /// Whether it shows what the languages or the work with Git need.
    fn shows_needs(&self) -> bool {
        let is_about_programs = matches!(self.section, Section::Languages | Section::Git);
        is_about_programs && self.find.is_empty()
    }

    /// The needs whose buttons show: those of the open row, or of Git in its own section.
    fn shown_needs(&self) -> &[Need] {
        let Languages {
            rows, needs, open, ..
        } = &self.languages;
        let index = if self.section == Section::Git {
            Some(rows.len())
        } else {
            *open
        };
        let own = index.and_then(|index| needs.get(index));
        own.map_or(&[], Vec::as_slice)
    }
}

impl Workspace {
    /// Learns which languages there are for the page.
    pub(in crate::workspace) fn learn_languages(&mut self) {
        if self.settings_tab().is_none() {
            return;
        }
        let rows = {
            let editor = self.editor.borrow();
            needs::rows(editor.settings.formatters(), editor.settings.debuggers())
        };
        let Some(page) = self.settings_tab() else {
            return;
        };
        if page.languages.rows != rows {
            page.languages = Languages {
                rows,
                ..Languages::default()
            };
        }
    }

    /// Has the programs of the languages looked for while their section shows, and
    /// takes what was found; runs after every event. Returns whether the page changed.
    pub(in crate::workspace) fn follow_needs(
        &mut self,
        event: &Event,
        platform: &mut dyn Platform,
    ) -> bool {
        let root = self.folder_of_needs();
        let revision = self.editor.borrow().settings.revision();
        let answers = Arc::clone(&self.editor.borrow().answers);
        let has_keys = self.keys == Keys::Text && self.page().is_some();
        let Some(page) = self.settings_tab().filter(|page| page.shows_needs()) else {
            return false;
        };
        let own = &mut page.languages;
        // They can have installed something elsewhere.
        let had_keys = std::mem::replace(&mut own.had_keys, has_keys);
        let is_back = matches!(event, Event::Focus(true)) || has_keys && !had_keys;
        let mut changed = false;
        if let Some((mut needs, environment)) = own.look.as_ref().and_then(Slot::take) {
            own.look = None;
            // What the programs themselves have to say comes later.
            if answers.tell(&mut needs) {
                let (starter, mut asked) = (platform.starter(), needs.clone());
                own.look = Some(Slot::of(Event::Programs, platform, move || {
                    answers.ask(&mut asked, &environment, &starter);
                    (asked, environment)
                }));
            }
            changed = own.needs != needs;
            own.needs = needs;
        }
        let now = Some((revision, root));
        if is_back || own.seen != now {
            own.seen.clone_from(&now);
            let look = self.look_for_needs(platform);
            if let Some(page) = self.settings_tab() {
                page.languages.look = Some(look);
            }
        }
        changed
    }

    /// The folder that the programs are looked for in: that of the window, or one in
    /// which there is no project.
    pub(super) fn folder_of_needs(&self) -> PathBuf {
        self.usual_folder().unwrap_or_else(std::env::temp_dir)
    }

    /// Looks for what the languages need on a thread.
    fn look_for_needs(&mut self, platform: &mut dyn Platform) -> Slot<Found> {
        let environment = self.environment(platform);
        let (tools, debuggers, folder) = {
            let editor = self.editor.borrow();
            let settings = &editor.settings;
            let (own, built_in) = settings.formatters();
            let tools = (own.to_vec(), built_in.to_vec());
            (
                tools,
                settings.debuggers().to_vec(),
                settings.debuggers_folder(),
            )
        };
        let root = self.folder_of_needs();
        let is_macos = platform.has_keys_of_macos();
        let rows = self.settings_tab().map(|page| page.languages.rows.clone());
        Slot::of(Event::Programs, platform, move || {
            let around = needs::Around {
                environment: environment().listed(),
                root,
                tools,
                debuggers,
                folder,
                is_macos,
            };
            let mut found = needs::look(&rows.unwrap_or_default(), &around);
            found.push(vec![around.git()]);
            (found, around.environment)
        })
    }

    /// Does what the button for the program at `place` of the open row says; returns
    /// whether anything changed.
    pub(super) fn do_with_need(
        &mut self,
        place: usize,
        task: Task,
        window: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let need = self.page().and_then(|page| page.shown_needs().get(place));
        let Some(need) = need.cloned() else {
            return false;
        };
        match task {
            Task::Choose => {
                let Some(name) = need.key else {
                    return false;
                };
                let Some(path) = platform.choose_file_to_open() else {
                    return false;
                };
                self.name_program(&name, Some(&path.to_string_lossy()), platform);
            }
            Task::Install => {
                let State::Missing(source) = need.state else {
                    return false;
                };
                if need.key.as_deref() == Some("git") {
                    self.offer_git(source, window, platform);
                    return true;
                }
                let told = if need.purpose == Purpose::Run {
                    self.programs_lack(&need.names)
                } else {
                    let name = need.names.concat();
                    let (english, german) = (
                        format!("{name} is not installed."),
                        format!("{name} ist nicht installiert."),
                    );
                    self.language.pick(&english, &german).into_owned()
                };
                let absent = Absent { told, source };
                let folder = self.folder_of_needs();
                self.offer_absent(absent, folder, window, platform);
            }
        }
        true
    }

    /// Takes away the program that the settings name for the one at `place` of the
    /// open row; returns whether there was one.
    pub(super) fn forget_program(&mut self, place: usize, platform: &mut dyn Platform) -> bool {
        let need = self.page().and_then(|page| page.shown_needs().get(place));
        let name = need.and_then(|need| need.key.clone());
        let Some(name) = name.filter(|name| self.settings().has_program(name)) else {
            return false;
        };
        self.name_program(&name, None, platform);
        true
    }

    /// Has the settings name `program` for the one that the editor calls `name`, or
    /// none.
    fn name_program(&self, name: &str, program: Option<&str>, platform: &mut dyn Platform) {
        self.change_settings(|settings| settings.with_program(name, program), platform);
    }
}
