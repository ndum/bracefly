//! The box at the top centre of the window, over the text: a field and a list
//! below it. One box serves the command palette, the languages, encodings, line
//! endings and indentations for a file, the names that a setting can have,
//! quick open, Recent Files and Search Everywhere and Go to Line, which differ
//! in what they list for what is typed.
//!
//! Enter or a click takes a row; Escape and a click beside the box close it.
//! The empty field names the command that opened the box, and that command
//! has a use of its own while the box is open: quick open includes the
//! ignored files or leaves them out, Recent Files goes to the next file,
//! Search Everywhere to the other group, and the others close. The commands
//! of a text field work in the field, those that change the text wait, and
//! every other command closes the box and runs as usual.

use std::borrow::Cow;
use std::path::PathBuf;

use super::bars::List;
use super::fields::{Edited, TextPlaces, edit_line};
use super::input::Input;
use super::overlay::{self, Choice, Places, beside_icon, row_height, text_in_row};
use super::quick_open::{self, Found, Recent};
use super::repository::branches::Purpose;
use super::search::edits_text;
use super::{Workspace, label, palette};
use crate::access::{Part, Role, Span};
use crate::commands::{self, PALETTE};
use crate::completing::rank;
use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::frame::{Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::indentation::Level;
use crate::lang;
use crate::outline::Place;
use crate::settings::{self, SETTINGS};
use crate::theme::schemes;
use crate::ui::{Command, Event, Key, Language, MouseAction, Platform};

/// The most entries that Search Everywhere lists: with the two headings the
/// box shows them without scrolling. The whole lists are those of quick open
/// and of the palette.
const ENTRIES: usize = 10;
/// How many of them a group gets at least, if it has so many.
const LEAST: usize = 5;
/// How far the entries of a group are indented below its heading, and those of
/// an outline for each level, in cells; so many levels show as such.
const INDENT: f32 = 2.0;
const DEEPEST: usize = 8;
/// The cells that the field keeps for what is typed; the note beside it
/// gives way in a narrower box.
const FIELD: f32 = 12.0;

/// What the box lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The commands.
    Commands,
    /// The languages for the active file, which has this one.
    Languages(lang::Language),
    /// The encodings for it, which has this one.
    Encodings(Encoding),
    /// The line endings for it, whose new lines have `own`, while some lines
    /// have the other one when it is `mixed`.
    LineEndings { own: LineEnding, mixed: bool },
    /// The levels of indentation for it, which has the one `current`, and `own`
    /// without a choice of the user; it is in `language`.
    Indentations {
        own: Level,
        current: Level,
        language: lang::Language,
    },
    /// The names that a setting can have, by its place in [`SETTINGS`], from the
    /// page of these: fonts, shells or colour schemes.
    Names(usize),
    /// The files of the window's folder.
    Files,
    /// The files opened last.
    Recent,
    /// Files and commands, each group under a heading.
    Everywhere,
    /// Where the typed line is.
    Line,
    /// The outline of the active file, whose cursor is in this place.
    Outline(Option<usize>),
    /// The branches of the repository, or a name or an address for it.
    Branches(Purpose),
}

impl Kind {
    /// The command that opens the box with this list.
    const fn command(self) -> Command {
        match self {
            Self::Commands => Command::CommandPalette,
            Self::Languages(_) => Command::ChangeLanguage,
            Self::Encodings(_) => Command::ChangeEncoding,
            Self::LineEndings { .. } => Command::ChangeLineEnding,
            Self::Indentations { .. } => Command::ChangeIndentation,
            Self::Names(_) => Command::Settings,
            Self::Files => Command::QuickOpen,
            Self::Recent => Command::RecentFiles,
            Self::Everywhere => Command::SearchEverywhere,
            Self::Line => Command::GoToLine,
            Self::Outline(_) => Command::Outline,
            Self::Branches(purpose) => match purpose {
                Purpose::Switch => Command::Branches,
                Purpose::Merge => Command::MergeBranch,
                Purpose::Delete => Command::DeleteBranch,
                Purpose::Create => Command::NewBranch,
                Purpose::Rename => Command::RenameBranch,
            },
        }
    }

    /// Whether the list has the files of the window's folder.
    pub(super) const fn has_folder(self) -> bool {
        matches!(self, Self::Files | Self::Everywhere)
    }

    /// Whether the list has the files opened last.
    const fn has_recent(self) -> bool {
        matches!(self, Self::Files | Self::Recent | Self::Everywhere)
    }

    /// Whether `row` is what the active file has now, or the settings.
    fn is_own(self, row: &Row) -> bool {
        match (self, row) {
            (Self::Languages(own), Row::Language(language)) => *language == own,
            (Self::Encodings(own), Row::Encoding(index)) => Encoding::ALL[*index] == own,
            (Self::LineEndings { own, .. }, Row::LineEnding(index)) => {
                LineEnding::ALL[*index] == own
            }
            (Self::Indentations { current, .. }, Row::Indentation(level)) => *level == current,
            (Self::Names(_), Row::Name { is_set, .. }) => *is_set,
            (Self::Outline(own), Row::Place(index)) => Some(*index) == own,
            _ => false,
        }
    }

    /// What marks `row` in `language`: what the file has now, and the
    /// indentation that it would have without a choice of the user.
    fn mark(self, row: &Row, language: Language) -> Cow<'static, str> {
        match (self, row) {
            (Self::LineEndings { mixed: true, .. }, row) if self.is_own(row) => {
                language.pick("current, mixed", "aktuell, gemischt")
            }
            (Self::Outline(_), _) => Cow::Borrowed(""),
            (_, row) if self.is_own(row) => language.pick("current", "aktuell"),
            (Self::Indentations { own, .. }, Row::Indentation(level)) if *level == own => {
                language.pick("default", "Standard")
            }
            _ => Cow::Borrowed(""),
        }
    }
}

/// A group of Search Everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Files,
    Commands,
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// The heading of a group, which nobody can take; an entry follows it.
    Heading(Group),
    File(Found),
    /// A command, an index into [`PALETTE`].
    Command(usize),
    Language(lang::Language),
    /// An encoding, an index into [`Encoding::ALL`].
    Encoding(usize),
    /// A line ending, an index into [`LineEnding::ALL`].
    LineEnding(usize),
    /// A level of indentation.
    Indentation(Level),
    /// A name that a setting can have, and whether it has it. An empty one stands for
    /// that of the editor.
    Name {
        name: String,
        is_set: bool,
    },
    /// What Go to Line says about the typed line, in the text as it is when
    /// the row is drawn or taken.
    Line,
    /// A place of the outline.
    Place(usize),
    /// A branch, by its number.
    Branch(usize),
    /// What Enter does with the typed name or address.
    Typed,
}

/// What a row says for the name `name` of a setting.
fn shown(name: &str, language: Language) -> String {
    if name.is_empty() {
        settings::as_in_the_editor(language)
    } else {
        name.to_owned()
    }
}

impl Row {
    /// Whether nobody can take it.
    const fn is_note(&self) -> bool {
        matches!(self, Self::Heading(_))
    }
}

/// The open box.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chooser {
    pub(super) kind: Kind,
    /// What is typed.
    input: Input,
    rows: Vec<Row>,
    choice: Choice,
    /// Whether the user chose the row, which then stays chosen when other
    /// files arrive; until then the choice is on the first entry.
    is_chosen: bool,
    /// The language of the names.
    language: Language,
    /// The shortcut of each command of [`PALETTE`], as the system writes
    /// it.
    labels: Vec<Option<String>>,
    /// The files opened last, as they were when the box opened.
    recent: Vec<Recent>,
    /// The outline of the active file.
    places: Vec<Place>,
}

impl Chooser {
    /// The branches of the list have other numbers: `now` tells that of each, and nothing
    /// for one that is gone.
    pub(super) fn renumber_branches(&mut self, now: impl Fn(usize) -> Option<usize>) {
        for row in &mut self.rows {
            if let Row::Branch(index) = row {
                *index = now(*index).unwrap_or(usize::MAX);
            }
        }
    }

    /// What the box is called, which its empty field says.
    fn name(&self) -> String {
        let name = match self.kind {
            Kind::Names(index) => SETTINGS[index].label(self.language),
            kind => commands::name(kind.command(), self.language).unwrap_or_default(),
        };
        name.trim_end_matches(['\u{2026}', ' ']).to_owned()
    }

    /// The field that is typed in.
    pub(super) const fn input_mut(&mut self) -> &mut Input {
        &mut self.input
    }

    /// Selects `span` of what the field shows.
    pub(super) fn select_shown(&mut self, span: Span) {
        self.input.select_bytes(span);
    }

    fn is_heading(&self, row: usize) -> bool {
        matches!(self.rows.get(row), Some(Row::Heading(_)))
    }

    /// Chooses `row`, or beside one that nobody can take the entry next to it on the way
    /// `down` or up.
    fn choose(&mut self, row: usize, down: bool, shown: usize) {
        let mut row = row;
        if self.rows.get(row).is_some_and(Row::is_note) {
            row = if down || row == 0 { row + 1 } else { row - 1 };
        }
        self.choice.choose(row, self.rows.len(), shown);
        // The first row shown keeps its heading, if there is room for both.
        if row > 0 && row == self.choice.first && shown > 1 && self.is_heading(row - 1) {
            self.choice.first = row - 1;
        }
    }

    /// Moves the choice by Up, Down, Page Up or Page Down.
    fn step(&mut self, key: Key, shown: usize) -> bool {
        let moved = self.choice.key(key, self.rows.len(), shown);
        let down = matches!(key, Key::Down | Key::PageDown);
        self.choose(self.choice.chosen, down, shown);
        self.is_chosen |= moved;
        moved
    }

    /// Chooses the row after the chosen one, round the list.
    fn choose_next(&mut self, shown: usize) -> bool {
        let next = (self.choice.chosen + 1) % self.rows.len().max(1);
        self.choose(next, true, shown);
        self.is_chosen = true;
        true
    }

    /// Chooses the first entry of the next group, round the list.
    fn choose_group(&mut self, shown: usize) -> bool {
        let headings = (0..self.rows.len()).filter(|&row| self.is_heading(row));
        let next = headings
            .clone()
            .find(|&row| row > self.choice.chosen)
            .or_else(|| headings.clone().next().filter(|_| headings.count() > 1));
        if let Some(heading) = next {
            self.choose(heading, true, shown);
            self.is_chosen = true;
        }
        next.is_some()
    }
}

impl Workspace {
    /// Opens the box with the list `kind`, in place of an open one; Go to
    /// Line only with a text.
    pub(super) fn open_chooser(
        &mut self,
        kind: Kind,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut typed = String::new();
        if kind == Kind::Line {
            let Some(line) = self.line_to_start_with() else {
                return false;
            };
            typed = line;
        }
        if kind == Kind::Branches(Purpose::Rename) {
            typed = self.branch_to_rename().unwrap_or_default();
        }
        if kind.has_folder() {
            self.gather(platform);
        }
        let recent = if kind.has_recent() {
            self.recent_files(kind == Kind::Files)
        } else {
            Vec::new()
        };
        self.look_up(&recent, platform);
        let language = self.language_now(platform);
        let mut chooser = Chooser {
            kind,
            input: Input::starting_with(&typed),
            rows: Vec::new(),
            choice: Choice::default(),
            is_chosen: false,
            language,
            labels: PALETTE
                .iter()
                .map(|entry| platform.shortcut_label(entry.command, language))
                .collect(),
            recent,
            places: Vec::new(),
        };
        self.fill_chooser(&mut chooser, viewport);
        self.chooser = Some(chooser);
        true
    }

    /// Whether the open box has the list of fonts.
    pub(super) fn lists_fonts(&self) -> bool {
        let chooser = self.chooser.as_ref();
        chooser.is_some_and(
            |chooser| matches!(chooser.kind, Kind::Names(index) if SETTINGS[index].is_font()),
        )
    }

    /// Whether the open box lists branches.
    pub(super) fn lists_branches(&self) -> bool {
        let chooser = self.chooser.as_ref();
        chooser.is_some_and(|chooser| matches!(chooser.kind, Kind::Branches(_)))
    }

    /// Whether the open box is that for the outline.
    pub(super) fn lists_outline(&self) -> bool {
        let chooser = self.chooser.as_ref();
        chooser.is_some_and(|chooser| matches!(chooser.kind, Kind::Outline(_)))
    }

    /// Gives the open box the outline `places` of the active file, whose cursor
    /// is at `at`.
    pub(super) fn fill_outline(&mut self, places: Vec<Place>, at: usize, viewport: &Viewport) {
        if let Some(chooser) = &mut self.chooser
            && matches!(chooser.kind, Kind::Outline(_))
        {
            chooser.kind = Kind::Outline(crate::outline::around(&places, at));
            chooser.places = places;
            self.refill_chooser(viewport);
        }
    }

    /// Lists the rows of the open box again, for other files or fonts.
    pub(super) fn refill_chooser(&mut self, viewport: &Viewport) {
        if let Some(mut chooser) = self.chooser.take() {
            self.fill_chooser(&mut chooser, viewport);
            self.chooser = Some(chooser);
        }
    }

    /// The disk told whether the files `files` are there: the open box lists
    /// those that are among the files opened last. Returns whether that
    /// changed anything.
    pub(super) fn looked_up(&mut self, files: &[(PathBuf, bool)], viewport: &Viewport) -> bool {
        let Some(chooser) = &mut self.chooser else {
            return false;
        };
        let mut changed = false;
        for recent in &mut chooser.recent {
            let looked = files.iter().find(|(path, _)| *path == recent.path);
            if let Some((_, is_there)) = looked {
                changed |= recent.is_listed != *is_there;
                recent.is_listed = *is_there;
            }
        }
        if changed {
            self.refill_chooser(viewport);
        }
        changed
    }

    /// Lists what `chooser` has for what is typed and chooses the first
    /// entry, or while nothing is typed what the file has now; the row that
    /// the user chose stays chosen while it is listed.
    fn fill_chooser(&self, chooser: &mut Chooser, viewport: &Viewport) {
        let rows = self.chooser_rows(chooser);
        let before = std::mem::replace(&mut chooser.rows, rows);
        let chosen = before
            .get(chooser.choice.chosen)
            .filter(|_| chooser.is_chosen)
            .and_then(|chosen| chooser.rows.iter().position(|row| row == chosen));
        let row = chosen.unwrap_or_else(|| {
            chooser.is_chosen = false;
            chooser.choice = Choice::default();
            // Who types looks for another one.
            let is_typed = !chooser.input.text().trim().is_empty();
            let mut rows = chooser.rows.iter();
            let own = rows.position(|row| !is_typed && chooser.kind.is_own(row));
            own.unwrap_or(0)
        });
        let shown = Places::new(chooser.rows.len(), viewport).rows;
        chooser.choose(row, true, shown);
    }

    /// The rows of `chooser` for what is typed.
    fn chooser_rows(&self, chooser: &Chooser) -> Vec<Row> {
        let typed = chooser.input.text();
        let language = chooser.language;
        let run_last = &self.editor.borrow().recent_commands;
        let offers = |command| self.offers(command);
        let commands = || palette::commands(&typed, run_last, language, offers);
        match chooser.kind {
            Kind::Commands => commands().into_iter().map(Row::Command).collect(),
            Kind::Languages(_) => {
                let name = |own: lang::Language, language| Cow::Borrowed(own.name(language));
                let all = lang::offered();
                let found = palette::named(&all, name, &typed, language);
                let row = |index: usize| Row::Language(all[index]);
                found.into_iter().map(row).collect()
            }
            Kind::Encodings(_) => {
                let found = palette::named(&Encoding::ALL, Encoding::name, &typed, language);
                found.into_iter().map(Row::Encoding).collect()
            }
            Kind::LineEndings { .. } => {
                let name = |ending: LineEnding, _| Cow::Borrowed(ending.name());
                let found = palette::named(&LineEnding::ALL, name, &typed, language);
                found.into_iter().map(Row::LineEnding).collect()
            }
            Kind::Indentations {
                own,
                current,
                language: of_file,
            } => {
                let levels = Level::choices(of_file, [own, current]);
                let name = |level: Level, language| Cow::Owned(level.name(language));
                let found = palette::named(&levels, name, &typed, language);
                let level = |index: usize| Row::Indentation(levels[index]);
                found.into_iter().map(level).collect()
            }
            Kind::Names(setting) => {
                let names = self.names_of(setting);
                let numbers: Vec<usize> = (0..names.len()).collect();
                let name = |number: usize, language| Cow::Owned(shown(&names[number], language));
                let found = palette::named(&numbers, name, &typed, language);
                let row = |index: usize| Row::Name {
                    name: names[index].clone(),
                    is_set: self.is_name_set(setting, &names[index]),
                };
                found.into_iter().map(row).collect()
            }
            Kind::Files => self
                .files(&typed, &chooser.recent, quick_open::MOST)
                .into_iter()
                .map(Row::File)
                .collect(),
            Kind::Recent => quick_open::recent(&typed, &chooser.recent, quick_open::MOST)
                .into_iter()
                .map(Row::File)
                .collect(),
            Kind::Everywhere => {
                let mut commands = commands();
                let mut files = if typed.trim().is_empty() {
                    // Before anything is typed, only what was used last.
                    commands.retain(|&index| run_last.contains(&PALETTE[index].command));
                    quick_open::recent(&typed, &chooser.recent, ENTRIES)
                } else {
                    self.files(&typed, &chooser.recent, ENTRIES)
                };
                files.truncate(ENTRIES - commands.len().min(LEAST));
                commands.truncate(ENTRIES - files.len());
                let mut rows = Vec::with_capacity(ENTRIES + 2);
                if !files.is_empty() {
                    rows.push(Row::Heading(Group::Files));
                    rows.extend(files.into_iter().map(Row::File));
                }
                if !commands.is_empty() {
                    rows.push(Row::Heading(Group::Commands));
                    rows.extend(commands.into_iter().map(Row::Command));
                }
                rows
            }
            Kind::Line => vec![Row::Line],
            Kind::Outline(_) => {
                let mut found: Vec<(u8, usize)> = Vec::new();
                for (index, place) in chooser.places.iter().enumerate() {
                    let mut worst = 0;
                    let fits = typed.split_whitespace().all(|part| {
                        rank(part, &place.name).is_some_and(|rank| {
                            worst = worst.max(rank);
                            true
                        })
                    });
                    if fits {
                        found.push((worst, index));
                    }
                }
                found.sort_unstable();
                found
                    .into_iter()
                    .map(|(_, index)| Row::Place(index))
                    .collect()
            }
            Kind::Branches(purpose) => self.rows_for(purpose, &typed),
        }
    }

    /// What `row` of `chooser` says.
    fn row_name(&self, row: &Row, chooser: &Chooser) -> String {
        let language = chooser.language;
        match row {
            Row::Heading(Group::Files) => language.pick("Files", "Dateien").into_owned(),
            Row::Heading(Group::Commands) => language.pick("Commands", "Befehle").into_owned(),
            Row::File(found) => found.shown.clone(),
            Row::Command(index) => PALETTE[*index].name(language).into_owned(),
            Row::Language(own) => own.name(language).to_owned(),
            Row::Encoding(index) => Encoding::ALL[*index].name(language).into_owned(),
            Row::LineEnding(index) => LineEnding::ALL[*index].name().to_owned(),
            Row::Indentation(level) => level.name(language),
            Row::Name { name, .. } => shown(name, language),
            Row::Line => self.line_row(&chooser.input.text(), language),
            Row::Place(index) => chooser.places[*index].name.clone(),
            Row::Branch(index) => self.name_of_branch(*index),
            Row::Typed => {
                let Kind::Branches(purpose) = chooser.kind else {
                    return String::new();
                };
                self.said_of(purpose, &chooser.input.text(), language).0
            }
        }
    }

    /// The box with its field, what it says beside that and the `rows` that show, for
    /// whoever reads it aloud.
    fn describe_chooser(
        &self,
        chooser: &Chooser,
        (field, note): (&TextPlaces, &str),
        places: &Places,
        rows: Vec<Part>,
        viewport: &Viewport,
    ) -> Part {
        let name = chooser.name();
        let area = places.area();
        let head = Rect {
            height: places.list_top - places.top,
            ..area
        };
        let own = (name.as_str(), head);
        let field = field.described(own, &chooser.input, true, viewport, 0.0);
        let list = Rect {
            y: places.list_top,
            height: places.row_top(places.rows, viewport) - places.list_top,
            ..area
        };
        let list = Part::new(Role::List, self.word("Results", "Ergebnisse"), list).with(rows);
        let note = (!note.is_empty()).then(|| Part::new(Role::Label, note, head));
        let own = Part::new(Role::Group, name.as_str(), area).keyed("box");
        own.with([field]).with(note).with([list])
    }

    /// The `row` at `index`, which shows in `area` and is the one that Enter takes if it
    /// `is_chosen`.
    fn describe_row(
        &self,
        (index, row): (usize, &Row),
        chooser: &Chooser,
        is_chosen: bool,
        area: Rect,
    ) -> Part {
        let language = chooser.language;
        if let Row::Heading(_) = row {
            let name = self.row_name(row, chooser);
            return Part::new(Role::Heading, name, area).keyed(index);
        }
        let (name, about) = match row {
            Row::File(found) => {
                let (folder, name) = found.shown.rsplit_once('/').unwrap_or(("", &found.shown));
                (name.to_owned(), folder.to_owned())
            }
            Row::Command(index) => {
                let keys = chooser.labels[*index].clone().unwrap_or_default();
                (self.row_name(row, chooser), keys)
            }
            Row::Place(index) => {
                let place = &chooser.places[*index];
                (place.name.clone(), place.kind.clone())
            }
            Row::Branch(index) => {
                let mark = self.mark_of_branch(*index, language);
                (self.row_name(row, chooser), mark)
            }
            _ => {
                let mark = chooser.kind.mark(row, language).into_owned();
                (self.row_name(row, chooser), mark)
            }
        };
        let own = Part::new(Role::ListItem, name, area).keyed(index);
        let own = own.about(about).placed(index, chooser.rows.len());
        match row {
            Row::Place(index) => {
                let depth = chooser.places[*index].depth;
                own.deep(depth).active(is_chosen)
            }
            _ => own.active(is_chosen),
        }
    }

    /// Where the text of the field is, and what the box says beside it, when
    /// there is room for both: that ignored files are included, and that the
    /// folder has more files than the box finds.
    fn chooser_field(
        &self,
        chooser: &Chooser,
        places: &Places,
        viewport: &Viewport,
    ) -> (TextPlaces, String) {
        let cell = viewport.interface.cell_width;
        let (left, right) = places.text_edges(viewport);
        let mut field = TextPlaces {
            left,
            right,
            top: places.field_top(viewport),
            lines: 1,
        };
        let note = match (self.gathered.include_ignored, self.gathered.is_cut) {
            (true, false) => ("with ignored files", "mit ignorierten Dateien"),
            (false, true) => ("first 500,000 files", "erste 500 000 Dateien"),
            (true, true) => (
                "first 500,000 files, including ignored ones",
                "erste 500 000 Dateien, einschließlich ignorierter",
            ),
            (false, false) => ("", ""),
        };
        if chooser.kind.has_folder() && !note.0.is_empty() {
            let note = chooser.language.pick(note.0, note.1);
            let taken = (label::width(&viewport.interface, &note) + 1.0) * cell;
            if right - taken - left >= FIELD * cell {
                field.right -= taken;
                return (field, note.into_owned());
            }
        }
        (field, String::new())
    }

    /// Hands `event` to the open box; `None` when the box leaves it to the
    /// window, otherwise whether anything changed.
    pub(super) fn chooser_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        // Time, focus, saving, gathering and watching files pass the box by.
        if !event.is_input() {
            return None;
        }
        let mut chooser = self.chooser.take()?;
        let places = Places::new(chooser.rows.len(), viewport);
        let shown = places.rows;
        chooser.choice.settle(chooser.rows.len(), shown);
        let mut taken = None;
        let changed = match event {
            Event::Command(command) if *command == chooser.kind.command() => match chooser.kind {
                Kind::Commands
                | Kind::Languages(_)
                | Kind::Encodings(_)
                | Kind::LineEndings { .. }
                | Kind::Indentations { .. }
                | Kind::Names(_)
                | Kind::Line
                | Kind::Outline(_)
                | Kind::Branches(_) => return Some(true),
                Kind::Files => {
                    self.chooser = Some(chooser);
                    return Some(self.toggle_ignored(platform));
                }
                Kind::Recent => chooser.choose_next(shown),
                Kind::Everywhere => chooser.choose_group(shown),
            },
            Event::Command(Command::ToggleIgnoredFiles) if chooser.kind.has_folder() => {
                self.chooser = Some(chooser);
                return Some(self.toggle_ignored(platform));
            }
            Event::Command(command) if command.list_key().is_some() => command
                .list_key()
                .filter(|key| matches!(key, Key::PageUp | Key::PageDown))
                .is_some_and(|key| chooser.step(key, shown)),
            Event::Command(command) if edits_text(*command) => false,
            Event::Key {
                key: Key::Escape, ..
            }
            | Event::ContextMenu(_)
            | Event::MiddlePress { .. } => return Some(true),
            Event::Key {
                key: Key::Enter, ..
            } => {
                taken = Some(chooser.choice.chosen);
                false
            }
            Event::Key { key: Key::Tab, .. } => {
                chooser.kind == Kind::Everywhere && chooser.choose_group(shown)
            }
            Event::Key {
                key: key @ (Key::Up | Key::Down | Key::PageUp | Key::PageDown),
                ..
            } => chooser.step(*key, shown),
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => {
                if !places.contains(*x, *y) {
                    return Some(true);
                }
                self.pressed_in_box = true;
                let row = places.row_at(*y, viewport);
                taken = row.map(|row| chooser.choice.first + row);
                *y < places.list_top
            }
            Event::Mouse { .. } => false,
            Event::Scroll { wheel, .. } => {
                let rows = wheel.rows(shown, row_height(viewport));
                chooser.choice.scroll(rows, chooser.rows.len(), shown)
            }
            // Another command closes the box and runs as usual, and dropped
            // files open as usual.
            _ => match edit_line(&mut chooser.input, event, platform)? {
                Edited::Text => {
                    chooser.is_chosen = false;
                    self.fill_chooser(&mut chooser, viewport);
                    true
                }
                Edited::Caret => true,
                Edited::Nothing => false,
            },
        };
        let row = taken.and_then(|row| chooser.rows.get(row));
        if let Some(row) = row
            && self.take_from_chooser(row, &chooser, viewport, platform)
        {
            return Some(true);
        }
        self.chooser = Some(chooser);
        Some(changed)
    }

    /// Does what `row` of the box stands for, while the box is closed;
    /// returns whether it stays so.
    fn take_from_chooser(
        &mut self,
        row: &Row,
        chooser: &Chooser,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        match row {
            Row::Heading(_) => return false,
            Row::File(found) => {
                self.open_path(&found.path, platform);
            }
            Row::Command(index) => {
                self.run_by_name(PALETTE[*index].command, viewport, platform);
            }
            Row::Language(own) => self.set_language(*own, viewport),
            Row::Encoding(index) => self.set_encoding(Encoding::ALL[*index]),
            Row::LineEnding(index) => self.set_line_ending(LineEnding::ALL[*index]),
            Row::Indentation(level) => self.set_level(*level, viewport),
            Row::Name { name, .. } => self.take_name(name, platform),
            Row::Line => {
                let Some(target) = self.line_target(&chooser.input.text()) else {
                    return false;
                };
                self.jump_to(target.at, Command::GoToLine, viewport);
            }
            Row::Place(index) => {
                self.jump_to(chooser.places[*index].at, Command::Outline, viewport);
            }
            Row::Branch(index) => {
                if let Kind::Branches(purpose) = chooser.kind {
                    self.take_branch(purpose, *index, platform);
                }
            }
            Row::Typed => {
                let Kind::Branches(purpose) = chooser.kind else {
                    return false;
                };
                return self.take_typed_for(purpose, &chooser.input.text(), platform);
            }
        }
        true
    }

    /// Where the open box lies in the window.
    pub(super) fn chooser_area(&self, viewport: &Viewport) -> Option<Rect> {
        let chooser = self.chooser.as_ref()?;
        Some(Places::new(chooser.rows.len(), viewport).area())
    }

    /// Where the text of its field lies in the window.
    pub(super) fn place_in_chooser(&self, viewport: &Viewport) -> Option<TextPlaces> {
        let chooser = self.chooser.as_ref()?;
        let places = Places::new(chooser.rows.len(), viewport);
        Some(self.chooser_field(chooser, &places, viewport).0)
    }

    /// Whether the height `y` in the open box is that of its field, where a
    /// press puts the caret.
    pub(super) fn is_over_chooser_text(&self, y: f32, viewport: &Viewport) -> bool {
        self.chooser
            .as_ref()
            .is_some_and(|chooser| y < Places::new(chooser.rows.len(), viewport).list_top)
    }

    /// The list of the open box with its scroll bar.
    pub(super) fn chooser_list(&self, viewport: &Viewport) -> Option<List> {
        let chooser = self.chooser.as_ref()?;
        let count = chooser.rows.len();
        Some(Places::new(count, viewport).list(chooser.choice, count, viewport))
    }

    /// The first row that the open box shows.
    pub(super) fn chooser_first(&self) -> Option<usize> {
        self.chooser.as_ref().map(|chooser| chooser.choice.first)
    }

    /// Scrolls the list of the open box to the row nearest to `place`;
    /// returns whether it moved.
    pub(super) fn scroll_chooser_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        self.chooser.as_mut().is_some_and(|chooser| {
            let count = chooser.rows.len();
            let shown = Places::new(count, viewport).rows;
            chooser.choice.go(place, count, shown)
        })
    }

    /// Draws the open box into `layer`.
    pub(super) fn draw_chooser(&self, viewport: &Viewport, layer: &mut Layer) {
        let Some(chooser) = &self.chooser else {
            return;
        };
        let palette = viewport.palette();
        let cell = viewport.interface.cell_width;
        let ascent = viewport.interface.ascent;
        let places = Places::new(chooser.rows.len(), viewport);
        overlay::draw_frame(&places, viewport, layer);
        let (field, note) = self.chooser_field(chooser, &places, viewport);
        if chooser.input.is_empty() {
            field.draw_hint(&chooser.name(), viewport, 0.0, layer);
        }
        field.draw(&chooser.input, true, viewport, 0.0, layer);
        let (left, right) = places.text_edges(viewport);
        label::put(
            &mut layer.glyphs,
            &viewport.interface,
            &note,
            right - label::width(&viewport.interface, &note) * cell,
            field.top + ascent,
            palette.dim,
            right,
        );
        // A line parts the field from the list.
        if viewport.chrome.air > 0.0 && places.rows > 0 {
            let area = places.area();
            let line = Rect {
                y: places.list_top - (places.padding / 2.0).round(),
                height: viewport.scale.round().max(1.0),
                ..area
            };
            layer.quads.push(Quad::new(line, palette.border));
        }
        let right = places.rows_end(viewport);
        let mut choice = chooser.choice;
        choice.settle(chooser.rows.len(), places.rows);
        let first = choice.first;
        let mut told = Vec::new();
        let shown = chooser.rows.iter().enumerate().skip(first);
        for (index, row) in shown.take(places.rows) {
            // What is only there to be read is dimmed and not marked, and so is what says
            // how something has to be typed.
            let is_hint = match (row, chooser.kind) {
                (Row::Typed, Kind::Branches(purpose)) => {
                    let typed = chooser.input.text();
                    !self.said_of(purpose, &typed, chooser.language).1
                }
                _ => row.is_note(),
            };
            let is_chosen = index == choice.chosen && !is_hint;
            if is_chosen {
                overlay::draw_chosen(&places, index - first, viewport, layer);
            }
            if viewport.describes {
                let area = Rect {
                    y: places.row_top(index - first, viewport),
                    height: row_height(viewport),
                    ..places.area()
                };
                told.push(self.describe_row((index, row), chooser, is_chosen, area));
            }
            let baseline = places.row_top(index - first, viewport) + text_in_row(viewport);
            let is_grouped = chooser.kind == Kind::Everywhere && !matches!(row, Row::Heading(_));
            let left = if is_grouped {
                left + INDENT * cell
            } else if let Row::Place(index) = row
                && chooser.input.is_empty()
            {
                // What is typed leaves nothing of the order of the text.
                #[expect(clippy::cast_precision_loss, reason = "a few levels")]
                let depth = chooser.places[*index].depth.min(DEEPEST) as f32;
                left + depth * INDENT * cell
            } else {
                left
            };
            let right = match (row, chooser.kind) {
                (Row::Name { name, .. }, Kind::Names(setting)) if SETTINGS[setting].is_scheme() => {
                    let scheme = schemes::scheme_or(name, palette);
                    let place = (right, places.row_top(index - first, viewport));
                    overlay::draw_colors(&scheme, place, viewport, layer) - cell
                }
                _ => right,
            };
            // A command shows its shortcut, what the file has a mark.
            let mark = match row {
                Row::File(found) => {
                    let size = viewport.chrome.icon;
                    let name = found.shown.rsplit('/').next().unwrap_or_default();
                    let top = places.row_top(index - first, viewport);
                    layer.icons.push(Mark {
                        icon: Icon::of_file(name),
                        x: left.round(),
                        y: top + ((row_height(viewport) - size) / 2.0).round(),
                        size,
                        color: palette.name,
                    });
                    let left = left + beside_icon(viewport);
                    quick_open::draw_found(found, layer, viewport, left, baseline, right);
                    continue;
                }
                Row::Command(index) => {
                    Cow::Borrowed(chooser.labels[*index].as_deref().unwrap_or_default())
                }
                Row::Place(index) => Cow::Borrowed(chooser.places[*index].kind.as_str()),
                Row::Branch(index) => Cow::Owned(self.mark_of_branch(*index, chooser.language)),
                row => chooser.kind.mark(row, chooser.language),
            };
            let mark = &*mark;
            let color = if is_hint { palette.dim } else { palette.name };
            let mark_left = right - label::width(&viewport.interface, mark) * cell;
            let glyphs = &mut layer.glyphs;
            label::put(
                glyphs,
                &viewport.interface,
                mark,
                mark_left,
                baseline,
                palette.dim,
                right,
            );
            let end = if mark.is_empty() {
                right
            } else {
                mark_left - cell
            };
            let name = self.row_name(row, chooser);
            label::put(
                glyphs,
                &viewport.interface,
                &name,
                left,
                baseline,
                color,
                end,
            );
        }
        if viewport.describes {
            let own = (&field, note.as_str());
            let own = self.describe_chooser(chooser, own, &places, told, viewport);
            layer.parts.push(own);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
