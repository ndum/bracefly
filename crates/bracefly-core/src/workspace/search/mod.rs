//! The search in the file: a bar across the top of the text of a tab, above its
//! first line, as in IntelliJ, that moves the text down by its height. Its
//! field holds the query, of one line or several (Ctrl+Shift+Enter types a new
//! line); inside the field sit the toggles Match Case, Words, Regex and In
//! Selection with IntelliJ's keys, after it the counter "3/17", the arrows and,
//! at the right end, the cross that closes the bar.
//!
//! The search runs as the query is typed, from where the cursor stood, marks
//! every match up to 10,000 in IntelliJ's colour and selects the current one
//! with a box around it. Enter and F3 go to the next match, Shift with them to
//! the previous one, and at the last match the next press only says that the
//! end is reached; the press after it starts at the top. Escape closes the bar,
//! from its field or from the text, and leaves the match selected. A selection
//! becomes the query when the bar opens, unless it is a match already; without
//! one the last query stays, selected.
//!
//! The query and the options Match Case, Words and Regex belong to the
//! window and are shared by the bars of its tabs, as IntelliJ's find model;
//! each tab keeps whether its bar is open, where the search as you type
//! starts, the scope of In Selection and the matches found. F3 and Shift+F3
//! search with the window's query while the bar is closed, and open it only
//! to say that the end is reached.
//!
//! Replace (Ctrl+R, ⌘ R) opens a second row below the query with the field of
//! the replacement, the toggle Preserve Case and the buttons Replace, Replace
//! All and Exclude, in [`replace`]. What a tab keeps of its search is in
//! [`bar`], the steps and the search beside the window in [`hunt`], and how the
//! bar looks in [`draw`].

mod bar;
mod draw;
mod hunt;
mod replace;

use std::ops::Range;
use std::time::Duration;

use super::document::Tab;
use super::fields::{self, Edited, FieldPlaces, OPTIONS, TextPlaces, contains};
use super::input::Input;
use super::searches::{Kind, Searches, Source, is_recall_key};
use super::sides::Island;
use super::{Keys, Workspace};
use crate::folder_search::{self, Line};
use crate::frame::{Rect, Viewport};
use crate::regex::{self, Regex};
use crate::ui::{Command, Event, Key, MouseAction, Platform};
use crate::view::{Marks, TextView};
use bar::is_large;
use hunt::{Stand, Wish};

pub(super) use bar::{Bar, Focus, Look, Note};
pub(super) use hunt::Awaited;

/// The most characters of a selection that become the query, as in
/// IntelliJ.
const QUERY_LIMIT: usize = 10_000;
/// The options of the search that the bars of a window share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Options {
    /// Match Case.
    pub(super) case: bool,
    /// Words.
    pub(super) words: bool,
    /// Regex.
    pub(super) regex: bool,
}

/// What a window keeps of its search: the query, the replacement and the
/// options.
#[derive(Clone, Debug, Default)]
pub(super) struct Search {
    input: Input,
    replacement: Input,
    options: Options,
    /// Preserve Case: the replacement follows the case of what it replaces.
    preserve_case: bool,
    /// How many edits the two fields had, which tells whether something was
    /// typed since a replacing.
    edits: u64,
}

impl Search {
    /// Whether nothing was searched for yet.
    pub(super) const fn is_unused(&self) -> bool {
        self.input.is_empty()
    }

    /// The query with its options.
    pub(super) fn query(&self) -> (String, Options) {
        (self.input.text(), self.options)
    }

    /// The replacement, and whether Preserve Case is on.
    pub(super) fn replacement(&self) -> (String, bool) {
        (self.replacement.text(), self.preserve_case)
    }

    /// The field of the bar for `kind`.
    pub(super) const fn field_mut(&mut self, kind: Kind) -> &mut Input {
        match kind {
            Kind::Replacement => &mut self.replacement,
            Kind::Query | Kind::Patterns => &mut self.input,
        }
    }

    /// Takes over the last search that `searches` remembers.
    pub(super) fn bring_back(&mut self, searches: &Searches) {
        if let Some(query) = searches.texts(Kind::Query).first() {
            self.input.set(query);
        }
        self.options = searches.options;
        self.preserve_case = searches.preserve_case;
    }

    /// Sets the query, for the tests.
    #[cfg(test)]
    pub(super) fn set_query(&mut self, text: &str) {
        self.input.set(text);
    }

    /// The options, for the tests.
    #[cfg(test)]
    pub(super) const fn options_mut(&mut self) -> &mut Options {
        &mut self.options
    }
}

/// What the active tab gives the folder search as its query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Seed {
    /// The query of the search in the file.
    Search,
    /// The selected text.
    Text(String),
}

/// The text of `range` in `view` as a query.
fn text_as_query(view: &TextView, range: Range<usize>) -> String {
    view.text
        .chunks(range)
        .flat_map(str::chars)
        .take(QUERY_LIMIT)
        .collect()
}

/// The pattern of `query` with `options`: the text as written unless Regex
/// is on, upper and lower case alike unless Match Case is on.
pub(super) fn compile(query: &str, options: Options) -> Result<Regex, regex::Error> {
    Regex::with_options(
        query,
        regex::Options {
            literal: !options.regex,
            ignore_case: !options.case,
            whole_words: options.words,
        },
    )
}

/// `text` with the characters that a regular expression gives a meaning
/// escaped, so that it matches itself.
pub(super) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// The commands that change the text or its cursors; they wait while a field
/// or a box has the keys.
pub(super) const fn edits_text(command: Command) -> bool {
    matches!(
        command,
        Command::DuplicateLine
            | Command::DeleteLine
            | Command::MoveLineUp
            | Command::MoveLineDown
            | Command::IndentLines
            | Command::UnindentLines
            | Command::CommentLine
            | Command::BlockComment
            | Command::ExtendSelection
            | Command::ShrinkSelection
            | Command::AddNextOccurrence
            | Command::RemoveLastOccurrence
            | Command::SelectAllOccurrences
            | Command::AddCursorAbove
            | Command::AddCursorBelow
            | Command::ReplaceMatch
            | Command::ReplaceAll
            | Command::ExcludeMatch
    )
}

impl Workspace {
    /// The height of the search bar on `island`, or zero while it is closed.
    pub(super) fn search_height(&self, island: &Island) -> f32 {
        self.search_places(island)
            .map_or(0.0, |places| places.height)
    }

    /// The top of the search bar on `island`: below the tabs and the bar about
    /// the file.
    pub(super) fn search_top(&self, island: &Island) -> f32 {
        Self::bar_height(&island.viewport) + self.notice_height(island)
    }

    /// The top of the text on `island`: below the search bar.
    pub(super) fn text_top(&self, island: &Island) -> f32 {
        self.search_top(island) + self.search_height(island)
    }

    /// The viewport of the active tab's text in the window `viewport`.
    pub(super) fn text_viewport_in(&self, viewport: &Viewport) -> Viewport {
        self.parts_of(&self.active_island(viewport)).text.1
    }

    /// Which field of the active tab's bar has the keys, if one does.
    pub(super) fn bar_kind(&self) -> Option<Kind> {
        let bar = self.tabs.active()?.bar.as_ref()?;
        if self.keys != Keys::Text {
            return None;
        }
        match bar.focus {
            Focus::Query => Some(Kind::Query),
            Focus::Replacement => Some(Kind::Replacement),
            Focus::Text => None,
        }
    }

    /// The field of that bar for `kind` and the corner of the bar, from which its places
    /// count; `None` while it does not show.
    fn field_of_bar(&self, kind: Kind, viewport: &Viewport) -> Option<(FieldPlaces, (f32, f32))> {
        let island = self.active_island(viewport);
        let places = self.search_places(&island)?;
        let field = match kind {
            Kind::Replacement => places.replace?.field,
            Kind::Query | Kind::Patterns => places.query,
        };
        Some((field, (island.left, self.search_top(&island))))
    }

    /// Where the text of that field lies in the window.
    pub(super) fn place_in_bar(&self, kind: Kind, viewport: &Viewport) -> Option<TextPlaces> {
        let (field, corner) = self.field_of_bar(kind, viewport)?;
        Some(field.text.moved(corner))
    }

    /// The label of the key of `command`, for the notes of the bar.
    fn key_label(&self, platform: &dyn Platform, command: Command) -> Option<String> {
        platform.shortcut_label(command, self.language)
    }

    /// Hands `event` to the search: Find, Find Next and Find Previous
    /// always, the rest while the active tab's bar is open; `None` when the
    /// event goes on as usual, otherwise whether anything changed. What it
    /// asks of the matches comes with [`Self::follow_search`].
    pub(super) fn search_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match event {
            Event::Command(Command::Find) => {
                return Some(self.find_in_settings() || self.open_search(false, viewport));
            }
            Event::Command(Command::Replace) => return Some(self.replace_key(viewport)),
            Event::Command(Command::FindNext) => {
                return Some(self.find_again(true, viewport, platform));
            }
            Event::Command(Command::FindPrevious) => {
                return Some(self.find_again(false, viewport, platform));
            }
            _ => {}
        }
        // Whatever gave the keys to another part of the window, by click, key
        // or menu, took them from the fields.
        if self.keys != Keys::Text
            && let Some(bar) = self.active_bar_mut()
        {
            bar.focus = Focus::Text;
        }
        let bar = self.tabs.active()?.bar.as_ref()?;
        let (focus, replacing) = (bar.focus, bar.replacing);
        match event {
            Event::Command(
                command @ (Command::ToggleMatchCase
                | Command::ToggleWholeWords
                | Command::ToggleRegex
                | Command::ToggleInSelection),
            ) => Some(self.toggle_option(*command, viewport)),
            // One key for two toggles on macOS, as in IntelliJ.
            Event::Command(Command::InSelectionOrPreserveCase) if !replacing => {
                Some(self.toggle_option(Command::ToggleInSelection, viewport))
            }
            Event::Command(Command::TogglePreserveCase | Command::InSelectionOrPreserveCase)
                if replacing =>
            {
                Some(self.toggle_preserve_case())
            }
            Event::Command(
                command @ (Command::ReplaceMatch | Command::ReplaceAll | Command::ExcludeMatch),
            ) if replacing => Some(self.replace_command(*command, viewport, platform)),
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => {
                let island = self.active_island(viewport);
                let area = Rect {
                    y: self.search_top(&island),
                    height: self.search_height(&island),
                    ..island.area()
                };
                if contains(&area, *x, *y) {
                    let at = (*x - area.x, *y - area.y);
                    return Some(self.click_search(at, viewport, platform));
                }
                // A press elsewhere takes the keys from the fields.
                self.set_search_note(None);
                self.leave_search();
                None
            }
            // Escape elsewhere, as in the tree, is not the bar's.
            Event::Key {
                key: Key::Escape, ..
            } if self.keys == Keys::Text => Some(self.close_search()),
            _ if focus != Focus::Text => self.search_field_event(event, viewport, platform),
            Event::Text(_) | Event::Key { .. } | Event::Command(_) => {
                // The text takes them; what the bar said is over.
                self.set_search_note(None);
                None
            }
            _ => None,
        }
    }

    /// After an event: does what the user asked of the search on either side, as
    /// far as the matches for it are known, and looks for those of a large
    /// text beside the window. Returns whether anything changed.
    pub(super) fn follow_search(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let pursue = |own: &mut Self, has_keys| own.pursue_search(has_keys, viewport, platform);
        let (own, other) = self.on_each_side(pursue);
        own || other == Some(true)
    }

    /// The same for the active tab. Without the keys, what is found is no place
    /// that the user went to.
    fn pursue_search(
        &mut self,
        has_keys: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let text_viewport = self.text_viewport_in(viewport);
        let searching = |tab: &Tab| {
            let bar = tab.bar.as_ref().or(tab.closed_bar.as_ref());
            bar.is_some_and(Bar::has_wishes)
        };
        let has_wishes = self.tabs.active().is_some_and(searching);
        let here = if has_wishes { self.here() } else { None };
        let Some(Tab {
            id,
            doc,
            bar: open,
            closed_bar,
            ..
        }) = self.tabs.active_mut()
        else {
            return false;
        };
        let is_open = open.is_some();
        let Some(bar) = open.as_mut().or(closed_bar.as_mut()) else {
            return false;
        };
        let mut doc = doc.borrow_mut();
        let is_locked = doc.locked().is_some();
        let view = doc.view_of(*id);
        // The next frame finds the matches of a small text.
        let is_large = is_large(view, self.search.options);
        if !(has_wishes || is_open && is_large) {
            return false;
        }
        if is_locked {
            bar.change_nothing();
        }
        let (text, stand) = (view.history_state(), Stand::of(view));
        let changed = bar.pursue(view, &self.search, &text_viewport, platform);
        if has_keys && stand != Stand::of(view) {
            self.jumps.by_search_from(here);
        }
        // A search without the bar opens it only to say that the end is
        // reached, and goes on with the matches of a large text.
        if !is_open && bar.note.is_some() {
            *open = closed_bar.take();
        } else if !is_open && !bar.has_wishes() && !is_large {
            *closed_bar = None;
        }
        if view.history_state() != text {
            doc.edited();
        }
        changed
    }

    /// The bar that searches the active text, open or closed.
    fn searching_bar(&self) -> Option<&Bar> {
        let tab = self.tabs.active()?;
        tab.bar.as_ref().or(tab.closed_bar.as_ref())
    }

    /// Whether `event`, which was typed ahead, has to wait until the active
    /// tab's search has found beside the window what was asked for before it.
    pub(super) fn search_holds_up(&self, event: &Event) -> bool {
        self.searching_bar().is_some_and(|bar| bar.holds_up(event))
    }

    /// What an event waits for that the active tab's search holds up.
    pub(super) fn awaited(&self) -> Option<Awaited> {
        self.searching_bar().map(Bar::awaited)
    }

    /// Whether the active tab's search has found what is `awaited`. The keys
    /// are for the same field again then, wherever the user went meanwhile.
    pub(super) fn has_found(&mut self, awaited: Awaited) -> bool {
        let tab = self.tabs.active_mut();
        let bar = tab.and_then(|tab| tab.bar.as_mut().or(tab.closed_bar.as_mut()));
        bar.is_some_and(|bar| bar.has_found(awaited))
    }

    /// How long until a bar that shows has something to do without an event.
    pub(super) fn search_wait(&mut self) -> Option<Duration> {
        let (own, other) = self.on_each_side(|own, _| own.wait_of_bar());
        own.into_iter().chain(other.flatten()).min()
    }

    /// The same for the bar of the active tab.
    fn wait_of_bar(&mut self) -> Option<Duration> {
        let Tab { doc, bar, .. } = self.tabs.active_mut()?;
        let bar = bar.as_mut()?;
        let doc = doc.borrow();
        // The saving can have changed the text since.
        if is_large(&doc.view, self.search.options) {
            bar.refresh(&doc.view, &self.search);
        }
        bar.wait()
    }

    /// The active tab's bar, for changing.
    fn active_bar_mut(&mut self) -> Option<&mut Bar> {
        self.tabs.active_mut()?.bar.as_mut()
    }

    /// Gives the keys back to the text; the active tab's bar stays open.
    pub(super) fn leave_search(&mut self) {
        if let Some(bar) = self.active_bar_mut() {
            bar.focus = Focus::Text;
        }
    }

    /// Sets what the active tab's bar says.
    pub(super) fn set_search_note(&mut self, note: Option<Note>) {
        if let Some(bar) = self.active_bar_mut() {
            bar.note = note;
        }
    }

    /// Runs `action` with the active tab's bar, its view, the window's search
    /// and the viewport of its text, and returns its result; `None` without a
    /// tab or a bar. A change of the text is noted for saving, and a move of
    /// the cursor as a step of the search.
    fn with_bar<T>(
        &mut self,
        viewport: &Viewport,
        action: impl FnOnce(&mut Bar, &mut TextView, &Search, &Viewport) -> T,
    ) -> Option<T> {
        let text_viewport = self.text_viewport_in(viewport);
        let tab = self.tabs.active_mut()?;
        let Tab { id, doc, bar, .. } = tab;
        let bar = bar.as_mut()?;
        self.jumps.by_search();
        let mut doc = doc.borrow_mut();
        let view = doc.view_of(*id);
        let before = view.history_state();
        let result = action(bar, view, &self.search, &text_viewport);
        if view.history_state() != before {
            doc.edited();
        }
        Some(result)
    }

    /// Find (Ctrl+F, ⌘ F) and, with `replacing`, Replace (Ctrl+R, ⌘ R): opens
    /// the active tab's bar, or brings the keys back into its query; Find
    /// closes the row of Replace. A selection that is not a match becomes the
    /// query, escaped when Regex is on; otherwise the query stays, selected.
    /// For Replace, a selection over several lines becomes the scope of In
    /// Selection instead, with an empty query.
    fn open_search(&mut self, replacing: bool, viewport: &Viewport) -> bool {
        self.bring_back_search();
        if self.active_text().is_none() {
            return false;
        }
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        self.keys = Keys::Text;
        let Tab {
            id,
            doc,
            bar,
            closed_bar,
            ..
        } = tab;
        let opened = bar.is_none();
        let closed = closed_bar.take();
        let bar = bar.get_or_insert_with(|| closed.unwrap_or_default());
        let query = {
            let mut doc = doc.borrow_mut();
            let view = doc.view_of(*id);
            bar.refresh(view, &self.search);
            bar.set_origin(view);
            match view.selected() {
                Some(range) if bar.current_match(view).is_none() => {
                    let lines = |at| view.text.byte_to_line(at);
                    if replacing && lines(range.start) != lines(range.end) {
                        bar.set_scope(Some(range), view);
                        Some(String::new())
                    } else {
                        let text = text_as_query(view, range);
                        Some(if self.search.options.regex {
                            escape(&text)
                        } else {
                            text
                        })
                    }
                }
                _ => None,
            }
        };
        bar.focus = Focus::Query;
        bar.replacing = replacing;
        bar.note = None;
        // Tab brings the replacement ready to be typed anew.
        self.search.replacement.select_all();
        let changed = match query {
            Some(text) => {
                let before = self.search.input.text();
                self.search.input.set(&text);
                before != self.search.input.text()
            }
            None => {
                self.search.input.select_all();
                false
            }
        };
        if opened || changed {
            self.query_changed(viewport);
        }
        true
    }

    /// What the active tab gives the folder search: the query of the search
    /// in the file while its bar has the keys or one of its matches is
    /// selected, as after a result was opened, or another selection; `None`
    /// without either.
    pub(super) fn search_seed(&mut self) -> Option<Seed> {
        let Tab { id, doc, bar, .. } = self.tabs.active_mut()?;
        let mut doc = doc.borrow_mut();
        let view = doc.view_of(*id);
        let selected = view.selected();
        let is_open = bar.is_some();
        if !self.search.input.is_empty() && (is_open || selected.is_some()) {
            // A closed bar tells of a selection as Find would.
            let mut closed = Bar::default();
            let bar = bar.as_mut().unwrap_or(&mut closed);
            bar.refresh(view, &self.search);
            let has_keys = is_open && bar.has_keys();
            if has_keys || bar.current_match(view).is_some() {
                return Some(Seed::Search);
            }
        }
        selected.map(|range| Seed::Text(text_as_query(view, range)))
    }

    /// The search in the file takes over the `query` of the folder search
    /// with its options, so that Find Next goes on from a result, and the
    /// `replacement` with Preserve Case when there is one.
    pub(super) fn take_over_search(
        &mut self,
        query: &str,
        options: Options,
        replacement: Option<(String, bool)>,
    ) {
        let search = &mut self.search;
        search.options = options;
        if search.input.text() != query {
            search.input.set(query);
            search.edits += 1;
        }
        if let Some((text, preserve_case)) = replacement {
            search.replacement.set(&text);
            search.preserve_case = preserve_case;
        }
    }

    /// Shows `line`, a result of the folder search with `regex`, in the
    /// active tab: its first match is selected, or when the text has none
    /// there any more, the cursor stands at the line. An open bar leaves the
    /// keys to the text.
    pub(super) fn show_result(&mut self, regex: &Regex, line: &Line, viewport: &Viewport) {
        self.leave_search();
        self.jumps.by_search();
        let text_viewport = self.text_viewport_in(viewport);
        let Some(Tab { id, doc, bar, .. }) = self.tabs.active_mut() else {
            return;
        };
        let mut doc = doc.borrow_mut();
        let view = doc.view_of(*id);
        let Some(found) = folder_search::locate(regex, &view.text, line) else {
            let last = view.text.len_lines() - 1;
            let start = view.text.line_to_byte(line.number.min(last));
            view.place_cursor(start, &text_viewport);
            return;
        };
        match bar {
            Some(bar) => {
                bar.note = None;
                bar.origin = (found.start, view.text_version());
                bar.go_to(found, view, &text_viewport);
            }
            None => view.show_match(found, &text_viewport),
        }
    }

    /// Remembers the query as used now, and with `replacement` the replacement
    /// too.
    fn remember_search(&self, replacement: bool) {
        let search = &self.search;
        if search.input.is_empty() {
            return;
        }
        let (query, replaced) = (search.input.text(), search.replacement.text());
        let texts = [(Kind::Query, &*query), (Kind::Replacement, &*replaced)];
        let texts = &texts[..if replacement { 2 } else { 1 }];
        self.remember_searches(texts, search.options, Some(search.preserve_case));
    }

    /// Remembers the fields of the search bar while it is open in a tab;
    /// their texts are those of the window.
    pub(super) fn remember_open_bar(&self) {
        let bars = self.tabs.iter().filter_map(|tab| tab.bar.as_ref());
        if let Some(replacing) = bars
            .map(|bar| bar.replacing)
            .reduce(|one, more| one || more)
        {
            self.remember_search(replacing);
        }
    }

    /// The text of the bar's field for `kind`.
    pub(super) fn bar_text(&self, kind: Kind) -> String {
        match kind {
            Kind::Replacement => self.search.replacement.text(),
            Kind::Query | Kind::Patterns => self.search.input.text(),
        }
    }

    /// The box and the button of the bar's field for `kind`, in the window;
    /// `None` while it does not show.
    pub(super) fn bar_field(&self, kind: Kind, viewport: &Viewport) -> Option<(Rect, Rect)> {
        let (field, (left, top)) = self.field_of_bar(kind, viewport)?;
        Some(field.in_window(left, top))
    }

    /// Puts the remembered `text` into the bar's field for `kind`, gives it
    /// the keys and searches.
    pub(super) fn take_in_bar(&mut self, kind: Kind, text: &str, viewport: &Viewport) {
        self.search.edits += 1;
        let focus = match kind {
            Kind::Replacement => Focus::Replacement,
            Kind::Query | Kind::Patterns => Focus::Query,
        };
        if let Some(bar) = self.active_bar_mut() {
            bar.focus = focus;
            bar.note = None;
        }
        if focus == Focus::Query {
            self.search.input.set(text);
            self.query_changed(viewport);
        } else {
            self.search.replacement.set(text);
        }
    }

    /// Opens the list of what the bar's field `focus` had before.
    fn recall_in_bar(&mut self, focus: Focus) -> bool {
        let kind = if focus == Focus::Replacement {
            Kind::Replacement
        } else {
            Kind::Query
        };
        self.open_recall(Source {
            kind,
            in_panel: false,
        })
    }

    /// Closes the active tab's bar; the match stays selected and the keys go
    /// back to the text. Returns whether a bar was open.
    pub(super) fn close_search(&mut self) -> bool {
        self.remember_open_bar();
        self.jumps.search_ended();
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        let Some(bar) = tab.bar.take() else {
            return false;
        };
        let closed = bar.closed(&tab.doc().view);
        tab.closed_bar = closed;
        true
    }

    /// Find Next and Find Previous (F3 and Shift+F3, ⌘ G and ⇧ ⌘ G, Enter
    /// and Shift+Enter in the field): the next or previous match of the
    /// window's query. Without a query the bar opens; with the bar closed
    /// the search runs without it and opens it only to say that the end is
    /// reached.
    fn find_again(&mut self, forward: bool, viewport: &Viewport, platform: &dyn Platform) -> bool {
        self.bring_back_search();
        if self.search.input.is_empty() {
            return self.open_search(false, viewport);
        }
        self.remember_search(false);
        let key = self.step_key(forward, platform);
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        self.keys = Keys::Text;
        if tab.bar.is_some() {
            self.step_in_bar(forward, viewport, platform);
            return false;
        }
        self.jumps.by_search();
        let Tab {
            id,
            doc,
            closed_bar,
            ..
        } = tab;
        let mut doc = doc.borrow_mut();
        let view = doc.view_of(*id);
        let bar = closed_bar.get_or_insert_default();
        if !bar.has_wishes() {
            bar.go_on_in(view);
            bar.set_origin(view);
        }
        bar.wish(Wish::Step { forward, key }, view);
        false
    }

    /// The label of the key of Find Next or Find Previous, for the note at the
    /// end.
    fn step_key(&self, forward: bool, platform: &dyn Platform) -> Option<String> {
        let command = if forward {
            Command::FindNext
        } else {
            Command::FindPrevious
        };
        self.key_label(platform, command)
    }

    /// Switches an option of the search. Match Case, Words and Regex belong to
    /// the window; In Selection takes the selection as the scope, unless the
    /// selection is a match, and gives it up again. The search then starts
    /// again from the current selection.
    fn toggle_option(&mut self, command: Command, viewport: &Viewport) -> bool {
        let options = &mut self.search.options;
        match command {
            Command::ToggleMatchCase => options.case = !options.case,
            Command::ToggleWholeWords => options.words = !options.words,
            Command::ToggleRegex => options.regex = !options.regex,
            Command::ToggleInSelection => {
                let note = self.with_bar(viewport, |bar, view, search, _| {
                    bar.refresh(view, search);
                    if bar.scope.is_some() {
                        bar.set_scope(None, view);
                        return None;
                    }
                    match view.selected() {
                        Some(range) if bar.current_match(view).is_none() => {
                            bar.set_scope(Some(range), view);
                            None
                        }
                        _ => Some(Note::NoSelection),
                    }
                });
                if let Some(Some(note)) = note {
                    self.set_search_note(Some(note));
                    return true;
                }
            }
            _ => return false,
        }
        self.with_bar(viewport, |bar, view, _, _| {
            bar.follow(view);
            bar.set_origin(view);
            if let Some((scope, _)) = &bar.scope
                && !(scope.start..=scope.end).contains(&bar.origin.0)
            {
                bar.origin.0 = scope.start;
            }
            bar.wish(Wish::Origin, view);
        });
        true
    }

    /// The query changed: the search as you type selects its first match
    /// from the origin.
    fn query_changed(&mut self, viewport: &Viewport) {
        self.with_bar(viewport, |bar, view, _, _| bar.wish(Wish::Origin, view));
    }

    /// Goes to the next or previous match from the bar, with the key of
    /// Find Next or Find Previous for the note at the end.
    fn step_in_bar(&mut self, forward: bool, viewport: &Viewport, platform: &dyn Platform) {
        self.remember_search(false);
        let key = self.step_key(forward, platform);
        let wish = Wish::Step { forward, key };
        self.with_bar(viewport, |bar, view, _, _| bar.wish(wish, view));
    }

    /// An event while a field of the bar has the keys: typing and the keys of a
    /// text field edit it, Enter in the query goes to the next match and
    /// Shift+Enter to the previous one, Enter in the replacement replaces the
    /// current match, Up and Down step while the field has one line, Tab goes
    /// to the other field, and Ctrl+Shift+Enter types a new line. The
    /// clipboard, Select All and undo work on the field; the other commands
    /// that change the text wait, and those of the window run as usual.
    fn search_field_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let bar = self.tabs.active()?.bar.as_ref()?;
        let (focus, replacing) = (bar.focus, bar.replacing);
        let in_query = focus == Focus::Query;
        match event {
            Event::Key {
                key: Key::Enter,
                modifiers,
            } if !(modifiers.control && modifiers.shift) => {
                if in_query {
                    self.step_in_bar(!modifiers.shift, viewport, platform);
                } else if !modifiers.shift {
                    return Some(self.replace_command(Command::ReplaceMatch, viewport, platform));
                }
                return Some(false);
            }
            Event::Key { key, modifiers } if is_recall_key(*key, *modifiers) => {
                return Some(self.recall_in_bar(focus));
            }
            Event::Command(Command::ShrinkSelection) if platform.has_keys_of_macos() => {
                return Some(self.recall_in_bar(focus));
            }
            Event::Key { key: Key::Tab, .. } if replacing => {
                let other = if in_query {
                    Focus::Replacement
                } else {
                    Focus::Query
                };
                self.active_bar_mut()?.focus = other;
                return Some(true);
            }
            // Right after a replacing they take it back in the text.
            Event::Command(command @ (Command::Undo | Command::Redo))
                if self.undo_replacing(*command == Command::Undo, viewport) =>
            {
                return Some(true);
            }
            _ => {}
        }
        let input = if in_query {
            &mut self.search.input
        } else {
            &mut self.search.replacement
        };
        let one_line = input.line_count() == 1;
        match fields::edit(input, event, platform) {
            Some(Edited::Text) => {
                self.search.edits += 1;
                if in_query {
                    self.query_changed(viewport);
                } else {
                    self.set_search_note(None);
                }
                Some(true)
            }
            Some(Edited::Caret) => {
                self.set_search_note(None);
                Some(true)
            }
            Some(Edited::Nothing) => Some(false),
            None => match event {
                Event::Key {
                    key: key @ (Key::Up | Key::Down),
                    ..
                } if one_line => {
                    self.step_in_bar(*key == Key::Down, viewport, platform);
                    Some(false)
                }
                Event::Key { .. } => Some(false),
                Event::Command(command) if edits_text(*command) => Some(false),
                _ => None,
            },
        }
    }

    /// A press at `(x, y)` on the bar, from its top left corner: the cross
    /// closes it, a toggle switches its option, the arrows go to the
    /// previous or next match, the buttons replace or exclude, and a field
    /// takes the keys.
    fn click_search(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &dyn Platform,
    ) -> bool {
        let island = self.active_island(viewport);
        let Some(places) = self.search_places(&island) else {
            return false;
        };
        if contains(&places.close, x, y) {
            return self.close_search();
        }
        if let Some(index) = places.toggles.iter().position(|rect| contains(rect, x, y)) {
            let command = OPTIONS
                .get(index)
                .map_or(Command::ToggleInSelection, |(command, _)| *command);
            return self.toggle_option(command, viewport);
        }
        if contains(&places.previous, x, y) {
            self.step_in_bar(false, viewport, platform);
            return false;
        }
        if contains(&places.next, x, y) {
            self.step_in_bar(true, viewport, platform);
            return false;
        }
        if let Some(replace) = &places.replace {
            match replace.command_at(x, y) {
                Some(Command::TogglePreserveCase) => return self.toggle_preserve_case(),
                Some(command) => return self.replace_command(command, viewport, platform),
                None => {}
            }
        }
        let query = Some((Focus::Query, &places.query));
        let replacement = places
            .replace
            .as_ref()
            .map(|replace| (Focus::Replacement, &replace.field));
        let Some((focus, field)) = [query, replacement]
            .into_iter()
            .flatten()
            .find(|(_, places)| contains(&places.field, x, y))
        else {
            return false;
        };
        let on_button = contains(&field.recall, x, y);
        self.set_search_note(None);
        self.keys = Keys::Text;
        // A field gets the keys back: the search as you type starts where the
        // cursor stands now.
        self.with_bar(viewport, |bar, view, _, _| {
            if !bar.has_keys() {
                bar.set_origin(view);
            }
            bar.focus = focus;
        });
        if on_button {
            self.recall_in_bar(focus);
        }
        true
    }

    /// The marks of the active tab's search in `view`, found again where
    /// anything changed; `None` while its bar is closed.
    pub(super) fn search_marks<'a>(
        bar: &'a mut Option<Bar>,
        view: &TextView,
        search: &Search,
    ) -> Option<Marks<'a>> {
        let bar = bar.as_mut()?;
        bar.refresh(view, search);
        Some(bar.marks(view))
    }
}

#[cfg(test)]
mod tests;
