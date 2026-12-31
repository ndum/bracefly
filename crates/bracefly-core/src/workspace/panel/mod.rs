//! The folder search: a panel below the text, right of the file tree, with the
//! field of the query, whose toggles are those of the search in the file but In
//! Selection, the field of the file patterns, a line that says what was found,
//! and the list of the results, grouped by file. A second row replaces what was
//! found, in [`replace`].
//!
//! The search itself runs on threads of its own in [`crate::folder_search`].
//! It starts 300 ms after the last key in a field, at once after Enter, a
//! toggle or Ctrl+Shift+F, and a new one stops the one before. Its results
//! arrive in portions as events; until the first of them, at most a tenth of
//! a second, the list keeps the results of the search before, so that it
//! does not flicker while the user types.
//!
//! Enter and a click open a result: the file as a tab, the match selected,
//! and the search in the file takes over the query, so that F3 goes on from
//! there. Ctrl+Alt+Down and Up go through the results from anywhere, also
//! after Escape or the cross closed the panel. How the panel looks is in
//! [`draw`], the rows of the list are in [`results`].

mod draw;
mod excluded;
mod replace;
mod results;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::fields::{self, Edited, FieldPlaces, OPTIONS, TextPlaces, contains};
use super::input::Input;
use super::overlay::row_height;
use super::quick_open::below;
use super::replacings::Action;
use super::search::{Options, Seed, compile, edits_text, escape};
use super::searches::{Kind, Source, is_recall_key};
use super::unread::Wanted;
use super::{Keys, Workspace};
use crate::folder_search::{self, Patterns, Portion, Query, Run};
use crate::frame::{Rect, Viewport};
use crate::regex;
use crate::ui::{Command, Event, Key, MouseAction, Platform};
use crate::workspace::lower::Lower;
use replace::Note;
use results::{Results, Row};

/// How long after the last key the search starts.
const PAUSE: Duration = Duration::from_millis(300);

/// The field that has the keys while the panel has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    /// The query.
    #[default]
    Query,
    /// The replacement, while its row is open.
    Replacement,
    /// The file patterns.
    Patterns,
}

/// What the field `focus` remembers.
const fn panel_kind(focus: Focus) -> Kind {
    match focus {
        Focus::Query => Kind::Query,
        Focus::Replacement => Kind::Replacement,
        Focus::Patterns => Kind::Patterns,
    }
}

/// A search as it was asked for.
#[derive(Debug)]
struct Asked {
    /// The query as it stood in its field.
    text: String,
    options: Options,
    /// The file patterns as they stood in their field.
    patterns: String,
    run: Arc<Run>,
}

impl Asked {
    /// Whether `other` asks for the same.
    fn is_like(&self, other: &Self) -> bool {
        self.text == other.text && self.options == other.options && self.patterns == other.patterns
    }
}

/// What is being done in the files of a folder in the background and, with
/// many files, how much of them is done in hundredths.
type Progress = Option<(Action, Option<u8>)>;

/// A search whose results still arrive; dropping it stops its threads.
#[derive(Debug)]
struct Running {
    asked: Rc<Asked>,
    /// Whether the list shows its results already.
    begun: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.asked.run.stop();
    }
}

/// The folder search of a window.
#[derive(Debug, Default)]
pub(super) struct Panel {
    /// Whether the row of Replace is open.
    pub(super) replacing: bool,
    focus: Focus,
    query: Input,
    replacement: Input,
    patterns: Input,
    options: Options,
    /// Preserve Case: the replacement follows the case of what it replaces.
    preserve_case: bool,
    /// When the search starts, after typing.
    due: Option<Instant>,
    /// The number of the last search.
    number: u64,
    running: Option<Running>,
    /// Why the query is not a valid pattern.
    error: Option<regex::Error>,
    /// What came of the last replacing, until the next search or change of a
    /// field.
    note: Option<Note>,
    /// What is being done in the files of a folder, as the line below the
    /// fields says it.
    progress: Progress,
    results: Results,
    /// How many rows the list showed last.
    rows: usize,
}

impl Panel {
    /// Whether its search found something.
    pub(super) const fn has_results(&self) -> bool {
        self.results.matches > 0
    }

    /// Notes what is being done in the files of a folder. Returns whether the
    /// panel says something else then.
    pub(super) fn follow_progress(&mut self, progress: Progress) -> bool {
        std::mem::replace(&mut self.progress, progress) != progress
    }

    /// The options of its search.
    pub(super) const fn options(&self) -> Options {
        self.options
    }

    /// Whether a replacement follows the case of what it replaces.
    pub(super) const fn preserves_case(&self) -> bool {
        self.preserve_case
    }

    /// Whether the panel says how much of the files is done.
    pub(super) const fn has_percent(&self) -> bool {
        matches!(self.progress, Some((_, Some(_))))
    }

    /// Which field has the keys.
    pub(super) const fn kind_with_keys(&self) -> Kind {
        panel_kind(self.focus)
    }

    /// The field that has the keys.
    pub(super) const fn field_mut(&mut self) -> &mut Input {
        match self.focus {
            Focus::Query => &mut self.query,
            Focus::Replacement => &mut self.replacement,
            Focus::Patterns => &mut self.patterns,
        }
    }

    /// Gives the keys to the next field or, with `back`, to the one before.
    const fn next_field(&mut self, back: bool) {
        self.focus = match (self.focus, back) {
            (Focus::Query, false) | (Focus::Patterns, true) if self.replacing => Focus::Replacement,
            (Focus::Query, _) | (Focus::Replacement, false) => Focus::Patterns,
            (Focus::Patterns, _) | (Focus::Replacement, true) => Focus::Query,
        };
    }

    /// Whether the search that the fields ask for has found nothing and is
    /// over, or cannot run. After a replacing that is no failure.
    const fn failed(&self) -> bool {
        self.error.is_some()
            || self.note.is_none()
                && self.running.is_none()
                && self.due.is_none()
                && !self.query.is_empty()
                && self.results.asked.is_some()
                && self.results.matches == 0
    }
}

impl Workspace {
    /// Hands `event` to the folder search: its commands always, the mouse
    /// over its panel, and the keys while the panel has them; `None` when
    /// the event goes on as usual, otherwise whether anything changed.
    pub(super) fn panel_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match event {
            Event::Command(Command::FindInFolder) => {
                return Some(self.open_panel(false, platform));
            }
            Event::Command(Command::ReplaceInFolder) => {
                return Some(self.open_panel(true, platform));
            }
            Event::Command(Command::NextResult) => {
                return Some(self.step_result(true, viewport, platform));
            }
            Event::Command(Command::PreviousResult) => {
                return Some(self.step_result(false, viewport, platform));
            }
            _ => {}
        }
        // The keys are for its fields also in a window without room for them,
        // and not for the file.
        if self.is_in(Lower::Search) && !event.has_point() {
            return self.panel_keys_event(event, viewport, platform);
        }
        let places = self.panel_places(viewport)?;
        let left = self.beside_tree(viewport);
        let over = |x: f32, y: f32| x >= left && y >= places.top;
        match event {
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } if over(*x, *y) => {
                Some(self.click_panel(*x - left, *y - places.top, viewport, platform))
            }
            Event::Mouse { .. } => None,
            Event::Scroll { wheel, x, y } if over(*x, *y) => {
                let rows = wheel.rows(places.rows, row_height(viewport));
                Some(self.panel.results.scroll(rows, places.rows))
            }
            _ => None,
        }
    }

    /// An event while the panel has the keys: typing and the keys of a text
    /// field edit the field, Tab goes to the next one, Up, Down and the Page
    /// keys choose a result, Enter opens it or, in the field of the
    /// replacement, replaces it, or starts the search that waits for the end
    /// of the typing, and Escape closes the panel. The commands that change
    /// the text wait, and those of the window run as usual.
    fn panel_keys_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let focus = self.panel.focus;
        match event {
            Event::Command(command) => {
                if let Some(changed) = self.panel_command(*command, viewport, platform) {
                    return Some(changed);
                }
            }
            Event::Key {
                key: Key::Escape, ..
            } => return Some(self.hide_lower()),
            Event::Key {
                key: Key::Tab,
                modifiers,
            } => {
                self.panel.next_field(modifiers.shift);
                return Some(true);
            }
            Event::Key {
                key: Key::Enter,
                modifiers,
            } if focus == Focus::Patterns || !(modifiers.control && modifiers.shift) => {
                if focus == Focus::Replacement {
                    // With Shift it does nothing, as in the search bar.
                    let replaces = !modifiers.shift;
                    return Some(
                        replaces
                            && self.replace_in_panel(Command::ReplaceMatch, viewport, platform),
                    );
                }
                self.remember_open_panel();
                if self.panel.due.is_some() {
                    return Some(self.start_search(platform));
                }
                return Some(self.open_chosen_result(viewport, platform));
            }
            Event::Key { key, modifiers } if is_recall_key(*key, *modifiers) => {
                return Some(self.recall_in_panel(panel_kind(focus)));
            }
            _ => {}
        }
        match fields::edit(self.panel.field_mut(), event, platform) {
            Some(Edited::Text) => {
                self.panel.note = None;
                // What was found does not depend on the replacement. A search
                // for something else stops at once.
                if focus != Focus::Replacement {
                    self.panel.running = None;
                    self.panel.due = Some(Instant::now() + PAUSE);
                }
                Some(true)
            }
            Some(Edited::Caret) => Some(true),
            Some(Edited::Nothing) => Some(false),
            None => match event {
                Event::Key { key, .. } => Some(self.choose_result(*key, viewport)),
                Event::Command(command) if edits_text(*command) => Some(false),
                _ => None,
            },
        }
    }

    /// A command while the panel has the keys; `None` when it is not the
    /// panel's.
    fn panel_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let replacing = self.panel.replacing;
        let options = &mut self.panel.options;
        match command {
            Command::ToggleMatchCase => options.case = !options.case,
            Command::ToggleWholeWords => options.words = !options.words,
            Command::ToggleRegex => options.regex = !options.regex,
            Command::ShrinkSelection if platform.has_keys_of_macos() => {
                return Some(self.recall_in_panel(panel_kind(self.panel.focus)));
            }
            // The Page keys of macOS come as commands of the text.
            Command::ScrollPageUp => return Some(self.choose_result(Key::PageUp, viewport)),
            Command::ScrollPageDown => return Some(self.choose_result(Key::PageDown, viewport)),
            // The row of Replace, and Undo of what it did.
            Command::ReplaceMatch | Command::ReplaceAll | Command::ExcludeMatch if replacing => {
                return Some(self.replace_in_panel(command, viewport, platform));
            }
            Command::TogglePreserveCase | Command::InSelectionOrPreserveCase if replacing => {
                self.panel.preserve_case = !self.panel.preserve_case;
                return Some(true);
            }
            Command::Undo | Command::Redo => {
                let undo = command == Command::Undo;
                return self.undo_in_panel(undo, platform).then_some(true);
            }
            // The panel has none of these.
            Command::ToggleInSelection
            | Command::InSelectionOrPreserveCase
            | Command::TogglePreserveCase
            | Command::ReplaceMatch
            | Command::ReplaceAll
            | Command::ExcludeMatch
            | Command::ScrollToStart
            | Command::ScrollToEnd => return Some(false),
            _ => return None,
        }
        Some(self.start_search(platform))
    }

    /// Find in Folder (Ctrl+Shift+F, ⇧ ⌘ F) and, with `replacing`, Replace in
    /// Folder (Ctrl+Shift+R, ⇧ ⌘ R): opens the panel, or brings the keys back
    /// into its query, and searches; Find closes the row of Replace. A
    /// selection in the text becomes the query, or, when it is a match of the
    /// search in the file, that search's query; without one the last query
    /// stays, selected. A panel without a query takes over the options and the
    /// replacement of the search in the file, and its query unless there is a
    /// selection. From a folder of the tree the search stays in that folder.
    fn open_panel(&mut self, replacing: bool, platform: &mut dyn Platform) -> bool {
        self.bring_back_search();
        let seed = match self.keys {
            Keys::Text => self.search_seed(),
            Keys::Tree | Keys::Changes | Keys::Lower => None,
        };
        let (text, options) = self.search.query();
        let takes_over = self.panel.query.is_empty() && !text.is_empty();
        if takes_over {
            self.panel.options = options;
            let (replacement, preserve_case) = self.search.replacement();
            self.panel.preserve_case = preserve_case;
            if self.panel.replacement.is_empty() {
                self.panel.replacement.set(&replacement);
            }
        }
        match seed.or_else(|| takes_over.then_some(Seed::Search)) {
            Some(Seed::Search) => {
                self.panel.query.set(&text);
                self.panel.options = options;
            }
            Some(Seed::Text(text)) if self.panel.options.regex => {
                self.panel.query.set(&escape(&text));
            }
            Some(Seed::Text(text)) => self.panel.query.set(&text),
            None => self.panel.query.select_all(),
        }
        if self.keys == Keys::Tree
            && let Some(folder) = self.chosen_folder()
        {
            self.stay_in(&folder);
        }
        // Tab brings the replacement ready to be typed anew.
        self.panel.replacement.select_all();
        self.panel.replacing = replacing;
        self.show_lower(Lower::Search);
        self.panel.focus = Focus::Query;
        self.enter_lower();
        self.start_search(platform);
        true
    }

    /// The path of the folder chosen in the tree from the window's folder,
    /// with `/` between the folders and empty for that folder itself;
    /// `None` when a file is chosen.
    fn chosen_folder(&self) -> Option<String> {
        let tree = self.tree.as_ref()?;
        let row = tree.rows.get(tree.chosen).filter(|row| row.folder)?;
        Some(super::quick_open::relative(&row.path, &tree.root).unwrap_or_default())
    }

    /// Writes the folder at `path` into the file patterns, in the place of
    /// any folder there; the window's own folder needs no entry.
    fn stay_in(&mut self, path: &str) {
        let field = self.panel.patterns.text();
        let mut entries = Patterns::without_places(&field);
        if !path.is_empty() {
            let place = Patterns::place(path);
            entries = if entries.is_empty() {
                place
            } else {
                format!("{place}, {entries}")
            };
        }
        if entries != field {
            self.panel.patterns.set(&entries);
        }
    }

    /// The panel closes, which stops a running search; the results stay for
    /// Next Result.
    pub(in crate::workspace) fn leave_panel(&mut self) {
        self.remember_open_panel();
        self.jumps.search_ended();
        self.panel.due = None;
        self.panel.running = None;
    }

    /// The folder went out of the window: the panel begins anew, and what the
    /// last search still tells is for nobody.
    pub(in crate::workspace) fn forget_folder_search(&mut self) {
        self.panel = Panel {
            number: self.panel.number + 1,
            ..Panel::default()
        };
    }

    /// Starts the search that the fields ask for, in the place of a running
    /// one. Returns true: the panel shows it.
    fn start_search(&mut self, platform: &mut dyn Platform) -> bool {
        let root = self.folder().map(Path::to_path_buf);
        let panel = &mut self.panel;
        panel.due = None;
        panel.error = None;
        panel.note = None;
        // The search before stops here.
        panel.running = None;
        panel.number += 1;
        let text = panel.query.text();
        let (false, Some(root)) = (text.is_empty(), root) else {
            panel.results = Results::default();
            return true;
        };
        let regex = match compile(&text, panel.options) {
            Ok(regex) => regex,
            Err(error) => {
                panel.error = Some(error);
                panel.results = Results::default();
                return true;
            }
        };
        let patterns = panel.patterns.text();
        let run = Run::new(Query {
            unsaved: self.editor.borrow().unsaved_below(&root),
            root,
            followed: self.followed.clone(),
            regex,
            patterns: Patterns::parse(&patterns),
            include_ignored: self.gathered.include_ignored,
        });
        for _ in 0..folder_search::workers() {
            let run = Arc::clone(&run);
            platform.run_in_background(Box::new(move || {
                run.work();
                None
            }));
        }
        Self::read_results(&run, panel.number, platform);
        panel.running = Some(Running {
            asked: Rc::new(Asked {
                text,
                options: panel.options,
                patterns,
                run,
            }),
            begun: false,
        });
        true
    }

    /// Waits in the background for the next results of `run`, the search
    /// `number`.
    fn read_results(run: &Arc<Run>, number: u64, platform: &mut dyn Platform) {
        let run = Arc::clone(run);
        platform.run_in_background(Box::new(move || {
            Some(Event::Found {
                number,
                portion: run.next(),
            })
        }));
    }

    /// Results of the search `number`: listed when it is the one that runs,
    /// and the next ones are waited for. Returns whether the window changed.
    pub(super) fn found(
        &mut self,
        number: u64,
        portion: &Portion,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let shown = self.panel_places(viewport).map_or(0, |places| places.rows);
        let panel = &mut self.panel;
        let Some(running) = panel.running.as_mut().filter(|_| panel.number == number) else {
            return false;
        };
        if !running.begun {
            running.begun = true;
            panel.results = Results::new(Rc::clone(&running.asked), &panel.results);
        }
        panel.results.add(portion, shown);
        if portion.ended {
            panel.running = None;
        } else {
            Self::read_results(&running.asked.run, number, platform);
        }
        true
    }

    /// Starts the search once the typing has paused; otherwise returns how
    /// long until then, for the platform's wake. The first value tells
    /// whether it started.
    pub(super) fn schedule_panel(
        &mut self,
        platform: &mut dyn Platform,
    ) -> (bool, Option<Duration>) {
        let Some(due) = self.panel.due else {
            return (false, None);
        };
        let wait = due.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return (self.start_search(platform), None);
        }
        (false, Some(wait))
    }

    /// Searches again when the panel is open and what it searches changed, as
    /// when the ignored files were taken in or left out.
    pub(super) fn search_folder_again(&mut self, platform: &mut dyn Platform) {
        if self.shows(Lower::Search) && !self.panel.query.is_empty() {
            self.start_search(platform);
        }
    }

    /// The folder of the window has another path, at which what was found
    /// does not lie.
    pub(super) fn search_moved_folder(&mut self) {
        self.panel.running = None;
        self.panel.results = Results::default();
        self.search_folder_soon();
    }

    /// Searches the folder that opened in the window when the panel is open
    /// with a query.
    pub(super) fn search_folder_soon(&mut self) {
        if self.shows(Lower::Search) && !self.panel.query.is_empty() {
            self.panel.due = Some(Instant::now());
        }
    }

    /// Moves the choice in the list with Up, Down or a Page key; returns
    /// whether it moved.
    fn choose_result(&mut self, key: Key, viewport: &Viewport) -> bool {
        let shown = self.panel_places(viewport).map_or(0, |places| places.rows);
        // The heading at the top stays, so a page is two rows less.
        let page = shown.saturating_sub(2).max(1);
        let (forward, by) = match key {
            Key::Up => (false, 1),
            Key::Down => (true, 1),
            Key::PageUp => (false, page),
            Key::PageDown => (true, page),
            _ => return false,
        };
        let results = &mut self.panel.results;
        match results.neighbour(forward, by) {
            Some(row) => {
                results.choose(row, shown);
                true
            }
            None => false,
        }
    }

    /// Next Result and Previous Result (Ctrl+Alt+Down and Up, ⌥ ⌘ ↓ and ↑):
    /// opens the chosen result, or when it was opened already the one after or
    /// before it. At the ends of the list nothing happens.
    fn step_result(
        &mut self,
        forward: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let shown = self.panel_places(viewport).map_or(0, |places| places.rows);
        let results = &mut self.panel.results;
        if results.opened {
            let Some(row) = results.neighbour(forward, 1) else {
                return false;
            };
            results.choose(row, shown);
        }
        self.open_chosen_result(viewport, platform)
    }

    /// Opens the chosen result: its file as a tab with the match selected.
    /// The search in the file takes over the query.
    fn open_chosen_result(&mut self, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        // The results of the search before are not what the user waits for.
        if self
            .panel
            .running
            .as_ref()
            .is_some_and(|running| !running.begun)
        {
            return false;
        }
        let shown = self.panel_places(viewport).map_or(0, |places| places.rows);
        let results = &mut self.panel.results;
        let (Some(asked), Some(row)) = (results.asked.clone(), results.chosen) else {
            return false;
        };
        let Some((file, line)) = results.line(row) else {
            return false;
        };
        let (path, line) = (below(&asked.run.query().root, &file.path), line.clone());
        // Also when its file is gone, so that Next Result gets past it.
        results.open(shown);
        // The search that found it was of use.
        self.remember_folder_search(&asked.text, &asked.patterns, asked.options, None);
        if self.open_path(&path, platform) {
            // The row of Replace of the search in the file goes on with what
            // the one of the panel shows.
            let panel = &self.panel;
            let replacement = (self.shows(Lower::Search) && panel.replacing)
                .then(|| (panel.replacement.text(), panel.preserve_case));
            self.take_over_search(&asked.text, asked.options, replacement);
            // A step of the search, also when the text comes later.
            self.jumps.by_search();
            self.show_wanted(Wanted::Result(Arc::clone(&asked.run), line), viewport);
        }
        true
    }

    /// Brings the chosen line back into sight when the list shows another
    /// number of rows than before: the window, the fields or the row of
    /// Replace changed. So no key replaces a line that nobody sees.
    pub(super) fn follow_rows(&mut self, viewport: &Viewport) {
        let rows = self.panel_places(viewport).map_or(0, |places| places.rows);
        if rows != self.panel.rows {
            self.panel.rows = rows;
            self.panel.results.scroll(0.0, rows);
            self.panel.results.reveal(rows);
        }
    }

    /// Remembers a folder search as used now, with the replacement and Preserve
    /// Case while the row of Replace is open.
    fn remember_folder_search(
        &self,
        query: &str,
        patterns: &str,
        options: Options,
        replacement: Option<(&str, bool)>,
    ) {
        if query.is_empty() {
            return;
        }
        let mut texts = vec![(Kind::Query, query), (Kind::Patterns, patterns)];
        texts.extend(replacement.map(|(text, _)| (Kind::Replacement, text)));
        self.remember_searches(&texts, options, replacement.map(|(_, preserve)| preserve));
    }

    /// Remembers what the fields of the panel hold while it is open.
    pub(super) fn remember_open_panel(&self) {
        let panel = &self.panel;
        if self.shows(Lower::Search) {
            let (query, patterns) = (panel.query.text(), panel.patterns.text());
            let replacement = panel.replacement.text();
            let replacement = panel
                .replacing
                .then_some((replacement.as_str(), panel.preserve_case));
            self.remember_folder_search(&query, &patterns, panel.options, replacement);
        }
    }

    /// Opens the list of what the panel's field for `kind` had before.
    fn recall_in_panel(&mut self, kind: Kind) -> bool {
        self.open_recall(Source {
            kind,
            in_panel: true,
        })
    }

    /// The text of the panel's field for `kind`.
    pub(super) fn panel_text(&self, kind: Kind) -> String {
        match kind {
            Kind::Query => self.panel.query.text(),
            Kind::Replacement => self.panel.replacement.text(),
            Kind::Patterns => self.panel.patterns.text(),
        }
    }

    /// The panel's field for `kind` and the corner of the panel, from which its
    /// places count; `None` while the panel or the row of the field is closed.
    fn field_of(&self, kind: Kind, viewport: &Viewport) -> Option<(FieldPlaces, (f32, f32))> {
        let places = self.panel_places(viewport)?;
        let field = match kind {
            Kind::Query => places.query,
            Kind::Replacement => places.replace?.field,
            Kind::Patterns => places.patterns,
        };
        Some((field, (self.beside_tree(viewport), places.top)))
    }

    /// The box and the button of that field in the window.
    pub(super) fn panel_field(&self, kind: Kind, viewport: &Viewport) -> Option<(Rect, Rect)> {
        let (field, (left, top)) = self.field_of(kind, viewport)?;
        Some(field.in_window(left, top))
    }

    /// Where its text lies in the window.
    pub(super) fn place_in_panel(&self, kind: Kind, viewport: &Viewport) -> Option<TextPlaces> {
        let (field, corner) = self.field_of(kind, viewport)?;
        Some(field.text.moved(corner))
    }

    /// Puts the remembered `text` into the panel's field for `kind`, gives
    /// it the keys and searches, unless it is the replacement.
    pub(super) fn take_in_panel(&mut self, kind: Kind, text: &str, platform: &mut dyn Platform) {
        self.panel.focus = match kind {
            Kind::Query => Focus::Query,
            Kind::Replacement => Focus::Replacement,
            Kind::Patterns => Focus::Patterns,
        };
        self.panel.field_mut().set(text);
        self.panel.note = None;
        if kind != Kind::Replacement {
            self.start_search(platform);
        }
    }

    /// Opens the file `path` of the last search, which has no line to go
    /// to; a folder, whose path ends in a slash, has nothing to open.
    fn open_searched_file(&mut self, path: &str, platform: &mut dyn Platform) {
        if let Some(asked) = &self.panel.results.asked
            && !path.ends_with('/')
        {
            let path = below(&asked.run.query().root, path);
            self.open_path(&path, platform);
        }
    }

    /// A press at `(x, y)` on the panel, from its top left corner: the cross
    /// closes it, a toggle switches its option, a button of the row of
    /// Replace does what it says, a field takes the keys, a line of the list
    /// opens its match, and a heading the first one of its file.
    fn click_panel(
        &mut self,
        x: f32,
        y: f32,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(places) = self.panel_places(viewport) else {
            return false;
        };
        self.enter_lower();
        if contains(&places.close, x, y) {
            return self.hide_lower();
        }
        let mut toggles = places.toggles.iter().flatten();
        if let Some(index) = toggles.position(|rect| contains(rect, x, y)) {
            let (command, _) = OPTIONS[index];
            return self
                .panel_command(command, viewport, platform)
                .unwrap_or(false);
        }
        if places.ignored.is_some_and(|rect| contains(&rect, x, y)) {
            return self.toggle_ignored(platform);
        }
        let row = places.replace.as_ref();
        if let Some(command) = row.and_then(|row| row.command_at(x, y)) {
            return self
                .panel_command(command, viewport, platform)
                .unwrap_or(false);
        }
        for (focus, field) in [
            Some((Focus::Query, &places.query)),
            row.map(|row| (Focus::Replacement, &row.field)),
            Some((Focus::Patterns, &places.patterns)),
        ]
        .into_iter()
        .flatten()
        {
            if contains(&field.field, x, y) {
                self.panel.focus = focus;
                if contains(&field.recall, x, y) {
                    return self.recall_in_panel(panel_kind(focus));
                }
                return true;
            }
        }
        let Some(shown) = places.row_at(y, viewport) else {
            return true;
        };
        let results = &mut self.panel.results;
        // The first row is the heading of its file, whatever row it hides.
        let index = results.first + shown;
        let row = results.row(index).map(|row| {
            if shown == 0 && places.rows > 1 {
                Results::heading(row)
            } else {
                row
            }
        });
        let target = match row {
            Some(Row::Line { .. }) => index,
            Some(Row::File(file)) => results.first_line_of(file),
            Some(Row::Skipped(skipped)) => {
                let path = results.skipped[skipped].path.clone();
                self.open_searched_file(&path, platform);
                return true;
            }
            Some(Row::NotSearched) | None => return true,
        };
        results.choose(target, places.rows);
        self.open_chosen_result(viewport, platform);
        true
    }
}
