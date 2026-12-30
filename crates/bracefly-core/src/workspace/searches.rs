//! The remembered searches: per folder the queries, the replacements and the
//! file patterns used last, with the options of the last search, for the search
//! in the file and the folder search alike. The session keeps them.
//!
//! A text is remembered when it is used: by going to a match, replacing,
//! opening a result or closing the bar or the panel, not while it is typed.
//! Alt+Down (⌥ ↓) in a field, or the button at its left end, opens the list
//! of what the field had before; Up, Down and the Page keys choose there,
//! Enter or a click takes the text and searches for it. The first search in
//! a window starts with the options and the query of the last one in its
//! folder.

use std::path::{Path, PathBuf};

use super::bars::List;
use super::fields::contains;
use super::overlay::{self, Choice, Places, row_height, text_in_row};
use super::search::Options;
use super::{Keys, Workspace, label};
use crate::access::{Part, Role};
use crate::frame::{Layer, Rect, Viewport};
use crate::ui::{Command, Event, Key, Modifiers, MouseAction, Platform};

/// The most texts of a kind that a folder keeps.
const KEPT: usize = 100;
/// The longest text that is kept, in characters.
const LONGEST: usize = 1_000;
/// The most folders whose searches are kept.
pub(super) const FOLDERS: usize = 50;
/// What stands for a line feed in the list, a return sign that the font has.
const LINE_FEED: char = '\u{23CE}';

/// What a remembered text was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The query of a search.
    Query,
    /// The replacement.
    Replacement,
    /// The file patterns of the folder search.
    Patterns,
}

/// What is remembered of the searches in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Searches {
    /// The folder; none for the windows without one, which share theirs.
    pub(super) folder: Option<PathBuf>,
    /// The texts of each kind, the one used last first.
    pub(super) queries: Vec<String>,
    pub(super) replacements: Vec<String>,
    pub(super) patterns: Vec<String>,
    /// The options of the last search.
    pub(super) options: Options,
    pub(super) preserve_case: bool,
}

impl Searches {
    /// The texts of `kind`, the one used last first.
    pub(super) fn texts(&self, kind: Kind) -> &[String] {
        match kind {
            Kind::Query => &self.queries,
            Kind::Replacement => &self.replacements,
            Kind::Patterns => &self.patterns,
        }
    }

    /// Puts `text` in front of the texts of `kind`, where each stands once;
    /// an empty text and one that is too long are not kept.
    pub(super) fn add(&mut self, kind: Kind, text: &str) {
        if text.is_empty() || text.chars().nth(LONGEST).is_some() {
            return;
        }
        let texts = match kind {
            Kind::Query => &mut self.queries,
            Kind::Replacement => &mut self.replacements,
            Kind::Patterns => &mut self.patterns,
        };
        if texts.first().is_some_and(|first| first == text) {
            return;
        }
        texts.retain(|known| known != text);
        texts.insert(0, text.to_owned());
        texts.truncate(KEPT);
    }

    /// Whether these are the searches in `folder`; both systems compare
    /// names without regard to case.
    fn is_of(&self, folder: Option<&Path>) -> bool {
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        self.folder.as_deref().map(key) == folder.map(key)
    }
}

/// The searches in `folder` among `all`.
pub(super) fn of_folder<'a>(all: &'a [Searches], folder: Option<&Path>) -> Option<&'a Searches> {
    all.iter().find(|searches| searches.is_of(folder))
}

/// Notes a search in `folder` with `change` and puts the folder in front of
/// the others; returns whether anything changed.
pub(super) fn note(
    all: &mut Vec<Searches>,
    folder: Option<&Path>,
    change: impl FnOnce(&mut Searches),
) -> bool {
    let index = all.iter().position(|searches| searches.is_of(folder));
    let before = index.map(|index| all.remove(index));
    let mut searches = before.clone().unwrap_or_else(|| Searches {
        folder: folder.map(Path::to_path_buf),
        ..Searches::default()
    });
    change(&mut searches);
    let changed = index != Some(0) || before.as_ref() != Some(&searches);
    all.insert(0, searches);
    all.truncate(FOLDERS);
    changed
}

/// A field that remembers its texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Source {
    pub(super) kind: Kind,
    /// Whether the field is in the panel of the folder search and not in
    /// the search bar.
    pub(super) in_panel: bool,
}

/// The list of what a field had before, while it is open.
#[derive(Debug)]
pub(super) struct Recall {
    source: Source,
    texts: Vec<String>,
    choice: Choice,
}

impl Workspace {
    /// The folder whose searches the window remembers.
    fn search_folder(&self) -> Option<&Path> {
        self.tree.as_ref().map(|tree| tree.root.as_path())
    }

    /// Remembers `texts` as used now with `options` and, from the search in
    /// the file, Preserve Case.
    pub(super) fn remember_searches(
        &self,
        texts: &[(Kind, &str)],
        options: Options,
        preserve_case: Option<bool>,
    ) {
        self.editor
            .borrow_mut()
            .note_search(self.search_folder(), |searches| {
                for (kind, text) in texts {
                    searches.add(*kind, text);
                }
                searches.options = options;
                if let Some(preserve_case) = preserve_case {
                    searches.preserve_case = preserve_case;
                }
            });
    }

    /// Remembers what the open bar and the open panel hold, when the window
    /// closes.
    pub(super) fn remember_open_searches(&self) {
        self.remember_open_bar();
        self.remember_open_panel();
    }

    /// Brings back the last search in the window's folder, its query with
    /// the options, before the first search in the window.
    pub(super) fn bring_back_search(&mut self) {
        if std::mem::replace(&mut self.search_brought_back, true) || !self.search.is_unused() {
            return;
        }
        let folder = self.tree.as_ref().map(|tree| tree.root.as_path());
        if let Some(searches) = of_folder(&self.editor.borrow().searches, folder) {
            self.search.bring_back(searches);
        }
    }

    /// Opens the list of what the field `source` had before. It starts at
    /// the first text that the field does not hold now.
    pub(super) fn open_recall(&mut self, source: Source) -> bool {
        let now = if source.in_panel {
            self.panel_text(source.kind)
        } else {
            self.bar_text(source.kind)
        };
        let texts = of_folder(&self.editor.borrow().searches, self.search_folder())
            .map(|searches| searches.texts(source.kind).to_vec())
            .unwrap_or_default();
        let chosen = texts.iter().position(|text| *text != now).unwrap_or(0);
        self.recall = Some(Recall {
            source,
            texts,
            choice: Choice::of(chosen),
        });
        true
    }

    /// The box and the button of the field that the open list belongs to, in
    /// the window; `None` when it is gone.
    fn recall_field(&self, viewport: &Viewport) -> Option<(Rect, Rect)> {
        let source = self.recall.as_ref()?.source;
        if source.in_panel {
            self.panel_field(source.kind, viewport)
        } else {
            self.bar_field(source.kind, viewport)
        }
    }

    /// The places of the open list: below its field, or above it where there
    /// is more room and below too little.
    fn recall_places(&self, viewport: &Viewport) -> Option<(Places, Rect)> {
        let recall = self.recall.as_ref()?;
        let (field, button) = self.recall_field(viewport)?;
        let window = viewport.area().height;
        // An empty list says so in one row.
        let count = recall.texts.len().max(1);
        let places = Places::beside(&field, count, (0.0, window), viewport);
        Some((places, button))
    }

    /// An event while the list is open: Up, Down and the Page keys choose,
    /// Enter and a click on a row take the text, Escape, the key that opened
    /// the list, its button and the other buttons of the mouse over it only
    /// close it. Everything else that the user does closes it and goes on as
    /// usual, as `None` says.
    pub(super) fn recall_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        // What comes from elsewhere leaves the list open.
        if !event.is_input() {
            return None;
        }
        let places = self.recall_places(viewport);
        let mut recall = self.recall.take()?;
        // Without its field, as after the bar closed, the list is gone.
        let (places, button) = places?;
        let (count, shown) = (recall.texts.len(), places.rows);
        recall.choice.settle(count, shown);
        let key = match event {
            Event::Key { key, modifiers } => {
                if is_recall_key(*key, *modifiers) {
                    return Some(true);
                }
                *key
            }
            // The Page keys of macOS come as commands of the text.
            Event::Command(Command::ScrollPageUp) => Key::PageUp,
            Event::Command(Command::ScrollPageDown) => Key::PageDown,
            Event::Command(Command::ShrinkSelection) if platform.has_keys_of_macos() => {
                return Some(true);
            }
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => {
                if places.contains(*x, *y) {
                    self.pressed_in_box = true;
                    if let Some(row) = places.row_at(*y, viewport)
                        && let Some(text) = recall.texts.get(recall.choice.first + row)
                    {
                        self.take_recalled(recall.source, text, viewport, platform);
                    }
                    return Some(true);
                }
                return contains(&button, *x, *y).then_some(true);
            }
            Event::ContextMenu(Some((x, y))) | Event::MiddlePress { x, y }
                if places.contains(*x, *y) =>
            {
                return Some(true);
            }
            Event::Scroll { wheel, x, y } if places.contains(*x, *y) => {
                let rows = wheel.rows(shown, row_height(viewport));
                let moved = recall.choice.scroll(rows, count, shown);
                self.recall = Some(recall);
                return Some(moved);
            }
            // The wheel beside it leaves the list open, and so does a drag
            // that began elsewhere.
            Event::Scroll { .. } | Event::Mouse { .. } => {
                self.recall = Some(recall);
                return None;
            }
            _ => return None,
        };
        if key == Key::Enter {
            if let Some(text) = recall.texts.get(recall.choice.chosen) {
                self.take_recalled(recall.source, text, viewport, platform);
            }
            return Some(true);
        }
        if key == Key::Escape {
            return Some(true);
        }
        let moved = recall.choice.key(key, count, shown);
        if moved {
            self.recall = Some(recall);
        }
        moved.then_some(true)
    }

    /// Puts `text` into the field `source` and searches for it.
    fn take_recalled(
        &mut self,
        source: Source,
        text: &str,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        if source.in_panel {
            self.keys = Keys::Lower;
            self.take_in_panel(source.kind, text, platform);
        } else {
            self.keys = Keys::Text;
            self.take_in_bar(source.kind, text, viewport);
        }
    }

    /// Where the open list lies in the window.
    pub(super) fn recall_area(&self, viewport: &Viewport) -> Option<Rect> {
        let (places, _) = self.recall_places(viewport)?;
        Some(places.area())
    }

    /// The open list with its scroll bar.
    pub(super) fn recall_list(&self, viewport: &Viewport) -> Option<List> {
        let recall = self.recall.as_ref()?;
        let (places, _) = self.recall_places(viewport)?;
        Some(places.list(recall.choice, recall.texts.len(), viewport))
    }

    /// The first row that the open list shows.
    pub(super) fn recall_first(&self) -> Option<usize> {
        self.recall.as_ref().map(|recall| recall.choice.first)
    }

    /// Scrolls the open list to the row nearest to `place`; returns whether
    /// it moved.
    pub(super) fn scroll_recall_to(&mut self, place: f64, viewport: &Viewport) -> bool {
        let shown = self
            .recall_places(viewport)
            .map_or(0, |(places, _)| places.rows);
        self.recall.as_mut().is_some_and(|recall| {
            let count = recall.texts.len();
            recall.choice.go(place, count, shown)
        })
    }

    /// Draws the open list into `layer`, above the window.
    pub(super) fn draw_recall(&self, viewport: &Viewport, layer: &mut Layer) {
        let (Some(recall), Some((places, button))) = (&self.recall, self.recall_places(viewport))
        else {
            return;
        };
        let palette = viewport.palette();
        overlay::draw_frame(&places, viewport, layer);
        // The texts stand below the text of the field.
        let left = button.x + button.width;
        let right = places.rows_end(viewport);
        let baseline = |row| places.row_top(row, viewport) + text_in_row(viewport);
        let name = self.word("Recent Entries", "Frühere Einträge");
        let mut told = Part::new(Role::List, name, places.area()).keyed("recall");
        let area = |row| Rect {
            y: places.row_top(row, viewport),
            height: row_height(viewport),
            ..places.area()
        };
        if recall.texts.is_empty() {
            let nothing = self
                .language
                .pick("No recent entries", "Keine früheren Einträge");
            if viewport.describes {
                let own = Part::new(Role::Label, nothing.as_ref(), area(0)).live();
                layer.parts.push(told.with([own]));
            }
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                &nothing,
                left,
                baseline(0),
                palette.dim,
                right,
            );
            return;
        }
        let mut choice = recall.choice;
        choice.settle(recall.texts.len(), places.rows);
        let first = choice.first;
        for (row, text) in recall
            .texts
            .iter()
            .skip(first)
            .take(places.rows)
            .enumerate()
        {
            let is_chosen = first + row == choice.chosen;
            if is_chosen {
                overlay::draw_chosen(&places, row, viewport, layer);
            }
            if viewport.describes {
                let own = one_line(text, ROW_CHARACTERS);
                let own = Part::new(Role::ListItem, own, area(row)).keyed(first + row);
                let own = own.placed(first + row, recall.texts.len());
                told.parts.push(own.active(is_chosen));
            }
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                &one_line(text, ROW_CHARACTERS),
                left,
                baseline(row),
                palette.name,
                right,
            );
        }
        if viewport.describes {
            layer.parts.push(told);
        }
    }
}

/// The most characters of a text that a row of the list looks at; the widest
/// list has fewer cells.
const ROW_CHARACTERS: usize = 200;

/// At most `most` characters of `text` in one line, its line feeds as return
/// signs, with an ellipsis for the rest.
pub(super) fn one_line(text: &str, most: usize) -> String {
    let mut characters = text.chars();
    let mut line: String = characters
        .by_ref()
        .take(most)
        .map(|character| {
            if character == '\n' {
                LINE_FEED
            } else {
                character
            }
        })
        .collect();
    if characters.next().is_some() {
        line.push('\u{2026}');
    }
    line
}

/// Whether `key` opens the list of what a field had before: Alt+Down.
pub(super) const fn is_recall_key(key: Key, modifiers: Modifiers) -> bool {
    matches!(key, Key::Down) && modifiers.alt && !modifiers.control && !modifiers.shift
}

#[cfg(test)]
mod tests;
