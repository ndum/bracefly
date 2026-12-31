//! Two states of a file with their lines level, in a tab of its own: what the file had
//! before beside what it has now, be it from the local history or from the commits, all
//! files that differ from the last commit, or those that a commit changed. At the left
//! is the list to choose from: the times at which the file was saved or changed, by
//! days, each with how many lines came and how many went, the commits that changed it,
//! or the files. An arrow brings one place back and a button the whole text, which is a
//! step of Undo in the file each time. Where the page is narrow, both texts stand in one
//! column.
//!
//! The page ([`super::page`]) knows the document of the file and holds the chosen
//! state against its text anew with every change, whichever window makes it. The file has a tab in
//! the same window, which sees to its saving; without one the page closes, too.

mod acting;
mod commits;
mod draw;
mod layout;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::{Rc, Weak};

use super::Workspace;
use super::document::{Document, Shared};
use super::fields::contains;
use super::overlay::Choice;
use super::page::{self, Way};
use super::sides::Side;
use crate::chronicle::calendar::Moment;
use crate::chronicle::{self, Chronicle, Refusal, State};
use crate::file::TextFile;
use crate::frame::{Rect, Viewport};
use crate::git::log::{Changed, OfFile};
use crate::leveled::Leveled;
use crate::near::Followed;
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::scroll::{Extent, Offset, count};
use crate::ui::{Language, Wheel};
use crate::view::{TextView, digits_of};
use crate::work::Work;
use commits::Commits;
use layout::Layout;

/// How many states are held against the one before them at once, for the numbers
/// beside their times.
const AT_ONCE: usize = 40;
/// The longest present text that a state is held against, in bytes: twice what a
/// state can have. Beside its history every change of the text is such a
/// comparison, and this one takes 30 ms.
const LONGEST: usize = 2 << 20;

/// How many lines came with a state and how many went.
type Sizes = (usize, usize);

/// What a row of the list stands for.
#[derive(Clone, Debug)]
enum What {
    /// A state that the editor kept.
    State(State),
    /// The commit that is checked out, by its number.
    Head(String),
    /// Another one that changed the file.
    Commit(Box<OfFile>),
    /// A file that differs, on a page about several of them.
    File(Box<Changed>),
}

/// Which text it is, whatever else comes into the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Version {
    /// The state since this moment.
    State(i64),
    /// The commit with this number, which is checked out.
    Head(String),
    /// Another one.
    Commit(String),
    /// The file at this path, against the commit with this number, and as it was on the
    /// disk where no tab shows it.
    File(String, String, Option<FileStamp>),
}

/// A time in the list.
#[derive(Debug)]
struct Entry {
    what: What,
    moment: Moment,
    /// What it has otherwise than the state before it, once somebody looked, with
    /// the time of that one; `None` in there where one of them could not be read.
    sizes: Option<(i64, Option<Sizes>)>,
}

impl Entry {
    fn version(&self) -> Version {
        match &self.what {
            What::State(state) => Version::State(state.at),
            What::Head(id) => Version::Head(id.clone()),
            What::Commit(own) => Version::Commit(own.commit.id.clone()),
            What::File(file) => Version::File(file.path.clone(), String::new(), None),
        }
    }

    /// The state that the editor kept.
    const fn state(&self) -> Option<&State> {
        match &self.what {
            What::State(state) => Some(state),
            _ => None,
        }
    }

    /// When the state begins; the least for what is no state.
    fn since(&self) -> i64 {
        self.state().map_or(i64::MIN, |state| state.at)
    }
}

/// What states have otherwise than the one before each, with the times of both.
type Counted = Vec<(i64, i64, Option<Sizes>)>;

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// The day of the times below it, by the place of the first of them.
    Day(usize),
    Time(usize),
}

/// The chosen state, held against the present text.
#[derive(Debug)]
struct Chosen {
    /// Which one it is.
    version_before: Version,
    /// Its text, with the colours of its language.
    view: TextView,
    both: Leveled,
    /// The words that differ in the lines that stand level, by the place and the
    /// line in it, as far as they showed.
    marks: HashMap<(usize, usize), [Vec<Range<usize>>; 2]>,
    /// The version of the present text.
    version: u64,
    /// The cells of the longest line of both.
    longest: usize,
}

/// A part of the page that answers to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A time, by its place in the list.
    Time(usize),
    /// The buttons that go to the place before and to the next one.
    Previous,
    Next,
    /// The one that brings the whole text back.
    Whole,
    /// The arrow that brings a place back.
    Place(usize),
}

/// Why no state can be held against the present text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Obstacle {
    /// That is still being read.
    Reading,
    /// The file has none.
    NoText,
    /// It is too long.
    TooLong,
    /// What the commit has is no text.
    NoOldText,
    /// Or it is too long.
    TooLongBefore,
    /// Or it only says where the file is kept.
    Elsewhere,
    /// Git could not give it.
    Unreadable,
}

/// Where the earlier texts come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The editor kept them.
    Local,
    /// They are in the commits.
    Commits,
    /// The page is about all files that differ from the last commit.
    Changes,
    /// It is about the files of a commit.
    Commit,
    /// It is about those of a request, whose page has the list of them.
    Request,
}

impl Kind {
    /// Whether the page is about one file, with a list of its earlier texts.
    const fn is_of_file(self) -> bool {
        matches!(self, Self::Local | Self::Commits)
    }
}

/// The page in its tab.
#[derive(Debug)]
pub(super) struct Page {
    /// The file. Its tabs hold it and not this page, because who closes the last of
    /// them has to know that it was that one.
    file: Weak<RefCell<Document>>,
    /// The present text where no tab has it, or that of a commit.
    own: Option<Shared>,
    kind: Kind,
    /// What the repository says of it, on every page but that of the local history.
    commits: Option<Box<Commits>>,
    /// The times, the latest first.
    entries: Vec<Entry>,
    /// The rows of the list with their days, of which one is chosen.
    lines: Vec<Line>,
    list: Choice,
    /// The moment of the last look, and the number of the history then.
    now: Option<(Moment, u64)>,
    /// Why there is nothing, where that has a reason.
    refusal: Option<Refusal>,
    chosen: Option<Chosen>,
    /// How far both texts are scrolled.
    down: Offset,
    across: Offset,
    /// The place that the keys go on from, and the one to begin with once the texts are
    /// there.
    place: usize,
    begins_at: Option<usize>,
    /// The file to choose once the list is there, and whether somebody just asked for
    /// it.
    chooses: Option<String>,
    is_new: bool,
    /// Whether the view of the changes has the list of its files.
    is_listed: bool,
    /// When the commit was made that the page is about.
    about_at: Option<Moment>,
    /// The document whose text the texts that are being read are for.
    present: Option<Weak<RefCell<Document>>>,
    /// How the chosen file is on the disk, where no tab shows it.
    stamps: Vec<(String, Option<FileStamp>)>,
    /// What finds the numbers beside the times.
    counting: Option<Work<Counted>>,
    obstacle: Option<Obstacle>,
}

impl Page {
    fn new(file: &Shared, kind: Kind) -> Self {
        Self {
            file: Rc::downgrade(file),
            own: None,
            kind,
            commits: (kind != Kind::Local).then(Box::default),
            entries: Vec::new(),
            lines: Vec::new(),
            list: Choice::default(),
            now: None,
            refusal: None,
            chosen: None,
            down: Offset::default(),
            across: Offset::default(),
            place: 0,
            begins_at: None,
            chooses: None,
            is_new: false,
            is_listed: false,
            about_at: None,
            present: None,
            stamps: Vec::new(),
            counting: None,
            obstacle: None,
        }
    }

    /// The part of the page of a request with its files, whose list that page has.
    pub(super) fn of_request() -> Self {
        let mut own = Self::new(&Rc::new(RefCell::new(Document::of_page())), Kind::Request);
        own.is_listed = true;
        own
    }

    /// The files that it is about.
    pub(super) fn files(&self) -> impl Iterator<Item = &Changed> {
        self.entries.iter().filter_map(|entry| match &entry.what {
            What::File(file) => Some(&**file),
            _ => None,
        })
    }

    /// The chosen one of them, by its place.
    pub(super) fn chosen_file(&self) -> Option<usize> {
        self.chosen_entry()
    }

    /// Chooses the file at `index`.
    pub(super) fn choose_file(&mut self, index: usize) {
        self.choose(index, usize::MAX);
    }

    /// Whether it is about the text of `document`.
    pub(super) fn is_of(&self, document: &Shared) -> bool {
        std::ptr::eq(self.file.as_ptr(), Rc::as_ptr(document))
    }

    /// Where its texts come from.
    pub(super) const fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether it is about one file.
    pub(super) const fn is_of_file(&self) -> bool {
        self.kind.is_of_file()
    }

    /// The commit that it is about.
    pub(super) fn commit(&self) -> Option<String> {
        let about = self.commits.as_ref()?.about.as_ref()?;
        Some(about.id.clone())
    }

    /// Whether what it shows can come back into a file.
    const fn can_take_back(&self) -> bool {
        !matches!(self.kind, Kind::Commit | Kind::Request)
    }

    /// What its tab is called.
    pub(super) fn name(&self, language: Language) -> String {
        let name = self.file().map(|file| file.borrow().name(language));
        let name = name.unwrap_or_default();
        let (english, german) = match self.kind {
            Kind::Local => (
                format!("Local History: {name}"),
                format!("Lokaler Verlauf: {name}"),
            ),
            Kind::Commits => (format!("Commits: {name}"), format!("Commits: {name}")),
            Kind::Changes => ("Changes".to_owned(), "Änderungen".to_owned()),
            Kind::Commit => {
                let commit = self.commits.as_ref().and_then(|own| own.about.as_ref());
                let id = commit.map_or("", |commit| commit.short());
                (format!("Commit {id}"), format!("Commit {id}"))
            }
            // It is a part of the page of the request.
            Kind::Request => (String::new(), String::new()),
        };
        language.pick(&english, &german).into_owned()
    }

    /// The file; `None` once its last tab has closed, before the page does.
    pub(super) fn file(&self) -> Option<Shared> {
        self.file.upgrade()
    }

    /// How far its texts and its list are scrolled, for the bars.
    pub(super) const fn scrolled(&self) -> (Offset, Offset, usize) {
        (self.down, self.across, self.list.first)
    }

    fn layout(&self, viewport: &Viewport, language: Language) -> Layout {
        let own = self.file();
        let lines = [
            self.chosen
                .as_ref()
                .map_or(0, |chosen| chosen.view.text.len_lines()),
            own.map_or(0, |file| file.borrow().view.text.len_lines()),
        ];
        let whole = words(language).whole;
        let whole = self.can_take_back().then_some(&*whole);
        let about = self.commits.as_ref().and_then(|own| own.about.as_ref());
        let rows = about.map_or(0, |commit| draw::rows_about(commit, viewport).len());
        let list = (self.kind, rows, !self.is_listed);
        Layout::new(viewport, list, lines.map(digits_of), whole)
    }

    /// The time that is chosen.
    fn chosen_entry(&self) -> Option<usize> {
        match self.lines.get(self.list.chosen) {
            Some(Line::Time(index)) => Some(*index),
            _ => None,
        }
    }

    /// Chooses the time `index`, and has its row and its day show in a list with
    /// room for `listed` rows.
    fn choose(&mut self, index: usize, listed: usize) {
        let is_it = |line: &Line| *line == Line::Time(index);
        let Some(row) = self.lines.iter().position(is_it) else {
            return;
        };
        let count = self.lines.len();
        if let Some(Line::Day(_)) = row.checked_sub(1).and_then(|above| self.lines.get(above)) {
            self.list.choose(row - 1, count, listed);
        }
        self.list.choose(row, count, listed);
    }

    /// Takes the states of the file from `chronicle`, whose number is `number`,
    /// as they are at `now`. The chosen one stays chosen, or the next older one
    /// where it is gone; at first it is the latest one that has another text than
    /// the file.
    fn read(
        &mut self,
        (chronicle, followed): (&Chronicle, &Followed),
        number: u64,
        now: Moment,
        moment_of: impl Fn(i64) -> Moment,
        listed: usize,
    ) {
        let Some(file) = self.file() else {
            return;
        };
        self.now = Some((now, number));
        let before = self.chosen_entry().map(|index| self.entries[index].since());
        let document = file.borrow();
        let path = document.view.path.clone().unwrap_or_default();
        let mut known = std::mem::take(&mut self.entries);
        // Where the history of a file lies goes by the end of its path.
        let states = { followed.reaches(&path) }.then(|| chronicle.states(&path));
        self.entries = { states.into_iter().flatten() }
            .map(|state| Entry {
                sizes: known
                    .iter_mut()
                    .find(|entry| entry.since() == state.at)
                    .and_then(|entry| entry.sizes.take()),
                moment: moment_of(state.at),
                what: What::State(state),
            })
            .collect();
        self.refusal = if self.entries.is_empty() {
            chronicle::refusal(&path)
        } else {
            None
        };
        self.lines = lines_of(&self.entries);
        let mut entries = self.entries.iter();
        let index = match before {
            Some(before) => entries.position(|entry| entry.since() <= before),
            None => entries.position(|entry| {
                let text = entry.state().and_then(State::text);
                text.is_some_and(|text| Leveled::of(&text, &document.view.text).count() > 0)
            }),
        };
        drop(document);
        let last = self.entries.len().saturating_sub(1);
        let index = index.unwrap_or(if before.is_some() { last } else { 0 });
        self.choose(index, listed);
    }

    /// Takes the time `index` out of the list, because its state is gone.
    fn forget(&mut self, index: usize) {
        self.entries.remove(index);
        self.lines = lines_of(&self.entries);
        self.list = Choice::default();
        let index = index.min(self.entries.len().saturating_sub(1));
        self.choose(index, 1);
    }

    /// Holds the chosen state against the present text, where one of them is
    /// another one than before; returns whether anything changed. A state that is
    /// gone meanwhile gives way to the next one.
    fn compare(&mut self) -> bool {
        let mut changed = false;
        loop {
            match self.compare_chosen() {
                Ok(has_changed) => return changed || has_changed,
                Err(index) => self.forget(index),
            }
            changed = true;
        }
    }

    /// The same for the state that is chosen.
    ///
    /// # Errors
    ///
    /// Its place in the list when it cannot be read.
    fn compare_chosen(&mut self) -> Result<bool, usize> {
        if !self.kind.is_of_file() {
            // Both texts of a file come together, and until then those of before show.
            let Some(index) = self.chosen_entry() else {
                return Ok(self.chosen.take().is_some());
            };
            let version = self.version_of(index);
            let commits = self.commits.as_mut();
            if commits.is_none_or(|own| own.text(&version).is_none()) {
                return Ok(false);
            }
        }
        let Some(file) = self.file() else {
            return Ok(self.chosen.take().is_some());
        };
        let document = file.borrow();
        let (new, version) = (&document.view.text, document.view.text_version());
        self.obstacle = if document.is_being_read() {
            Some(Obstacle::Reading)
        } else if !document.is_text() || document.is_made_text() {
            Some(Obstacle::NoText)
        } else {
            (new.len_bytes() > LONGEST).then_some(Obstacle::TooLong)
        };
        let chosen = self.chosen_entry().filter(|_| self.obstacle.is_none());
        let Some(index) = chosen else {
            return Ok(self.chosen.take().is_some());
        };
        let version_before = self.version_of(index);
        let entry = &self.entries[index];
        let had = self.chosen.take();
        let view = match had {
            Some(chosen) if chosen.version_before == version_before => {
                if chosen.version == version {
                    self.chosen = Some(chosen);
                    return Ok(false);
                }
                chosen.view
            }
            had => {
                let text = match (&entry.what, &mut self.commits) {
                    (What::State(state), _) => state.text().ok_or(index)?,
                    (_, None) => return Err(index),
                    (_, Some(commits)) => match commits.text(&version_before) {
                        Some(Ok(text)) => text,
                        Some(Err(obstacle)) => {
                            self.obstacle = Some(obstacle);
                            return Ok(had.is_some());
                        }
                        None => {
                            // The one before shows until this one is read.
                            self.chosen = had;
                            return Ok(false);
                        }
                    },
                };
                let file = TextFile {
                    text,
                    ..TextFile::default()
                };
                (self.down, self.across, self.place) = Default::default();
                let path = document.view.path.clone();
                let mut view = TextView::of_text(file, path, *document.view.properties());
                view.choose(document.view.choices());
                view
            }
        };
        self.place = self.begins_at.take().unwrap_or(self.place);
        let both = Leveled::of(&view.text, new);
        let longest = [&view, &document.view].map(|view| view.longest_of(0..view.text.len_lines()));
        self.place = self.place.min(both.count().saturating_sub(1));
        self.chosen = Some(Chosen {
            version_before,
            view,
            both,
            marks: HashMap::new(),
            version,
            longest: longest[0].max(longest[1]),
        });
        Ok(true)
    }

    /// Has the place that the keys are at show, a third from the top where it was
    /// out of sight.
    fn reveal(&mut self, layout: &Layout) {
        let Some(chosen) = self
            .chosen
            .as_ref()
            .filter(|chosen| chosen.both.count() > 0)
        else {
            return;
        };
        let rows = chosen.both.rows_of(self.place, layout.columns);
        let shown = self.down.whole_in(layout.room());
        let is_whole = rows.start >= shown.start && rows.end <= shown.end;
        // One that is higher than the page shows from its first row on.
        if !is_whole && rows.start != shown.start {
            let above = shown.len() / 3;
            self.down = Offset::at(rows.start.saturating_sub(above.min(shown.len() - 1)));
        }
    }

    /// The last row that can be at the top.
    fn last_down(&self, layout: &Layout) -> usize {
        let rows = self
            .chosen
            .as_ref()
            .map(|chosen| chosen.both.rows(layout.columns));
        let shown = count(layout.room()).max(1);
        rows.unwrap_or(0).saturating_sub(shown)
    }

    /// The last cell that can be at the left.
    fn last_across(&self, layout: &Layout, cell: f32) -> usize {
        let longest = self.chosen.as_ref().map_or(0, |chosen| chosen.longest);
        let room = layout.texts[0].width.min(layout.texts[1].width) / cell;
        // One cell more stands free behind the longest line.
        (longest + 1).saturating_sub(count(room))
    }

    /// Keeps the texts and the list within their ends.
    fn settle(&mut self, layout: &Layout, viewport: &Viewport) {
        self.down = self.down.moved(0.0, self.last_down(layout));
        let last = self.last_across(layout, viewport.text.cell_width);
        self.across = self.across.moved(0.0, last);
        self.list.settle(self.lines.len(), layout.listed());
    }

    /// Goes to the next place or the one before, and from the last one to the
    /// first.
    fn go(&mut self, forward: bool, layout: &Layout) -> bool {
        let count = self.chosen.as_ref().map_or(0, |chosen| chosen.both.count());
        let last = if forward { count.saturating_sub(1) } else { 0 };
        let is_at_end = count == 0 || self.place == last;
        if is_at_end && self.go_to_file(forward, layout) {
            return true;
        }
        if count == 0 {
            return false;
        }
        let step = if forward { 1 } else { count - 1 };
        self.place = (self.place + step) % count;
        self.reveal(layout);
        true
    }

    /// Goes on in the next file, at its first place, or with `forward` false in the one
    /// before, at its last place; a page about one file has no other.
    fn go_to_file(&mut self, forward: bool, layout: &Layout) -> bool {
        let count = self.entries.len();
        let index = self.chosen_entry().filter(|_| count > 1);
        let Some(index) = index.filter(|_| !self.kind.is_of_file()) else {
            return false;
        };
        let step = if forward { 1 } else { count - 1 };
        self.choose((index + step) % count, layout.listed());
        self.begins_at = Some(if forward { 0 } else { usize::MAX });
        true
    }

    /// What lies at the point `(x, y)` of the page, which lies in `view`.
    pub(super) fn target_at(
        &self,
        (x, y): (f32, f32),
        view: &Viewport,
        language: Language,
    ) -> Option<Target> {
        let layout = &self.layout(view, language);
        if layout.is_on_times(x, y) {
            let row = self.list.first + count((y - layout.times.y) / layout.step);
            return match self.lines.get(row)? {
                Line::Time(index) => Some(Target::Time(*index)),
                Line::Day(_) => None,
            };
        }
        let chosen = self
            .chosen
            .as_ref()
            .filter(|chosen| chosen.both.count() > 0)?;
        let buttons = [
            (layout.previous, Target::Previous),
            (layout.next, Target::Next),
            (layout.whole, Target::Whole),
        ];
        let button = buttons.iter().find(|(area, _)| contains(area, x, y));
        if let Some((_, target)) = button {
            return Some(*target);
        }
        if !contains(&layout.body, x, y) {
            return None;
        }
        let row = self.row_at(y, layout);
        let columns = layout.columns;
        let place =
            (row < chosen.both.rows(columns)).then(|| chosen.both.row(row, columns).place)??;
        let is_first = chosen.both.rows_of(place, columns).start == row;
        let is_on = contains(&layout.arrow(self.top_of(row, layout)), x, y);
        (is_first && is_on && self.can_take_back()).then_some(Target::Place(place))
    }

    /// The row of the texts at the height `y`.
    fn row_at(&self, y: f32, layout: &Layout) -> usize {
        let cut = (self.down.part * layout.line).round();
        self.down.whole + count((y - layout.body.y + cut) / layout.line)
    }

    /// The top edge of row `row` of the texts.
    fn top_of(&self, row: usize, layout: &Layout) -> f32 {
        let cut = (self.down.part * layout.line).round();
        #[expect(clippy::cast_precision_loss, reason = "a few rows of a window")]
        let rows = row as f32 - self.down.whole as f32;
        rows.mul_add(layout.line, layout.body.y) - cut
    }

    /// The states whose sizes the list needs from its rows that show on, each with
    /// the one before it.
    fn uncounted(&self, listed: usize) -> Vec<(State, State)> {
        let shown = self.lines.iter().skip(self.list.first).take(listed + 1);
        let times = shown.filter_map(|line| match line {
            Line::Time(index) => Some(*index),
            Line::Day(_) => None,
        });
        let pairs = times.filter_map(|index| {
            let (entry, before) = (&self.entries[index], self.entries.get(index + 1)?);
            let (state, before) = (entry.state()?, before.state()?);
            let is_known = entry.sizes.is_some_and(|(at, _)| at == before.at);
            (!is_known).then(|| (state.clone(), before.clone()))
        });
        pairs.take(AT_ONCE).collect()
    }

    /// Takes what was counted meanwhile; returns whether there was anything.
    fn take_sizes(&mut self) -> bool {
        let Some(counting) = self.counting.take() else {
            return false;
        };
        match counting.end() {
            Ok(counted) => {
                for (at, before, sizes) in counted {
                    let mut entries = self.entries.iter_mut();
                    if let Some(entry) = entries.find(|entry| entry.since() == at) {
                        entry.sizes = Some((before, sizes));
                    }
                }
                true
            }
            Err(counting) => {
                self.counting = Some(counting);
                false
            }
        }
    }
}

/// The rows of the list for `entries`: every time, and above the first one of each
/// day that day. The commit that is checked out stands above all days.
fn lines_of(entries: &[Entry]) -> Vec<Line> {
    let mut lines = Vec::with_capacity(entries.len());
    let mut day = None;
    for (index, entry) in entries.iter().enumerate() {
        let has_no_day = matches!(entry.what, What::Head(_) | What::File(_));
        if !has_no_day && day.replace(entry.moment.days) != Some(entry.moment.days) {
            lines.push(Line::Day(index));
        }
        lines.push(Line::Time(index));
    }
    lines
}

/// How many lines came with each of `pairs`, a state and the one before it, and
/// how many went, where both can be read.
fn counted(pairs: Vec<(State, State)>) -> Counted {
    let mut last: Option<(i64, Rope)> = None;
    let mut counted = Vec::with_capacity(pairs.len());
    for (state, before) in pairs {
        let own = last.take().filter(|(at, _)| *at == state.at);
        let own = own.map(|(_, text)| text).or_else(|| state.text());
        let text = before.text();
        let both = own.zip(text.as_ref());
        let sizes = both.map(|(own, text)| Leveled::of(text, &own).sizes());
        counted.push((state.at, before.at, sizes));
        last = text.map(|text| (before.at, text));
    }
    counted
}

/// The words of the page.
struct Words {
    whole: String,
    now: String,
}

fn words(language: Language) -> Words {
    let pick = |english, german| language.pick(english, german).into_owned();
    Words {
        whole: pick("Restore This Version", "Diese Version wiederherstellen"),
        now: pick("Current", "Aktuell"),
    }
}

impl Workspace {
    /// The page, when it shows on `side`.
    pub(super) fn earlier_on(&self, side: Side) -> Option<&Page> {
        match self.tab_on(side)?.page.as_ref()? {
            page::Page::Earlier(page) => Some(page),
            page::Page::Request(page) => Some(page.files()),
            page::Page::Settings(_) | page::Page::News(_) => None,
        }
    }

    fn earlier_mut_on(&mut self, side: Side) -> Option<&mut Page> {
        match self.page_mut_on(side)? {
            page::Page::Earlier(page) => Some(page),
            page::Page::Request(page) => Some(page.files_mut()),
            page::Page::Settings(_) | page::Page::News(_) => None,
        }
    }
}

impl Page {
    /// Holds the texts against each other where one changed, and keeps everything
    /// within its ends; returns whether anything changed.
    fn refresh(&mut self, view: &Viewport, language: Language) -> bool {
        let version = |page: &Self| {
            let chosen = page.chosen.as_ref();
            chosen.map(|chosen| chosen.version_before.clone())
        };
        let before = version(self);
        let changed = self.compare();
        let layout = self.layout(view, language);
        if before != version(self) {
            self.reveal(&layout);
        }
        self.settle(&layout, view);
        changed
    }

    /// The wheel over the page, which lies in `view`, at the point `(x, y)` of it:
    /// over the list it scrolls that, and elsewhere both texts. Returns whether
    /// anything moved.
    pub(super) fn scroll(
        &mut self,
        wheel: &Wheel,
        (x, y): (f32, f32),
        view: &Viewport,
        language: Language,
    ) -> bool {
        let layout = self.layout(view, language);
        if layout.is_on_times(x, y) {
            let (count, listed) = (self.lines.len(), layout.listed());
            let rows = wheel.rows(listed, layout.step);
            return self.list.scroll(rows, count, listed);
        }
        let before = (self.down, self.across);
        let shown = count(layout.room()).max(1);
        let cell = view.text.cell_width;
        let last = self.last_down(&layout);
        self.down = self.down.moved(wheel.rows(shown, layout.line), last);
        let across = wheel.sideways(shown, layout.line) * layout.line / cell;
        let last = self.last_across(&layout, cell);
        self.across = self.across.moved(across, last);
        before != (self.down, self.across)
    }

    /// Where `way` lies on the page, and how far it is; `None` when all of it
    /// shows.
    pub(super) fn part(
        &self,
        way: Way,
        view: &Viewport,
        language: Language,
    ) -> (Rect, Option<Extent>) {
        let layout = self.layout(view, language);
        #[expect(
            clippy::cast_precision_loss,
            reason = "rows and cells are far below 2^52"
        )]
        let extent = |shown: f32, place: Offset, last: usize| {
            (last > 0).then(|| Extent {
                shown: f64::from(shown),
                place: place.place(),
                last: last as f64,
            })
        };
        match way {
            Way::Beside => (
                layout.times,
                self.list.extent(self.lines.len(), layout.listed()),
            ),
            Way::Down => (
                layout.body,
                extent(layout.room(), self.down, self.last_down(&layout)),
            ),
            Way::Across => {
                let cell = view.text.cell_width;
                let room = layout.texts[0].width.min(layout.texts[1].width) / cell;
                let area = Rect {
                    x: layout.texts[0].x,
                    width: layout.body.x + layout.body.width - layout.texts[0].x,
                    ..layout.body
                };
                (
                    area,
                    extent(room, self.across, self.last_across(&layout, cell)),
                )
            }
        }
    }

    /// Scrolls `way` to `place`, as its bar does; returns whether it moved.
    pub(super) fn scroll_to(
        &mut self,
        way: Way,
        place: f64,
        view: &Viewport,
        language: Language,
    ) -> bool {
        let layout = self.layout(view, language);
        let before = (self.down, self.across);
        match way {
            Way::Beside => {
                let (count, listed) = (self.lines.len(), layout.listed());
                return self.list.go(place, count, listed);
            }
            Way::Down => self.down = Offset::to(place, self.last_down(&layout)),
            Way::Across => {
                let last = self.last_across(&layout, view.text.cell_width);
                self.across = Offset::to(place, last);
            }
        }
        before != (self.down, self.across)
    }
}

#[cfg(test)]
mod tests;
