//! The view of a text: a [`Rope`] with its history, the cursors with their
//! selections, and the place of the window in it. A window shows such views
//! as tabs ([`crate::workspace`]), and several windows can share one, each
//! with a place of its own ([`state`]).
//!
//! This module has what every part needs: typing, the selection, undo and the
//! mouse. An edit goes through [`TextView::make`], so that whatever keeps a
//! place in the text moves along ([`changes`]). What the text shows is in
//! [`draw`], on the cells of [`grid`] in the [`rows`] of wrapped lines, and
//! [`scroll`] moves the window over it.

mod beside;
mod bindings;
mod changes;
mod clipboard;
mod comments;
mod completing;
#[cfg(test)]
mod cursor_tests;
mod cursors;
mod draw;
mod endings;
mod extend;
mod file;
mod followers;
mod grid;
#[cfg(test)]
mod helper_tests;
mod indent;
mod keys;
mod level;
#[cfg(test)]
mod limits_measure;
mod lines;
mod mouse;
mod occurrences;
mod pairs;
mod past;
mod position;
mod reform;
mod reload;
mod replace;
mod rows;
mod scroll;
mod search;
#[cfg(test)]
mod settings_tests;
mod state;
mod tidy;
mod values;
mod versions;
mod words;
#[cfg(test)]
mod wrapping_tests;

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use crate::access::Span;
use crate::editorconfig::Properties;
use crate::encoding::Encoding;
use crate::file::LineEnding;
use crate::frame::{Frame, Viewport};
use crate::history::{Caret, Change, EditKind, History, State};
use crate::indentation::{Indentation, Level};
use crate::killed::Killed;
use crate::rope::Rope;
use crate::save::Version;
use crate::settings::Where;
use crate::ui::{App, Command, Event, Platform, PointerShape};
use crate::unicode::Segmenter;
pub(crate) use beside::{Beside, PointState};
pub(crate) use completing::Typed;
use cursors::{Cloning, Cursor, Pending};
pub(crate) use draw::{Extras, digits_of};
use followers::{Acted, Closers};
pub(crate) use level::PlacedLine;
pub(crate) use past::{Choices, Past};
pub(crate) use reform::Reformed;
pub(crate) use reload::Renewed;
pub(crate) use scroll::Scroll;
pub(crate) use search::{Look, Marks};
pub(crate) use state::{Spot, ViewState};
pub(crate) use versions::{Changes, place_with};

/// How far a drag of the mouse extends the selection: by characters after a
/// click, by words after a double click, by lines after a triple click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Character,
    Word,
    Line,
}

/// A drag of the mouse while its button is held: the unit and the range the
/// press selected, which the selection always keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Drag {
    unit: Unit,
    start: usize,
    end: usize,
}

/// A text, where the window stands in it, and its cursors.
#[derive(Clone, Debug, Default)]
pub struct TextView {
    /// The text.
    pub text: Rope,
    /// Where the window stands in the text.
    scroll: Scroll,
    /// Whether the window waits with following the cursor, because an action
    /// runs for each of several cursors.
    still: bool,
    /// The primary cursor, a byte offset on a character boundary that never
    /// lies between the carriage return and the line feed of a CRLF; while
    /// an action runs for each cursor, the cursor it runs for.
    pub cursor: usize,
    /// The line ending that Enter inserts.
    pub line_ending: LineEnding,
    /// The file the text belongs to; `None` for a new text.
    pub path: Option<PathBuf>,
    /// The encoding that the file is written in.
    pub encoding: Encoding,
    /// Whether the text has changes that are not saved.
    pub modified: bool,
    /// The cell of its row that up and down keep while the cursor passes
    /// shorter rows.
    goal_column: Option<usize>,
    /// The other end of the selection, which runs from here to the cursor;
    /// `None` or the cursor itself when nothing is selected.
    anchor: Option<usize>,
    /// The drag of the mouse while its button is held.
    drag: Option<Drag>,
    /// That drag, or the one of `gesture`, while its pointer is beyond the
    /// edge of the window and the window scrolls on.
    beyond: Option<scroll::Beyond>,
    /// The steps that undo and redo walk through.
    history: History,
    /// What the file holds of the text since it was last read or saved.
    saved: Version,
    /// The text as it was last read from the file, which tells the lines that
    /// changed since.
    original: Rope,
    /// The versions of the text before and after the last save that tidied it,
    /// or the last ones in a row.
    tidied: Range<u64>,
    /// The steps of undo that changed the line ending of new lines.
    turns: Vec<endings::Turn>,
    /// What the editor last took out of its texts.
    clip: SharedClip,
    /// The mark of the key bindings of macOS, in characters from the start of
    /// the text.
    mark: Option<Range<usize>>,
    /// The closing brackets that the editor inserted and that a typed bracket
    /// may step over, until the cursor moves elsewhere.
    auto_closers: Closers,
    /// The steps of Extend Selection, for Shrink Selection.
    selection_steps: Vec<extend::Step>,
    /// The cursors besides the one in the fields above, in the order of the
    /// text; while an action goes over them, those that are still to act.
    others: Vec<Cursor>,
    /// Those that have acted, while an action goes over them.
    acted: Acted,
    /// When the cursor in the fields above was added, as [`Cursor::stamp`].
    stamp: u64,
    /// The last stamp given to a cursor.
    stamps: u64,
    /// The changes of an edit at several cursors until they are recorded as one
    /// step of undo.
    pending: Option<Pending>,
    /// What a press of the mouse with Alt or Option started.
    gesture: Option<Gesture>,
    /// Whether Add Next Occurrence matches whole words, because its first
    /// press selected the word at the cursor; only while it is repeated.
    occurrence_words: bool,
    /// The cursors that the presses of Add Cursor Above or Below added, while
    /// they are repeated.
    cloning: Option<Cloning>,
    /// The record of the text's changes, for the views of other windows.
    changes: changes::Changes,
    /// The language of the text and the states of its lines.
    pub(crate) highlight: crate::lex::Highlight,
    /// Whether the user chose the language by hand.
    language_chosen: bool,
    /// Whether long lines are wrapped, while the user has it otherwise for the
    /// file than usual.
    wrapping: Option<bool>,
    /// What the `.editorconfig` files say of the file.
    properties: Properties,
    /// How the text is indented without a choice of the user.
    indentation: Indentation,
    /// One level of indentation, while the user has it otherwise.
    level: Option<Level>,
    /// Whether it is a field in the window and no file: it has neither numbers nor a
    /// margin.
    is_field: bool,
}

/// What the editor last took out of its texts, as its views share it.
pub(crate) type SharedClip = Rc<RefCell<Taken>>;

/// What the editor last took out of its texts.
#[derive(Debug, Default)]
pub(crate) struct Taken {
    /// What it put on the clipboard: Paste in one view knows what another one
    /// copied.
    copied: Option<Clip>,
    /// What the key bindings of macOS deleted, for Yank.
    pub(crate) killed: Killed,
}

/// What a view put on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Clip {
    /// The text, with line feeds.
    text: String,
    /// Whether it holds whole lines copied without a selection, each with its
    /// line ending, which Paste puts above the cursor's line.
    whole_lines: bool,
    /// The text of each cursor, when several cursors copied it.
    pieces: Vec<String>,
}

/// A drag with Alt or Option held: a rectangular selection from the cell where
/// the button went down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gesture {
    /// Where the row of that cell starts.
    row: usize,
    cell: usize,
}

/// `text` with every CRLF and every lone CR as a line feed.
fn to_line_feeds(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl TextView {
    /// A view of `text` from its first line, with the cursor at its start.
    #[must_use]
    pub fn new(text: Rope) -> Self {
        let mut view = Self {
            text,
            ..Self::default()
        };
        view.detect_indentation();
        view
    }

    /// A field with `text`, which can have several lines and wraps long ones, and with
    /// the cursor at its end.
    pub(crate) fn field(text: &str) -> Self {
        let mut settings = Properties::default().settings;
        (settings.numbers, settings.current_line) = (false, false);
        (settings.wraps, settings.ruler) = (Where::Always, 0);
        Self {
            properties: Properties::with(settings),
            is_field: true,
            cursor: text.len(),
            ..Self::new(Rope::from(text))
        }
    }

    /// Gives the text the language `language`, which can wrap long lines
    /// where the one before did not.
    fn set_language(&mut self, language: crate::lang::Language) {
        let wrapped = self.wraps();
        self.highlight.set_language(language);
        if self.wraps() != wrapped {
            self.forget_goals();
        }
    }

    /// The language of the text.
    #[must_use]
    pub fn language(&self) -> crate::lang::Language {
        self.highlight.language()
    }

    /// Whether the user chose the language by hand.
    #[must_use]
    pub(crate) const fn language_chosen(&self) -> bool {
        self.language_chosen
    }

    /// Sets the language that the user chose.
    pub(crate) fn choose_language(&mut self, language: crate::lang::Language) {
        self.language_chosen = true;
        self.set_language(language);
        self.detect_indentation();
    }

    /// Whether lines wider than the window are wrapped: in Markdown and plain
    /// text, nowhere or everywhere, as the settings say, unless the user switched
    /// it for the file.
    pub(crate) fn wraps(&self) -> bool {
        self.wrapping.unwrap_or_else(|| self.wraps_usually())
    }

    /// The same without what the user switched.
    fn wraps_usually(&self) -> bool {
        match self.properties.settings.wraps {
            Where::Never => false,
            Where::Usual => self.language().wraps_lines(),
            Where::Always => true,
        }
    }

    /// Whether long lines are wrapped, while the user has it otherwise than
    /// usual.
    pub(crate) const fn wrapping(&self) -> Option<bool> {
        self.wrapping
    }

    /// Wraps long lines or not, as the user has it for the file.
    pub(crate) fn set_wrapping(&mut self, wraps: bool) {
        self.wrapping = (wraps != self.wraps_usually()).then_some(wraps);
        self.forget_goals();
    }

    /// Runs `change`, which can wrap long lines or no longer and show tabs in
    /// another width: the row at the top of the window stays there, and a
    /// cursor that shows is in sight afterwards too.
    pub(crate) fn rewrap(&mut self, viewport: &Viewport, change: impl FnOnce(&mut Self)) {
        let before = (self.wraps(), self.tab_width());
        let showed = self.place_in(&self.grid(viewport), self.cursor).is_some();
        change(self);
        if showed && (self.wraps(), self.tab_width()) != before {
            self.reveal(viewport);
        }
    }

    /// Wrap Long Lines: switches it for the file.
    fn toggle_wrapping(&mut self, viewport: &Viewport) -> bool {
        self.rewrap(viewport, |view| view.set_wrapping(!view.wraps()));
        true
    }

    /// The state that Redo would lead to, if there is something to redo.
    pub(crate) fn redo_state(&self) -> Option<State> {
        self.history.redo_state()
    }

    /// Whether there is a step to undo.
    pub(crate) fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Shares `clip` with the other views of the editor.
    pub(crate) fn share_clip(&mut self, clip: &SharedClip) {
        self.clip = Rc::clone(clip);
    }

    /// Ends the open step of undo, as every command does.
    pub(crate) fn seal(&mut self) {
        self.history.seal();
    }

    /// The line ending that Enter inserts.
    pub(crate) const fn ending(&self) -> &'static str {
        self.line_ending.as_str()
    }

    /// The left margin, in physical pixels.
    fn margin(viewport: &Viewport) -> f32 {
        (8.0 * viewport.scale).round()
    }

    fn next_boundary(&self, index: usize) -> usize {
        let character = self.text.byte_to_char(index);
        self.text
            .char_to_byte((character + 1).min(self.text.len_chars()))
    }

    fn previous_boundary(&self, index: usize) -> usize {
        let character = self.text.byte_to_char(index);
        self.text.char_to_byte(character.saturating_sub(1))
    }

    fn char_at(&self, index: usize) -> Option<char> {
        if index >= self.text.len_bytes() {
            return None;
        }
        self.text
            .slice_to_string(index..self.next_boundary(index))
            .chars()
            .next()
    }

    fn char_before(&self, index: usize) -> Option<char> {
        if index == 0 {
            return None;
        }
        self.text
            .slice_to_string(self.previous_boundary(index)..index)
            .chars()
            .next()
    }

    /// The content of `line`, without its CRLF or line feed.
    fn content(&self, line: usize) -> Range<usize> {
        self.line_from(line, self.text.line_to_byte(line)).0
    }

    /// The content of `line`, which starts at byte `start`, and where the
    /// line ends with its CRLF or line feed.
    fn line_from(&self, line: usize, start: usize) -> (Range<usize>, usize) {
        let counts = self.text.summary();
        if line == counts.line_feeds {
            // The last line has no ending.
            return (start..counts.bytes, counts.bytes);
        }
        let next = self.text.line_to_byte(line + 1);
        let mut end = next - 1;
        if counts.crlfs > 0 && start < end && self.text.byte(end - 1) == Some(b'\r') {
            end -= 1;
        }
        (start..end, next)
    }

    /// The end of the content of `line`.
    fn content_end(&self, line: usize) -> usize {
        self.content(line).end
    }

    /// The end of the grapheme cluster that starts at `index`.
    fn next_cluster(&self, index: usize) -> usize {
        let mut segmenter = Segmenter::new();
        let mut position = index;
        for character in self
            .text
            .chunks(index..self.text.len_bytes())
            .flat_map(str::chars)
        {
            if segmenter.next(character) && position > index {
                return position;
            }
            position += character.len_utf8();
        }
        self.text.len_bytes()
    }

    /// The start of the grapheme cluster that ends at `index`.
    fn previous_cluster(&self, index: usize) -> usize {
        if index == 0 {
            return 0;
        }
        let line_start = self.text.line_to_byte(self.text.byte_to_line(index));
        if index == line_start {
            // The line ending before, a CRLF as one cluster.
            let before = self.previous_boundary(index);
            return if before > 0 && self.char_before(before) == Some('\r') {
                before - 1
            } else {
                before
            };
        }
        // Clusters never cross a line break; in a very long line the scan
        // starts a bounded way back.
        let start = if index - line_start > 4096 {
            self.text.floor_char_boundary(index - 1024)
        } else {
            line_start
        };
        let mut segmenter = Segmenter::new();
        let (mut last, mut position) = (start, start);
        for character in self.text.chunks(start..index).flat_map(str::chars) {
            if segmenter.next(character) {
                last = position;
            }
            position += character.len_utf8();
        }
        last
    }

    /// The blanks at the start of `line`, up to `limit`.
    fn blanks_of(&self, line: usize, limit: usize) -> String {
        let start = self.text.line_to_byte(line);
        self.text
            .chunks(start..limit.max(start))
            .flat_map(str::chars)
            .take_while(|character| *character == ' ' || *character == '\t')
            .collect()
    }

    fn move_cursor(&mut self, index: usize, viewport: &Viewport) {
        self.put_cursor(index);
        self.reveal(viewport);
    }

    /// Puts the cursor at `index` and leaves the window where it is.
    fn put_cursor(&mut self, index: usize) {
        self.cursor = index;
        self.goal_column = None;
    }

    /// Replaces `range` with `text`, records the change for undo as part of
    /// an edit of `kind`, and puts the cursor after the new text.
    fn replace(&mut self, range: Range<usize>, text: &str, kind: EditKind, viewport: &Viewport) {
        let cursor = range.start + text.len();
        self.replace_to(range, text, kind, cursor, viewport);
    }

    /// Replaces `range` with `text` as [`Self::replace`] does, and puts the
    /// cursor at `cursor`, counted in the changed text.
    fn replace_to(
        &mut self,
        range: Range<usize>,
        text: &str,
        kind: EditKind,
        cursor: usize,
        viewport: &Viewport,
    ) {
        let caret = Caret {
            cursor,
            anchor: None,
        };
        self.replace_with_caret(range, text, kind, caret, viewport);
    }

    /// Replaces `range` with `text` as [`Self::replace`] does, and sets the
    /// cursor and the selection to `caret`, counted in the changed text.
    fn replace_with_caret(
        &mut self,
        range: Range<usize>,
        text: &str,
        kind: EditKind,
        caret: Caret,
        viewport: &Viewport,
    ) {
        let before = self.begin_edit();
        let change = self.put(range.clone(), text);
        // The other cursors and the inserted closing brackets move with the
        // text.
        self.shift_followers(&range, text.len());
        self.anchor = caret.anchor;
        self.move_cursor(caret.cursor, viewport);
        if let Some(pending) = &mut self.pending {
            pending.push(kind, change);
        }
        self.end_edit(before);
    }

    /// Puts `text` in the place of `range`, as [`Self::make`] does; returns the
    /// change.
    fn put(&mut self, range: Range<usize>, text: &str) -> Change {
        let change = Change {
            at: range.start,
            removed: self.text.slice_to_string(range),
            inserted: text.to_owned(),
            ..Change::default()
        };
        self.make(&change, true);
        change
    }

    /// Makes `change` in the text. Every edit that the user makes goes through
    /// here, so that the record of the changes hears of it, by which everything
    /// moves along that keeps a place in the text, and with `noted` the
    /// highlighting. Without, the caller has that forget what follows the first
    /// of its changes.
    fn make(&mut self, change: &Change, noted: bool) {
        let lines = self.text.len_lines();
        let end = change.at + change.removed.len();
        self.text.replace(change.at..end, &change.inserted);
        self.changes.record(change, false, &self.text);
        if noted {
            self.highlight
                .edited(&self.text, change.at, change.inserted.len(), lines);
        }
    }

    /// The selection, or the empty range at the cursor.
    fn selection_or_cursor(&self) -> Range<usize> {
        self.selection().unwrap_or(self.cursor..self.cursor)
    }

    /// Takes back the last step of the history, or brings back the last one
    /// taken back, and shows the cursor; returns whether there was one.
    pub(crate) fn undo_redo(&mut self, undo: bool, viewport: &Viewport) -> bool {
        let done = self.step_history(undo);
        if done {
            self.reveal(viewport);
        }
        done
    }

    /// Takes back the last step of the history, or brings back the last one
    /// taken back; returns whether there was one. The window may stand
    /// beyond the text afterwards.
    fn step_history(&mut self, undo: bool) -> bool {
        let mut first = usize::MAX;
        let from = self.history.state();
        self.changes.begin_edit();
        let carets = self.history.step(undo, &mut self.text, |change, text| {
            self.changes.record(change, undo, text);
            first = first.min(change.at);
        });
        let Some(carets) = carets else {
            return false;
        };
        if first != usize::MAX {
            // The text before the first change stayed.
            let line = self.text.byte_to_line(first.min(self.text.len_bytes()));
            self.highlight.forget_from(line);
        }
        // Undo puts the cursors back at the edit.
        self.auto_closers.clear();
        self.drag = None;
        self.gesture = None;
        self.set_carets(&carets);
        self.follow_turn(from);
        self.update_modified();
        true
    }

    /// The selected range of the primary cursor, when at least one
    /// character is selected.
    #[must_use]
    pub fn selected(&self) -> Option<Range<usize>> {
        self.selection()
    }

    /// The selected range, when at least one character is selected.
    fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    /// Selects the whole text; the window keeps its place.
    fn select_all(&mut self) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        // What is selected from its end on has the cursor at the other one.
        let all = (Some(0), self.text.len_bytes());
        let changed = self.single_cursor() | ((self.anchor, self.cursor) != all);
        (self.anchor, self.cursor) = all;
        self.goal_column = None;
        changed
    }

    /// Puts the only cursor behind `span`, which is selected, as a screen reader asks
    /// for; returns whether anything changed.
    pub(crate) fn select_span(&mut self, span: Span, viewport: &Viewport) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        // No cursor stands within a character or a line ending.
        let [start, end] = [span.start, span.end].map(|at| {
            let at = self.text.floor_char_boundary(at);
            at - usize::from(self.text.is_inside_crlf(at))
        });
        self.single_cursor() | self.put_selection((start, end), viewport)
    }

    /// The end of `line` with its line ending: the start of the next line.
    fn line_end_with_ending(&self, line: usize) -> usize {
        self.text.line_to_byte(line + 1)
    }
}

impl App for TextView {
    /// The lines that fit into the window, each character in its cell, the
    /// line of the cursor highlighted and the cursor as a bar. The carriage
    /// return of a CRLF is not drawn, a tab moves to the next tab stop, and
    /// spaces and other control characters only take their cell.
    fn frame(&mut self, viewport: &Viewport) -> Frame {
        self.frame_with(viewport, Extras::default(), Vec::new())
    }

    /// That of the text over the text, and an arrow over the line numbers.
    fn pointer_shape(&self, x: f32, _y: f32, viewport: &Viewport) -> PointerShape {
        if x >= self.text_left(viewport) {
            PointerShape::Text
        } else {
            PointerShape::Arrow
        }
    }

    fn handle(&mut self, event: &Event, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        // The occurrence commands and the cloning of cursors remember their
        // state only while they are repeated.
        if !matches!(
            event,
            Event::Scroll { .. }
                | Event::Command(Command::AddNextOccurrence | Command::RemoveLastOccurrence)
        ) {
            self.occurrence_words = false;
        }
        // Moves with Shift keep the clones, as in the IntelliJ Platform.
        let shift_move = matches!(
            event,
            Event::Key { key, modifiers } if modifiers.shift && Self::moves(*key)
        );
        if !shift_move
            && !matches!(
                event,
                Event::Scroll { .. }
                    | Event::Command(Command::AddCursorAbove | Command::AddCursorBelow)
            )
        {
            self.cloning = None;
        }
        match event {
            Event::Command(Command::SelectAll) => self.select_all(),
            Event::Command(Command::Undo) => self.undo_redo(true, viewport),
            Event::Command(Command::Redo) => self.undo_redo(false, viewport),
            Event::Command(Command::Copy) => self.copy(false, platform, viewport),
            Event::Command(Command::Cut) => self.copy(true, platform, viewport),
            Event::Command(Command::Paste) => self.paste(platform, viewport),
            Event::Command(Command::DuplicateLine) => self.duplicate(viewport),
            Event::Command(Command::DeleteLine) => self.delete_lines(viewport),
            Event::Command(Command::MoveLineUp) => self.move_lines(true, viewport),
            Event::Command(Command::MoveLineDown) => self.move_lines(false, viewport),
            Event::Command(Command::AddNextOccurrence) => self.add_next_occurrence(viewport),
            Event::Command(Command::RemoveLastOccurrence) => self.remove_last_occurrence(viewport),
            Event::Command(Command::SelectAllOccurrences) => self.select_all_occurrences(viewport),
            Event::Command(Command::AddCursorAbove) => self.clone_cursors(true, viewport),
            Event::Command(Command::AddCursorBelow) => self.clone_cursors(false, viewport),
            Event::Command(Command::IndentLines) => self.shift_lines(true, viewport),
            Event::Command(Command::UnindentLines) => self.shift_lines(false, viewport),
            Event::Command(Command::CommentLine) => self.comment_lines(viewport),
            Event::Command(Command::BlockComment) => self.block_comment(viewport),
            Event::Command(Command::ExtendSelection) => self.extend_selection(viewport),
            Event::Command(Command::ShrinkSelection) => self.shrink_selection(viewport),
            Event::Command(Command::ToggleWrapping) => self.toggle_wrapping(viewport),
            Event::Command(Command::Binding(binding)) => self.bind(*binding, viewport),
            // Time, focus and what the pointer is over are the workspace's.
            Event::Tick
            | Event::Pressed { .. }
            | Event::Select(_)
            | Event::Composition(_)
            | Event::Pointer(_)
            | Event::MenuOpen(_)
            | Event::MenuKey
            | Event::Terminal(_)
            | Event::Run(_)
            | Event::Gathered
            | Event::Formatted
            | Event::Programs
            | Event::Counted
            | Event::Previewed
            | Event::Updates
            | Event::Repository
            | Event::RepositoryChanged
            | Event::Focus(_)
            | Event::Saved { .. }
            | Event::ContextMenu(_)
            | Event::MiddlePress { .. }
            | Event::Listed(_)
            | Event::LookedUp(_)
            | Event::Fonts(_)
            | Event::Found { .. }
            | Event::FilesChanged
            | Event::Replaced
            | Event::TextsChanged
            | Event::SettingsChanged
            | Event::SettingsWritten { .. }
            | Event::Dropped(_)
            | Event::OpenPaths { .. } => false,
            // The commands of the window and of its files are the
            // workspace's.
            Event::Command(
                Command::Save
                | Command::SaveAs
                | Command::ChangeEncoding
                | Command::ChangeLineEnding
                | Command::ChangeIndentation
                | Command::OpenFile
                | Command::Open
                | Command::ToggleFileTree
                | Command::ToggleTerminal
                | Command::NewTerminal
                | Command::StartShell(_)
                | Command::OpenInTerminal
                | Command::ClearTerminal
                | Command::CloseTerminal
                | Command::NextTerminal
                | Command::PreviousTerminal
                | Command::NewFile
                | Command::NewFolder
                | Command::Rename
                | Command::MoveToTrash
                | Command::QuickOpen
                | Command::ToggleIgnoredFiles
                | Command::Quit
                | Command::Register
                | Command::Unregister
                | Command::ChangeLanguage
                | Command::CommandPalette
                | Command::LargerFont
                | Command::SmallerFont
                | Command::ResetFontSize
                | Command::Settings
                | Command::OpenSettingsFile
                | Command::AddLanguage
                | Command::AddFormatter
                | Command::Format
                | Command::Run
                | Command::Debug
                | Command::Stop
                | Command::Resume
                | Command::StepOver
                | Command::StepInto
                | Command::StepOut
                | Command::ToggleBreakpoint
                | Command::RemoveBreakpoints
                | Command::ToggleDebugger
                | Command::ChooseRun(_)
                | Command::EditRuns
                | Command::AddDebugger
                | Command::CompleteWord
                | Command::ShowParameters
                | Command::Outline
                | Command::About
                | Command::WhatIsNew
                | Command::CheckForUpdates
                | Command::InstallUpdate
                | Command::Licenses
                | Command::CopyFacts
                | Command::CloseTab
                | Command::CloseOtherTabs
                | Command::CloseAllTabs
                | Command::CloseFolder
                | Command::ReopenClosedTab
                | Command::NextTab
                | Command::PreviousTab
                | Command::SwitchTab
                | Command::SwitchTabBack
                | Command::SwitchPreview
                | Command::OpenBeside
                | Command::MoveTab
                | Command::OtherSide
                | Command::FileHistory
                | Command::NextDifference
                | Command::PreviousDifference
                | Command::DeleteHistory
                | Command::NextChange
                | Command::PreviousChange
                | Command::RevertChange
                | Command::CompareWithCommit
                | Command::Commit
                | Command::CommitAndPush
                | Command::AmendCommit
                | Command::Push
                | Command::Pull
                | Command::Fetch
                | Command::Branches
                | Command::NewBranch
                | Command::MergeBranch
                | Command::RenameBranch
                | Command::DeleteBranch
                | Command::ToggleChanges
                | Command::OpenChanged
                | Command::DiscardChanges
                | Command::ShowCommit
                | Command::OpenOnServer
                | Command::NewRequest
                | Command::ShowRequests
                | Command::CheckOutRequest
                | Command::CreateRepository
                | Command::Clone
                | Command::SignIn
                | Command::GoToLine
                | Command::RecentFiles
                | Command::SearchEverywhere
                | Command::Back
                | Command::Forward
                // The search bar is the workspace's.
                | Command::Find
                | Command::FindNext
                | Command::FindPrevious
                | Command::ToggleMatchCase
                | Command::ToggleWholeWords
                | Command::ToggleRegex
                | Command::ToggleInSelection
                | Command::Replace
                | Command::ReplaceMatch
                | Command::ReplaceAll
                | Command::ExcludeMatch
                | Command::TogglePreserveCase
                | Command::InSelectionOrPreserveCase
                // So is the panel of the folder search.
                | Command::FindInFolder
                | Command::NextResult
                | Command::PreviousResult
                | Command::ReplaceInFolder,
            ) => false,
            Event::Command(
                command @ (Command::ScrollToStart
                | Command::ScrollToEnd
                | Command::ScrollPageUp
                | Command::ScrollPageDown),
            ) => self.scroll_to(*command, viewport),
            Event::Key { key, modifiers } => self.key(*key, *modifiers, viewport),
            Event::Mouse {
                action,
                x,
                y,
                modifiers,
            } => self.mouse(*action, (*x, *y), *modifiers, viewport),
            Event::Text(text) => {
                let text: String = text
                    .chars()
                    .filter(|character| !character.is_control())
                    .collect();
                if text.is_empty() {
                    return false;
                }
                let mut characters = text.chars();
                let single = match (characters.next(), characters.next()) {
                    (Some(character), None) => Some(character),
                    _ => None,
                };
                self.for_each_cursor(viewport, |view, _| {
                    if let Some(character) = single {
                        if let Some(changed) = view.type_pair(character, viewport) {
                            return changed;
                        }
                        // A closing bracket at the start of a line goes back a
                        // level, and a word that ends a block does once a blank
                        // or a sign follows it.
                        if view.type_closing_bracket(character, viewport) {
                            return true;
                        }
                        if character == ' ' || character.is_ascii_punctuation() {
                            view.outdent_word(Some(character), viewport);
                        }
                    }
                    // Typed text replaces the selection.
                    view.replace(
                        view.selection_or_cursor(),
                        &text,
                        EditKind::Typing,
                        viewport,
                    );
                    true
                })
            }
            Event::Scroll { wheel, .. } => self.wheel(wheel, viewport),
        }
    }

    /// The name of the file. A window has the title of its tab instead.
    fn title(&self) -> String {
        self.file_name().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::TextView;
    /// The colours of the dark scheme that the test viewport shows.
    const CURRENT_LINE_NUMBER: crate::frame::Color = crate::theme::DARK.current_line_number;
    const LINE_NUMBER: crate::frame::Color = crate::theme::DARK.line_number;
    const MATCH: crate::frame::Color = crate::theme::DARK.bracket_match;
    const SELECTION: crate::frame::Color = crate::theme::DARK.selection;
    const TEXT: crate::frame::Color = crate::theme::DARK.text;
    const WHITESPACE: crate::frame::Color = crate::theme::DARK.whitespace;
    use crate::file::{LineEnding, TextFile};
    use crate::indentation::Level;
    use crate::rope::Rope;

    use crate::ui::{App, Command, Event, Key, Modifiers, MouseAction};

    pub(super) use crate::testing::{TestPlatform, viewport};
    use crate::testing::{glyphs_of, quads_of, turn};

    pub(super) fn press(view: &mut TextView, key: Key) {
        view.handle(
            &Event::Key {
                key,
                modifiers: Modifiers::default(),
            },
            &viewport(160),
            &mut TestPlatform::default(),
        );
    }

    pub(super) fn typed(view: &mut TextView, text: &str) {
        view.handle(
            &Event::Text(text.to_owned()),
            &viewport(160),
            &mut TestPlatform::default(),
        );
    }

    /// Presses `key`, with Shift when `shift`; returns whether the view asks
    /// to be drawn again.
    pub(super) fn press_with(view: &mut TextView, key: Key, shift: bool) -> bool {
        view.handle(
            &Event::Key {
                key,
                modifiers: Modifiers {
                    shift,
                    ..Modifiers::default()
                },
            },
            &viewport(160),
            &mut TestPlatform::default(),
        )
    }

    /// Uses the mouse button at a cell and row of the test viewport, whose
    /// cells are 8 pixels wide after a margin of 8 and a gutter of four cells
    /// for texts of fewer than 100 lines, and whose lines are 16 pixels high.
    pub(super) fn mouse(
        view: &mut TextView,
        action: MouseAction,
        cell: f32,
        row: f32,
        shift: bool,
    ) -> bool {
        view.handle(
            &Event::Mouse {
                action,
                x: 40.0 + cell * 8.0,
                y: row * 16.0 + 4.0,
                modifiers: Modifiers {
                    shift,
                    ..Modifiers::default()
                },
            },
            &viewport(160),
            &mut TestPlatform::default(),
        )
    }

    pub(super) fn click(view: &mut TextView, clicks: u32, cell: f32, row: f32, shift: bool) {
        mouse(view, MouseAction::Press { clicks }, cell, row, shift);
        mouse(view, MouseAction::Release, cell, row, shift);
    }

    #[test]
    fn shift_selects_and_the_keys_without_it_end_the_selection() {
        let mut view = TextView::new(Rope::from("one two\nthree"));
        for _ in 0..3 {
            press_with(&mut view, Key::Right, true);
        }
        assert_eq!(view.selection(), Some(0..3));
        // Right without Shift ends the selection at its end.
        assert!(press_with(&mut view, Key::Right, false));
        assert_eq!((view.selection(), view.cursor), (None, 3));
        press_with(&mut view, Key::End, true);
        assert_eq!(view.selection(), Some(3..7));
        // Down keeps the column, here past the end of the shorter line.
        press_with(&mut view, Key::Down, true);
        assert_eq!(view.selection(), Some(3..13));
        assert!(press_with(&mut view, Key::Left, false));
        assert_eq!((view.selection(), view.cursor), (None, 3));
        // Up on the first line cannot move, but it still ends a selection.
        press_with(&mut view, Key::Right, true);
        assert!(press_with(&mut view, Key::Up, false));
        assert_eq!((view.selection(), view.cursor), (None, 4));
    }

    /// What is selected backwards already has the cursor at its start.
    #[test]
    fn select_all_puts_the_cursor_behind_the_text() {
        let mut view = TextView::new(Rope::from("one"));
        press_with(&mut view, Key::End, false);
        press_with(&mut view, Key::Home, true);
        assert_eq!((view.selection(), view.cursor), (Some(0..3), 0));
        assert!(command(&mut view, Command::SelectAll));
        assert_eq!((view.selection(), view.cursor), (Some(0..3), 3));
        assert!(!command(&mut view, Command::SelectAll));
    }

    #[test]
    fn an_edit_ends_the_drag_of_the_mouse() {
        // The button is held while Select All and Delete empty the text; the
        // next move of the mouse has no start to select from any more.
        let mut view = TextView::new(Rope::from("one two three"));
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 9.0, 0.0, false);
        command(&mut view, Command::SelectAll);
        press(&mut view, Key::Delete);
        assert_eq!(view.text.to_string(), "");
        mouse(&mut view, MouseAction::Drag, 1.0, 0.0, false);
        assert_eq!((view.cursor, view.selected()), (0, None));
        typed(&mut view, "new");
        assert_eq!(view.text.to_string(), "new");
        // The same when another program empties the file.
        let mut view = TextView::new(Rope::from("one two three"));
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 9.0, 0.0, false);
        view.reload(TextFile::default());
        mouse(&mut view, MouseAction::Drag, 1.0, 0.0, false);
        assert_eq!((view.cursor, view.selected()), (0, None));
    }

    #[test]
    fn typing_replaces_and_backspace_removes_the_selection() {
        let mut view = TextView::new(Rope::from("one two"));
        press(&mut view, Key::End);
        for _ in 0..3 {
            press_with(&mut view, Key::Left, true);
        }
        typed(&mut view, "2");
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("one 2", 5));
        assert!(view.modified);
        // Smart Home with Shift selects back to the first character.
        press_with(&mut view, Key::Home, true);
        assert_eq!(view.selection(), Some(0..5));
        assert!(press_with(&mut view, Key::Backspace, false));
        assert_eq!(
            (view.text.to_string().as_str(), view.selection()),
            ("", None)
        );
        // Enter replaces a selection with a new line.
        typed(&mut view, "ab");
        press_with(&mut view, Key::Left, true);
        press_with(&mut view, Key::Enter, false);
        assert_eq!(view.text.to_string(), "a\n");
    }

    #[test]
    fn the_mouse_places_the_cursor_and_selects_words_and_lines() {
        let mut view = TextView::new(Rope::from("let some_name = 1;\r\n\tnext line\n"));
        // A click left of the middle of a cell goes before its character.
        click(&mut view, 1, 5.4, 0.0, false);
        assert_eq!((view.cursor, view.selection()), (5, None));
        // A double click selects the word with its underscore, and a drag
        // extends the selection by words, here back over "let".
        mouse(&mut view, MouseAction::Press { clicks: 2 }, 6.0, 0.0, false);
        assert_eq!(view.selection(), Some(4..13));
        assert!(mouse(&mut view, MouseAction::Drag, 1.0, 0.0, false));
        assert_eq!((view.selection(), view.cursor), (Some(0..13), 0));
        mouse(&mut view, MouseAction::Release, 1.0, 0.0, false);
        // Punctuation is selected one character at a time.
        click(&mut view, 2, 17.0, 0.0, false);
        assert_eq!(view.selection(), Some(17..18));
        // A triple click selects the line with its CRLF.
        click(&mut view, 3, 2.0, 0.0, false);
        assert_eq!(view.selection(), Some(0..20));
        // Shift and a click extend from the anchor; the tab takes four cells.
        click(&mut view, 1, 0.0, 0.0, false);
        click(&mut view, 1, 6.0, 1.0, true);
        assert_eq!(view.selection(), Some(0..23));
        // A drag from the l of "line" to above the window keeps to the first
        // line.
        mouse(&mut view, MouseAction::Press { clicks: 1 }, 9.0, 1.0, false);
        mouse(&mut view, MouseAction::Drag, 3.0, -2.0, false);
        assert_eq!((view.selection(), view.cursor), (Some(3..26), 3));
        mouse(&mut view, MouseAction::Release, 3.0, -2.0, false);
        // A drag after the release changes nothing.
        assert!(!mouse(&mut view, MouseAction::Drag, 0.0, 0.0, false));
        view.handle(
            &Event::Command(Command::SelectAll),
            &viewport(160),
            &mut TestPlatform::default(),
        );
        assert_eq!(view.selection(), Some(0..view.text.len_bytes()));
    }

    pub(super) fn command(view: &mut TextView, command: Command) -> bool {
        view.handle(
            &Event::Command(command),
            &viewport(160),
            &mut TestPlatform::default(),
        )
    }

    #[test]
    fn undo_takes_back_words_and_runs_of_backspace() {
        let mut view = TextView::new(Rope::from(""));
        for character in "ab cd".chars() {
            typed(&mut view, &character.to_string());
        }
        press_with(&mut view, Key::Backspace, false);
        press_with(&mut view, Key::Backspace, false);
        assert_eq!(view.text.to_string(), "ab ");
        // The two Backspaces are one step, "cd" another, "ab " the first.
        assert!(command(&mut view, Command::Undo));
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("ab cd", 5));
        command(&mut view, Command::Undo);
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("ab ", 3));
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "");
        assert!(!command(&mut view, Command::Undo));
        // Back to the text the view started with, it counts as unchanged.
        assert!(!view.modified);
        command(&mut view, Command::Redo);
        assert_eq!(view.text.to_string(), "ab ");
        assert!(view.modified);
    }

    #[test]
    fn undo_restores_a_replaced_selection_and_a_move_ends_a_step() {
        let mut view = TextView::new(Rope::from("one two"));
        press(&mut view, Key::End);
        for _ in 0..3 {
            press_with(&mut view, Key::Left, true);
        }
        typed(&mut view, "x");
        typed(&mut view, "y");
        assert_eq!(view.text.to_string(), "one xy");
        // Typing over the selection is one step with the letters after it.
        command(&mut view, Command::Undo);
        assert_eq!(
            (view.text.to_string().as_str(), view.selection()),
            ("one two", Some(4..7))
        );
        command(&mut view, Command::Redo);
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("one xy", 6));
        // A move between two letters makes two steps.
        press(&mut view, Key::Home);
        typed(&mut view, "a");
        press(&mut view, Key::End);
        typed(&mut view, "b");
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "aone xy");
        // Enter replacing a selection is one step too.
        press(&mut view, Key::Home);
        press_with(&mut view, Key::Right, true);
        press_with(&mut view, Key::Enter, false);
        assert_eq!(view.text.to_string(), "\none xy");
        command(&mut view, Command::Undo);
        assert_eq!(
            (view.text.to_string().as_str(), view.selection()),
            ("aone xy", Some(0..1))
        );
    }

    /// Runs `command` with `platform`, which keeps the clipboard between
    /// calls.
    pub(super) fn command_on(
        view: &mut TextView,
        command: Command,
        platform: &mut TestPlatform,
    ) -> bool {
        view.handle(&Event::Command(command), &viewport(160), platform)
    }

    #[test]
    fn copy_cut_and_paste_a_selection_in_the_file_line_ending() {
        let mut platform = TestPlatform::default();
        let mut view = TextView::new(Rope::from("one\r\ntwo"));
        view.line_ending = LineEnding::CrLf;
        // From the "e" down to column 2 of the next line: "e", the CRLF and
        // "tw", copied with a line feed.
        press(&mut view, Key::End);
        press_with(&mut view, Key::Left, false);
        press_with(&mut view, Key::Down, true);
        assert!(!command_on(&mut view, Command::Copy, &mut platform));
        assert_eq!(platform.clipboard.as_deref(), Some("e\ntw"));
        assert!(command_on(&mut view, Command::Cut, &mut platform));
        assert_eq!(view.text.to_string(), "ono");
        // Text from elsewhere with line feeds is pasted in CRLF.
        platform.clipboard = Some("x\ny\r\nz".to_owned());
        assert!(command_on(&mut view, Command::Paste, &mut platform));
        assert_eq!(view.text.to_string(), "onx\r\ny\r\nzo");
        // Paste is one step of undo.
        command_on(&mut view, Command::Undo, &mut platform);
        assert_eq!(view.text.to_string(), "ono");
    }

    #[test]
    fn copy_and_cut_without_a_selection_take_the_whole_line() {
        let mut platform = TestPlatform::default();
        let mut view = TextView::new(Rope::from("first\nsecond\nlast"));
        press(&mut view, Key::Down);
        press_with(&mut view, Key::Right, false);
        command_on(&mut view, Command::Copy, &mut platform);
        assert_eq!(platform.clipboard.as_deref(), Some("second\n"));
        // The copied line goes above the cursor's line; the cursor stays.
        press(&mut view, Key::Down);
        assert!(command_on(&mut view, Command::Paste, &mut platform));
        assert_eq!(view.text.to_string(), "first\nsecond\nsecond\nlast");
        assert_eq!(view.cursor, 21);
        // Cutting the last line takes the line ending before it.
        assert!(command_on(&mut view, Command::Cut, &mut platform));
        assert_eq!(view.text.to_string(), "first\nsecond\nsecond");
        assert_eq!(platform.clipboard.as_deref(), Some("last\n"));
        // Text that this view did not copy as a whole line goes to the cursor.
        platform.clipboard = Some("last\n".to_owned());
        view.clip.take();
        press(&mut view, Key::Home);
        command_on(&mut view, Command::Paste, &mut platform);
        assert_eq!(view.text.to_string(), "first\nsecond\nlast\nsecond");
    }

    #[test]
    fn tab_indents_and_shift_tab_unindents_the_selected_lines() {
        let mut view = TextView::new(Rope::from("a\n\n  b\nc"));
        view.choose_level(Level::Spaces(4));
        // From after the "a" to the start of the "c": the lines "a", the empty
        // one and "  b"; the line of "c" is not touched.
        view.anchor = Some(1);
        view.cursor = 7;
        assert!(press_with(&mut view, Key::Tab, false));
        assert_eq!(view.text.to_string(), "    a\n\n      b\nc");
        // The selection keeps its text, still up to the start of the "c".
        assert_eq!(view.selection(), Some(5..15));
        assert!(press_with(&mut view, Key::Tab, true));
        assert_eq!(view.text.to_string(), "a\n\n  b\nc");
        assert_eq!(view.selection(), Some(1..7));
        // Shift and Tab without a selection unindents the cursor's line by up
        // to four spaces; one undo takes back each shift.
        view.anchor = None;
        view.cursor = 5;
        assert!(press_with(&mut view, Key::Tab, true));
        assert_eq!(
            (view.text.to_string().as_str(), view.cursor),
            ("a\n\nb\nc", 3)
        );
        assert!(!press_with(&mut view, Key::Tab, true));
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "a\n\n  b\nc");
    }

    #[test]
    fn duplicate_delete_and_move_lines() {
        let mut view = TextView::new(Rope::from("one\r\ntwo\r\nthree"));
        view.line_ending = LineEnding::CrLf;
        press(&mut view, Key::Right);
        // Duplicate puts the copy below, with the cursor in the same place.
        assert!(command(&mut view, Command::DuplicateLine));
        assert_eq!(view.text.to_string(), "one\r\none\r\ntwo\r\nthree");
        assert_eq!(view.cursor, 6);
        // Moving down swaps with the next line and keeps the cursor on "one".
        assert!(command(&mut view, Command::MoveLineDown));
        assert_eq!(view.text.to_string(), "one\r\ntwo\r\none\r\nthree");
        assert_eq!(view.cursor, 11);
        // The last line moves up and takes a line ending; the one it passes
        // ends the text without one.
        press(&mut view, Key::Down);
        assert!(command(&mut view, Command::MoveLineUp));
        assert_eq!(view.text.to_string(), "one\r\ntwo\r\nthree\r\none");
        // And back down, where it again ends the text without a line ending.
        assert!(command(&mut view, Command::MoveLineDown));
        assert_eq!(view.text.to_string(), "one\r\ntwo\r\none\r\nthree");
        assert!(!command(&mut view, Command::MoveLineDown));
        // Deleting the last line takes the line ending before it; the cursor
        // keeps its column on the line above.
        view.text = Rope::from("one\r\ntwo\r\nthree");
        view.cursor = view.text.len_bytes() - 2;
        assert!(command(&mut view, Command::DeleteLine));
        assert_eq!(
            (view.text.to_string().as_str(), view.cursor),
            ("one\r\ntwo", 8)
        );
        // A selection over two lines deletes both; the next line moves up,
        // and the cursor keeps its column 1 on it.
        view.text = Rope::from("a\nb\nc\nd");
        view.anchor = Some(1);
        view.cursor = 3;
        assert!(command(&mut view, Command::DeleteLine));
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("c\nd", 1));
        // A selection is duplicated after itself, and the copy is selected.
        view.anchor = Some(0);
        view.cursor = 3;
        command(&mut view, Command::DuplicateLine);
        assert_eq!(view.text.to_string(), "c\ndc\nd");
        assert_eq!(view.selection(), Some(3..6));
        // Each command is one step of undo.
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "c\nd");
    }

    #[test]
    fn a_step_back_in_a_long_text_never_lands_inside_a_character() {
        // The cursor looks a fixed number of bytes back in a long line, and
        // the bracket at it in a long text; both may be inside a letter of
        // two bytes, which once ended the program.
        for shift in ["", "x"] {
            let text = format!("{}{shift})", "ä".repeat(50_000));
            let end = text.len();
            let mut view = TextView::new(Rope::from(text.as_str()));
            view.place_cursor(end, &viewport(160));
            assert_eq!(view.matching_brackets(), None);
            press(&mut view, Key::Left);
            assert_eq!(view.cursor, end - 1);
            press(&mut view, Key::Left);
            press(&mut view, Key::Backspace);
            press(&mut view, Key::Backspace);
            assert_eq!(view.text.len_bytes(), end - 4);
        }
    }

    #[test]
    fn the_cursor_passes_whole_clusters() {
        // "é" as e and a combining accent, a Chinese character, a Swiss flag
        // of two regional indicators, and x.
        let mut view = TextView::new(Rope::from("e\u{301}中🇨🇭x"));
        press(&mut view, Key::Right);
        assert_eq!(view.cursor, 3);
        press(&mut view, Key::Right);
        assert_eq!((view.cursor, view.column_of(view.cursor)), (6, 3));
        press(&mut view, Key::Right);
        assert_eq!(view.cursor, 14);
        // Backspace and Delete remove whole clusters.
        press(&mut view, Key::Backspace);
        assert_eq!(view.text.to_string(), "e\u{301}中x");
        press(&mut view, Key::Left);
        press(&mut view, Key::Left);
        assert_eq!(view.cursor, 0);
        press(&mut view, Key::Delete);
        assert_eq!(view.text.to_string(), "中x");
        // A cell in the left half of the wide character lies before it.
        assert_eq!(
            (view.byte_at_column(0, 1), view.byte_at_column(0, 2)),
            (0, 3)
        );
    }

    #[test]
    fn wide_characters_and_accents_are_drawn_in_their_cells() {
        let mut view = TextView::new(Rope::from("中a e\u{301}b🇨🇭x"));
        let frame = view.frame(&viewport(16));
        let placed: Vec<(char, f32)> = glyphs_of(&frame)
            .iter()
            .filter(|glyph| glyph.color == TEXT)
            .map(|glyph| (glyph.character, glyph.x))
            .collect();
        // Cells of 8 pixels after a margin and gutter of 40: the wide character
        // takes cells 0 and 1, the accent continues its e in the same cell,
        // and the b follows the one cell of "é"; the flag of two characters
        // takes two cells.
        assert_eq!(
            placed,
            vec![
                ('中', 40.0),
                ('a', 56.0),
                ('e', 72.0),
                ('\u{301}', 72.0),
                ('b', 80.0),
                ('🇨', 88.0),
                ('🇭', 88.0),
                ('x', 104.0)
            ]
        );
    }

    #[test]
    fn a_mark_that_finds_no_character_sits_on_a_space() {
        let drawn = |text: &str| -> Vec<(char, f32)> {
            let mut view = TextView::new(Rope::from(text));
            let frame = view.frame(&viewport(16));
            let glyphs = glyphs_of(&frame);
            let of_text = glyphs.iter().filter(|glyph| glyph.color == TEXT);
            of_text.map(|glyph| (glyph.character, glyph.x)).collect()
        };
        let alone = |x: f32| vec![(' ', x), ('\u{301}', x)];
        // At the start of a line, after a space, which is not drawn itself,
        // and after a tab, whose cluster nothing continues.
        assert_eq!(drawn("\u{301}"), alone(40.0));
        assert_eq!(drawn(" \u{301}"), alone(40.0));
        assert_eq!(drawn("\t\u{301}"), alone(40.0 + 4.0 * 8.0));
        // A skin tone has a look of its own, but not in the one cell of a
        // space.
        let tone = [(' ', 40.0), ('\u{1F3FD}', 40.0)];
        assert_eq!(drawn("\u{1F3FD}"), tone[1..]);
        assert_eq!(drawn(" \u{1F3FD}"), tone);
        // What only joins others shows nothing by itself.
        assert_eq!(drawn("\u{200D}"), alone(40.0)[..0]);
        // A selector belongs to the character that it is about.
        let heart = [('❤', 40.0), ('\u{FE0F}', 40.0)];
        assert_eq!(drawn("❤\u{FE0F}"), heart);
    }

    #[test]
    fn the_scroll_commands_leave_the_cursor_where_it_is() {
        // The test viewport of 160 pixels shows ten lines of 16.
        let text: String = (0..30).map(|line| format!("line {line}\n")).collect();
        let mut view = TextView::new(Rope::from(text.as_str()));
        press(&mut view, Key::Down);
        let cursor = view.cursor;
        assert!(command(&mut view, Command::ScrollToEnd));
        // 31 lines with the empty last one: the last page starts at line 21.
        assert_eq!((view.first_line(), view.cursor), (21, cursor));
        assert!(command(&mut view, Command::ScrollPageUp));
        assert_eq!(view.first_line(), 12);
        assert!(command(&mut view, Command::ScrollToStart));
        assert!(!command(&mut view, Command::ScrollToStart));
        assert!(command(&mut view, Command::ScrollPageDown));
        assert_eq!((view.first_line(), view.cursor), (9, cursor));
    }

    #[test]
    fn the_gutter_shows_the_line_numbers_right_aligned() {
        let text: String = (0..12).map(|line| format!("{line}\n")).collect();
        let mut view = TextView::new(Rope::from(text.as_str()));
        press(&mut view, Key::Down);
        let frame = view.frame(&viewport(160));
        let numbers: Vec<(char, f32, bool)> = glyphs_of(&frame)
            .iter()
            .filter(|glyph| glyph.color == LINE_NUMBER || glyph.color == CURRENT_LINE_NUMBER)
            .take(4)
            .map(|glyph| (glyph.character, glyph.x, glyph.color == CURRENT_LINE_NUMBER))
            .collect();
        // Two digits for 13 lines; the cursor's line 2 is brighter.
        assert_eq!(
            numbers,
            vec![
                ('1', 16.0, false),
                ('2', 16.0, true),
                ('3', 16.0, false),
                ('4', 16.0, false)
            ]
        );
        // Line 10, on the tenth row, takes both cells.
        let ten: Vec<(char, f32)> = glyphs_of(&frame)
            .iter()
            .filter(|glyph| (150.0..160.0).contains(&glyph.baseline) && glyph.color == LINE_NUMBER)
            .map(|glyph| (glyph.character, glyph.x))
            .collect();
        assert_eq!(ten, vec![('1', 8.0), ('0', 16.0)]);
    }

    #[test]
    fn brackets_close_step_over_and_surround() {
        let mut view = TextView::new(Rope::from("x y"));
        // Before a letter the bracket stays alone; before a space it closes.
        typed(&mut view, "(");
        assert_eq!(view.text.to_string(), "(x y");
        press(&mut view, Key::Right);
        typed(&mut view, "[");
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("(x[] y", 3));
        // Typing goes inside; the closing bracket steps over the inserted one.
        typed(&mut view, "a");
        typed(&mut view, "]");
        assert_eq!(
            (view.text.to_string().as_str(), view.cursor),
            ("(x[a] y", 5)
        );
        // Backspace in an empty inserted pair removes both brackets.
        typed(&mut view, "{");
        assert_eq!(view.text.to_string(), "(x[a]{} y");
        press_with(&mut view, Key::Backspace, false);
        assert_eq!(
            (view.text.to_string().as_str(), view.cursor),
            ("(x[a] y", 5)
        );
        // A typed closing bracket that the editor did not insert is typed.
        typed(&mut view, ")");
        typed(&mut view, ")");
        assert_eq!(view.text.to_string(), "(x[a])) y");
        // A bracket typed over a selection surrounds it, still selected.
        press(&mut view, Key::End);
        press_with(&mut view, Key::Left, true);
        typed(&mut view, "{");
        assert_eq!(
            (view.text.to_string().as_str(), view.selection()),
            ("(x[a])) {y}", Some(9..10))
        );
    }

    #[test]
    fn the_matching_bracket_and_selected_whitespace_are_shown() {
        let mut view = TextView::new(Rope::from("f(a [b]) c"));
        // Before "(" the cursor shows it and the ")" at 7.
        press(&mut view, Key::Right);
        assert_eq!(view.matching_brackets(), Some((1, 7)));
        // On ")" and "]" the match lies before.
        view.cursor = 7;
        assert_eq!(view.matching_brackets(), Some((7, 1)));
        view.cursor = 6;
        assert_eq!(view.matching_brackets(), Some((6, 4)));
        view.cursor = 10;
        assert_eq!(view.matching_brackets(), None);
        let frame = view.frame(&viewport(160));
        assert!(!quads_of(&frame).iter().any(|quad| quad.color == MATCH));
        view.cursor = 1;
        let frame = view.frame(&viewport(160));
        let marks: Vec<f32> = quads_of(&frame)
            .iter()
            .filter(|quad| quad.color == MATCH)
            .map(|quad| quad.rect.x)
            .collect();
        assert_eq!(marks, vec![48.0, 96.0]);
        // Inside a selection, spaces show as dots; outside they stay empty.
        view.anchor = Some(0);
        view.cursor = 5;
        let frame = view.frame(&viewport(160));
        let marks: Vec<(char, f32)> = glyphs_of(&frame)
            .iter()
            .filter(|glyph| glyph.color == WHITESPACE)
            .map(|glyph| (glyph.character, glyph.x))
            .collect();
        assert_eq!(marks, vec![('\u{B7}', 64.0)]);
    }

    #[test]
    fn the_selection_is_drawn_behind_the_text() {
        let mut view = TextView::new(Rope::from("ab\ncd"));
        click(&mut view, 1, 1.0, 0.0, false);
        click(&mut view, 1, 1.0, 1.0, true);
        let frame = view.frame(&viewport(160));
        let marks: Vec<(f32, f32, f32)> = quads_of(&frame)
            .iter()
            .filter(|quad| quad.color == SELECTION)
            .map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width))
            .collect();
        // From b to the end of the first line, one more cell for its line
        // feed, then the c of the second line.
        assert_eq!(marks, vec![(48.0, 0.0, 16.0), (40.0, 16.0, 8.0)]);
    }

    #[test]
    fn draws_the_visible_lines_in_their_cells() {
        let mut view = TextView::new(Rope::from("ab\r\n\tc d\nlast"));
        let frame = view.frame(&viewport(24));
        let placed: Vec<(char, f32, f32)> = glyphs_of(&frame)
            .iter()
            .filter(|glyph| glyph.color == TEXT)
            .map(|glyph| (glyph.character, glyph.x, glyph.baseline))
            .collect();
        // One whole line and the next one partly fit; the CR is not drawn; the
        // tab moves c to column 4, and the space after it takes one cell.
        assert_eq!(
            placed,
            vec![
                ('a', 40.0, 12.0),
                ('b', 48.0, 12.0),
                ('c', 72.0, 28.0),
                ('d', 88.0, 28.0),
            ]
        );
        // The current line and the cursor bar at the start of the text.
        let quads = quads_of(&frame);
        assert_eq!(quads.len(), 2);
        assert_eq!(quads[1].rect.x, 40.0);
    }

    #[test]
    fn the_cursor_passes_a_crlf_as_one() {
        let mut view = TextView::new(Rope::from("ab\r\ncd"));
        view.cursor = 2;
        press(&mut view, Key::Right);
        assert_eq!(view.cursor, 4);
        press(&mut view, Key::Left);
        assert_eq!(view.cursor, 2);
        press(&mut view, Key::Delete);
        assert_eq!(view.text.to_string(), "abcd");
        view.text = Rope::from("ab\r\ncd");
        view.cursor = 4;
        press(&mut view, Key::Backspace);
        assert_eq!((view.text.to_string().as_str(), view.cursor), ("abcd", 2));
    }

    #[test]
    fn up_and_down_keep_the_column() {
        let mut view = TextView::new(Rope::from("abcdef\nab\n\tx"));
        view.cursor = 5;
        press(&mut view, Key::Down);
        assert_eq!(view.cursor, 9, "end of the short line");
        press(&mut view, Key::Down);
        assert_eq!(
            view.cursor, 12,
            "after x, which follows the tab in column 4"
        );
        press(&mut view, Key::Up);
        press(&mut view, Key::Up);
        assert_eq!(view.cursor, 5, "back at column 5");
    }

    #[test]
    fn home_goes_to_the_text_then_to_the_start() {
        let mut view = TextView::new(Rope::from("    let x;"));
        press(&mut view, Key::End);
        assert_eq!(view.cursor, 10);
        press(&mut view, Key::Home);
        assert_eq!(view.cursor, 4);
        press(&mut view, Key::Home);
        assert_eq!(view.cursor, 0);
    }

    #[test]
    fn typing_enter_and_tab() {
        let mut view = TextView::new(Rope::from("    a\r\nb"));
        view.line_ending = LineEnding::CrLf;
        view.cursor = 5;
        typed(&mut view, "ü\u{7}");
        press(&mut view, Key::Enter);
        press(&mut view, Key::Tab);
        typed(&mut view, "c");
        assert_eq!(view.text.to_string(), "    aü\r\n        c\r\nb");
    }

    #[test]
    fn the_page_keys_and_the_wheel_move_by_lines() {
        let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
        let mut view = TextView::new(Rope::from(text.as_str()));
        press(&mut view, Key::PageDown);
        // A window of 160 pixels shows ten lines; a page moves by nine, and
        // the line above the cursor stays in sight.
        assert_eq!(view.text.byte_to_line(view.cursor), 9);
        assert_eq!(view.first_line(), 8);
        view.handle(
            &turn(3.0, 0.0, 0.0),
            &viewport(160),
            &mut TestPlatform::default(),
        );
        assert_eq!(view.first_line(), 11);
        press(&mut view, Key::PageUp);
        assert_eq!(view.text.byte_to_line(view.cursor), 0);
    }
}
