//! The breakpoints: the lines at which a program that is debugged stands still.
//! They belong to the files and count in every window, and the session keeps
//! them.
//!
//! Each one holds on to its line: it goes along through every edit, also of
//! another window or program, and is gone with the line. While no text of its
//! file is there, only the number of its line is known.

use std::ops::Range;
use std::path::{Path, PathBuf};

use super::document::Document;
use super::editor::Editor;
use super::own_files::Described;
use super::pointer::Held;
use super::session::{count_of, path_of, path_value};
use super::sides::{Island, Side};
use super::tree::moved_path;
use super::{Keys, Workspace};
use crate::debug::client;
use crate::debug::debuggers::{self, Debugger};
use crate::debug::start::Start;
use crate::frame::Viewport;
use crate::toml::{self, Problem, Table, Value};
use crate::ui::{Event, Modifiers, MouseAction, Platform};
use crate::view::TextView;

impl Described for Debugger {
    const FOLDER: &'static str = "debuggers";

    fn read(_id: &str, text: &str) -> Result<(Option<Self>, Vec<Problem>), toml::Error> {
        let (debugger, problems) = debuggers::read(text)?;
        // One without a command starts nothing.
        let can_start = !debugger.commands.is_empty();
        Ok((can_start.then_some(debugger), problems))
    }
}

/// The most files whose breakpoints are kept, the last ones set.
const MOST: usize = 200;

/// The breakpoint of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Point {
    /// The line, counted from zero.
    line: usize,
    /// Its bytes from the first one that is no blank on, with the ending. So it
    /// goes down with the code when somebody presses Enter before that.
    place: Range<usize>,
}

/// The breakpoints of a file, in the order of their lines.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FilePoints {
    path: PathBuf,
    points: Vec<Point>,
    /// The version of the text that their places are of; `None` as long as no
    /// text of the file was there.
    version: Option<u64>,
}

impl FilePoints {
    fn of(path: PathBuf, lines: impl IntoIterator<Item = usize>) -> Self {
        let mut lines: Vec<usize> = lines.into_iter().collect();
        lines.sort_unstable();
        lines.dedup();
        let point = |line: usize| Point { line, place: 0..0 };
        Self {
            path,
            points: lines.into_iter().map(point).collect(),
            version: None,
        }
    }

    /// Has them go along with the text of `view`; returns whether a line has
    /// another number or is gone.
    fn follow(&mut self, view: &TextView) -> bool {
        let version = view.text_version();
        if self.version == Some(version) {
            return false;
        }
        let line_now = |point: &Point| {
            let since = self.version;
            let place = since.and_then(|since| view.range_since(&point.place, since));
            let line = match place {
                Some(place) if place.is_empty() => return None,
                Some(place) => view.text.byte_to_line(place.start),
                // The text is another one, so its number has to do.
                None => point.line,
            };
            (line < view.text.len_lines()).then_some(line)
        };
        let mut lines: Vec<usize> = self.points.iter().filter_map(line_now).collect();
        lines.dedup();
        let before = std::mem::take(&mut self.points);
        self.points = lines.into_iter().map(|line| point_at(view, line)).collect();
        self.version = Some(version);
        let numbers = |points: &[Point]| points.iter().map(|point| point.line).collect::<Vec<_>>();
        numbers(&before) != numbers(&self.points)
    }
}

/// A line that goes along with its text while somebody edits it, as the one at which a
/// program stands.
#[derive(Clone, Debug)]
pub(super) struct Followed(FilePoints);

impl Followed {
    /// The line `line`, counted from zero, in the text that the first look finds.
    pub(super) fn new(line: usize) -> Self {
        Self(FilePoints::of(PathBuf::new(), [line]))
    }

    /// Which line it is in the text of `view`; `None` when it is gone.
    pub(super) fn follow(&mut self, view: &TextView) -> Option<usize> {
        self.0.follow(view);
        self.0.points.first().map(|point| point.line)
    }
}

/// The breakpoint of `line` in the text of `view`.
fn point_at(view: &TextView, line: usize) -> Point {
    let text = &view.text;
    let end = if line + 1 < text.len_lines() {
        text.line_to_byte(line + 1)
    } else {
        text.len_bytes()
    };
    let mut start = text.line_to_byte(line);
    for chunk in text.chunks(start..end) {
        let blanks = chunk.len() - chunk.trim_start_matches([' ', '\t']).len();
        start += blanks;
        if blanks < chunk.len() {
            break;
        }
    }
    Point {
        line,
        place: start..end,
    }
}

/// The breakpoints of all files.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Breakpoints {
    /// The file that got one last comes first.
    files: Vec<FilePoints>,
    /// Grows whenever the user sets one or takes one away.
    revision: u64,
}

impl Breakpoints {
    /// How often the user changed them.
    pub(super) const fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether there is none.
    pub(super) const fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The lines of the file at `path` that have one, counted from zero.
    pub(super) fn lines(&self, path: &Path) -> Vec<usize> {
        let mut files = self.files.iter();
        let file = files.find(|file| file.path == path);
        let points = file.into_iter().flat_map(|file| &file.points);
        points.map(|point| point.line).collect()
    }

    /// All of them as a debugger counts the lines, from one.
    pub(super) fn all(&self) -> Vec<client::FilePoints> {
        let of = |file: &FilePoints| client::FilePoints {
            path: file.path.clone(),
            lines: file.points.iter().map(|point| point.line + 1).collect(),
        };
        self.files.iter().map(of).collect()
    }

    /// Sets the breakpoint on `line` of the text of `document` or takes it
    /// away; returns whether it did. A line without anything has none, and
    /// neither has a text without a file.
    fn toggle(&mut self, document: &Document, line: usize) -> bool {
        let view = &document.view;
        let Some(path) = view.path.as_ref().filter(|_| document.is_text()) else {
            return false;
        };
        let place = self.files.iter().position(|file| file.path == *path);
        let mut file = match place {
            Some(place) => self.files.remove(place),
            None => FilePoints::of(path.clone(), []),
        };
        file.follow(view);
        let known = file.points.iter().position(|point| point.line == line);
        let can_have = is_worth(view, line);
        match known {
            Some(known) => {
                file.points.remove(known);
            }
            None if can_have => {
                let next = file.points.partition_point(|point| point.line < line);
                file.points.insert(next, point_at(view, line));
            }
            None => {}
        }
        if !file.points.is_empty() {
            self.files.insert(0, file);
            self.files.truncate(MOST);
        }
        let has_changed = known.is_some() || can_have;
        self.revision += u64::from(has_changed);
        has_changed
    }

    /// The entry at `from` lies at `to` now, and so do the files in it.
    pub(super) fn moved(&mut self, from: &Path, to: &Path) {
        // A rename can end with the name that was there.
        if from == to {
            return;
        }
        // What lay there before is another entry.
        self.forget(to);
        for file in &mut self.files {
            if let Some(path) = moved_path(&file.path, from, to) {
                file.path = path;
            }
        }
    }

    /// The entry at `path` is gone, and so are the breakpoints in it.
    pub(super) fn forget(&mut self, path: &Path) {
        self.files.retain(|file| !file.path.starts_with(path));
    }

    /// What the session keeps.
    pub(super) fn tables(&self) -> Vec<Value> {
        let number = |point: &Point| i64::try_from(point.line + 1).unwrap_or(i64::MAX);
        let table = |file: &FilePoints| {
            let lines = file
                .points
                .iter()
                .map(|point| Value::Integer(number(point)));
            Value::Table(vec![
                ("path".to_owned(), path_value(&file.path)),
                ("lines".to_owned(), Value::Array(lines.collect())),
            ])
        };
        self.files.iter().map(table).collect()
    }

    /// Those that the session kept.
    pub(super) fn of_tables<'a>(tables: impl Iterator<Item = &'a Table>) -> Self {
        let file = |table: &Table| {
            let lines = toml::get(table, "lines")?.as_array()?;
            let lines = lines
                .iter()
                .filter_map(|line| count_of(Some(line))?.checked_sub(1));
            let file = FilePoints::of(path_of(toml::get(table, "path"))?, lines);
            (!file.points.is_empty()).then_some(file)
        };
        Self {
            files: tables.filter_map(file).take(MOST).collect(),
            revision: 0,
        }
    }
}

/// Whether there is anything on `line` of `view` at which a program can stop.
fn is_worth(view: &TextView, line: usize) -> bool {
    let text = &view.text;
    line < text.len_lines() && {
        let place = point_at(view, line).place;
        let mut chunks = text.chunks(place);
        chunks.any(|chunk| !chunk.trim().is_empty())
    }
}

impl Editor {
    /// Whether some debugger knows programs in `language`.
    pub(super) fn has_debugger(&self, language: &str) -> bool {
        let mut known = self.settings.debuggers().iter();
        known.any(|debugger| debugger.languages.iter().any(|own| own == language))
    }

    /// Whether some debugger can stop what `start` starts.
    pub(super) fn can_debug(&self, start: &Start) -> bool {
        let mut known = self.settings.debuggers().iter();
        known.any(|debugger| debugger.can_start(start))
    }

    /// Has the breakpoints go along with the texts that are there; returns
    /// whether a line has another number or is gone.
    pub(super) fn follow_breakpoints(&mut self) -> bool {
        if self.breakpoints.files.is_empty() {
            return false;
        }
        let mut has_changed = false;
        let documents: Vec<_> = self.documents().collect();
        for document in documents {
            let document = document.borrow();
            if !document.is_text() {
                continue;
            }
            let mut files = self.breakpoints.files.iter_mut();
            let file = files.find(|file| Some(&file.path) == document.view.path.as_ref());
            has_changed |= file.is_some_and(|file| file.follow(&document.view));
        }
        self.breakpoints
            .files
            .retain(|file| !file.points.is_empty());
        if has_changed {
            self.session_changed();
        }
        has_changed
    }
}

impl Workspace {
    /// Whether the lines of the active text can have breakpoints: there is a
    /// debugger for its language, and it has a file.
    pub(super) fn takes_breakpoints(&self) -> bool {
        self.takes_breakpoints_on(self.tabs.side())
    }

    /// The same for the text on `side`.
    fn takes_breakpoints_on(&self, side: Side) -> bool {
        self.text_on(side).is_some_and(|tab| {
            let document = tab.doc();
            let language = document.view.language().id();
            document.view.path.is_some() && self.editor.borrow().has_debugger(language)
        })
    }

    /// The line of the text on `island` whose number is at the point `(x, y)` of
    /// the window, where a press sets a breakpoint; `None` where none can be.
    pub(super) fn numbered_at(&self, island: &Island, (x, y): (f32, f32)) -> Option<usize> {
        let (area, text) = self.text_area_on(island)?;
        let (x, y) = (x - area.x, y - area.y);
        let is_inside = (0.0..text.area().height).contains(&y);
        if !is_inside || x < 0.0 || !self.takes_breakpoints_on(island.side) {
            return None;
        }
        // The bar beside it is something else.
        if self.change_at(island, (x + area.x, y + area.y)).is_some() {
            return None;
        }
        let tab = self.tab_on(island.side)?;
        let mut document = tab.doc_mut();
        let view = document.view_of(tab.id);
        let line = view.numbered_at((x, y), &text)?;
        // One that is there can be taken away also where the line is empty by
        // now.
        let has_one = || {
            let path = view.path.as_deref();
            let editor = self.editor.borrow();
            path.is_some_and(|path| editor.breakpoints.lines(path).contains(&line))
        };
        (is_worth(view, line) || has_one()).then_some(line)
    }

    /// Sets the breakpoint on `line` of the active text, or on that of its
    /// cursor, or takes it away.
    pub(super) fn toggle_breakpoint(
        &self,
        line: Option<usize>,
        platform: &mut dyn Platform,
    ) -> bool {
        if !self.takes_breakpoints() {
            return false;
        }
        let Some(tab) = self.tabs.active() else {
            return false;
        };
        let cursor = {
            let mut document = tab.doc_mut();
            let view = document.view_of(tab.id);
            view.text.byte_to_line(view.cursor)
        };
        let document = tab.doc();
        let mut editor = self.editor.borrow_mut();
        let has_changed = editor.breakpoints.toggle(&document, line.unwrap_or(cursor));
        drop(editor);
        if has_changed {
            self.tell_of_breakpoints(platform);
        }
        has_changed
    }

    /// Takes away the breakpoints of all files; returns whether there were any.
    pub(super) fn remove_breakpoints(&self, platform: &mut dyn Platform) -> bool {
        let had_any = {
            let breakpoints = &mut self.editor.borrow_mut().breakpoints;
            let had_any = !breakpoints.files.is_empty();
            breakpoints.files.clear();
            breakpoints.revision += u64::from(had_any);
            had_any
        };
        if had_any {
            self.tell_of_breakpoints(platform);
        }
        had_any
    }

    /// The breakpoints changed: they count in every window, and the session
    /// keeps them.
    fn tell_of_breakpoints(&self, platform: &mut dyn Platform) {
        let mut editor = self.editor.borrow_mut();
        editor.session_changed();
        for window in editor.other_windows(self.id) {
            platform.post_to_window(window, Event::TextsChanged);
        }
    }

    /// The mouse, whose button went down on a number at the point `from`, goes
    /// on to other lines and is at the point `to`: it selects from there.
    pub(super) fn drag_from_number(&self, from: (f32, f32), to: (f32, f32), viewport: &Viewport) {
        let area = self.text_area(viewport).zip(self.tabs.active());
        if let Some(((area, text), tab)) = area {
            let [from, to] = [from, to].map(|(x, y)| (x - area.x, y - area.y));
            let mut document = tab.doc_mut();
            document.view_of(tab.id).drag_from_number(from, to, &text);
        }
    }

    /// Add a Debugger: a new file that describes one, with everything that it
    /// can say, as a tab. Returns whether the window changed.
    pub(super) fn add_debugger(&mut self, platform: &mut dyn Platform) -> bool {
        let folder = self.editor.borrow().settings.debuggers_folder();
        let text = debuggers::new_file(self.language);
        self.add_own_file(folder, "my-debugger", &text, platform)
    }

    /// The main button goes down on the number of a line that can have a
    /// breakpoint. It is set with the release, because a drag selects lines as
    /// everywhere else.
    pub(super) fn press_number(&mut self, event: &Event, viewport: &Viewport) -> Option<bool> {
        let Event::Mouse {
            action: MouseAction::Press { .. },
            x,
            y,
            modifiers,
        } = *event
        else {
            return None;
        };
        if modifiers != Modifiers::default() {
            return None;
        }
        let line = self.numbered_at(&self.active_island(viewport), (x, y))?;
        self.keys = Keys::Text;
        self.pointer.held = Some(Held::Number { line, at: (x, y) });
        Some(true)
    }
}

#[cfg(test)]
mod tests;
