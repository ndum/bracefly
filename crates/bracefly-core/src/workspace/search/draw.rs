//! How the search bar looks: where its fields, toggles and buttons are, what
//! the counter and the note say, and the drawing. The query's row holds its
//! field with the toggles inside, the counter, the arrows, the note and the
//! cross; the row below it, while Replace is open, the replacement's field with
//! Preserve Case inside and the buttons Replace, Replace All and Exclude.

use super::bar::{LIMIT, holds};
use super::{Bar, Focus, Note, Search};
use crate::access::{Part, Role};
use crate::frame::{Frame, Layer, Rect, Viewport};
use crate::ui::{Command, Language};
use crate::view::TextView;
use crate::workspace::fields::{
    CLOSE, FieldPlaces, OPTIONS, SHOWN_LINES, describe_toggle, draw_toggle, push,
};
use crate::workspace::replace_row::{ReplacePlaces, Shown, widest_field};
use crate::workspace::sides::Island;
use crate::workspace::{Workspace, label};

/// The width of the counter, in cells.
const COUNTER_CELLS: f32 = 12.0;
/// The label of the toggle In Selection, after those that [`OPTIONS`]
/// names.
const SCOPE_LABEL: &str = "[\u{2261}]";
/// The arrows to the previous and the next match.
const PREVIOUS: char = '\u{2191}';
const NEXT: char = '\u{2193}';

/// The labels of the toggles: Match Case, Words, Regex and In Selection.
const fn toggle_labels() -> [&'static str; 4] {
    let [(_, case), (_, words), (_, regex)] = OPTIONS;
    [case, words, regex, SCOPE_LABEL]
}

/// Where the parts of the bar are, in physical pixels from its top left
/// corner.
pub(super) struct Places {
    pub(super) height: f32,
    pub(super) query: FieldPlaces,
    /// The toggles Match Case, Words, Regex and In Selection.
    pub(super) toggles: [Rect; 4],
    counter_left: f32,
    pub(super) previous: Rect,
    pub(super) next: Rect,
    pub(super) note_left: f32,
    pub(super) close: Rect,
    /// The row of Replace, while it is open.
    pub(super) replace: Option<ReplacePlaces>,
}

/// What the row of Replace needs to find its places: the lines that its
/// field shows, and the language of its buttons.
#[derive(Clone, Copy)]
pub(super) struct ReplaceRow {
    pub(super) lines: usize,
    pub(super) language: Language,
}

impl Places {
    /// The places of a bar that shows `lines` lines of its query, with the
    /// row `replace` while Replace is open, across `viewport`.
    pub(super) fn new(viewport: &Viewport, lines: usize, replace: Option<ReplaceRow>) -> Self {
        let font = viewport.interface;
        let cell = font.cell_width;
        let line = font.line_height;
        let width = viewport.area().width;
        let base = Workspace::bar_height(viewport);
        // The space above and below a field, and inside it around the text.
        let pad = ((base - line) / 4.0).round();
        let text_top = ((base - line) / 2.0).round();
        let inner = (4.0 * viewport.scale).round();
        // The counter, the arrows and the cross take the rest of the query's
        // row, the buttons that of the row of Replace.
        let widest = replace.map_or(f32::MAX, |row| widest_field(width, row.language, viewport));
        let rest = width - cell - (COUNTER_CELLS + 10.0) * cell;
        let field_width = (width * 0.5)
            .clamp(36.0 * cell, 72.0 * cell)
            .min(widest)
            .min(rest)
            .max(16.0 * cell)
            .round();
        let field = |top: f32, lines: usize| -> Rect {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let text = lines.max(1) as f32 * line;
            Rect {
                x: cell,
                y: top,
                width: field_width,
                height: text + 2.0 * (text_top - pad),
            }
        };
        let query = field(pad, lines);
        let mut right = query.x + query.width - inner;
        let toggle = |right: &mut f32, label: &str, top: f32| -> Rect {
            let width = (label::width(&font, label) + 1.0) * cell;
            *right -= width;
            Rect {
                x: right.round(),
                y: top,
                width: width.round(),
                height: line,
            }
        };
        let mut toggles = [query; 4];
        for (rect, label) in toggles.iter_mut().zip(toggle_labels()).rev() {
            *rect = toggle(&mut right, label, text_top);
        }
        let counter_left = query.x + query.width + cell;
        let previous = Rect {
            x: (counter_left + COUNTER_CELLS * cell).round(),
            y: text_top,
            width: 2.0 * cell,
            height: line,
        };
        let next = Rect {
            x: previous.x + previous.width,
            ..previous
        };
        let close = Rect {
            x: (width - 3.0 * cell).round(),
            ..previous
        };
        let mut height = query.y + query.height + pad;
        let replace = replace.map(|row| {
            let field = field(height, row.lines);
            let row_top = field.y + text_top - pad;
            height = field.y + field.height + pad;
            let beside = (counter_left, width);
            ReplacePlaces::new(field, row_top, beside, row.language, viewport)
        });
        Self {
            height,
            query: FieldPlaces::new(query, text_top, toggles[0].x, viewport),
            toggles,
            counter_left,
            previous,
            next,
            note_left: next.x + next.width + cell,
            close,
            replace,
        }
    }
}

impl Bar {
    /// The counter and whether it says that nothing was found: "3/17" with a
    /// current match, "17 results" without one, "10000+" beyond the limit, and
    /// an ellipsis when it takes a while to find those of a large text.
    pub(super) fn counter(
        &self,
        view: &TextView,
        search: &Search,
        language: Language,
    ) -> (String, bool) {
        let failed = self.pattern.error.is_some();
        if search.input.is_empty() || failed {
            return (String::new(), failed);
        }
        let Some((list, current)) = self.shown(view) else {
            let text = if self.fading.is_some() {
                ""
            } else {
                "\u{2026}"
            };
            return (text.to_owned(), false);
        };
        if list.more {
            return (format!("{LIMIT}+"), false);
        }
        let count = list.matches.len();
        if count == 0 {
            let text = language.pick("No matches", "Keine Treffer").into_owned();
            return (text, true);
        }
        match current.and_then(|current| holds(&list.matches, &current)) {
            Some(index) => (format!("{}/{count}", index + 1), false),
            None => {
                let english = if count == 1 {
                    "1 match".to_owned()
                } else {
                    format!("{count} matches")
                };
                let german = format!("{count} Treffer");
                (language.pick(&english, &german).into_owned(), false)
            }
        }
    }

    /// What the bar says after its buttons, and whether it is an error: that
    /// of the pattern first, then that of the replacement. The notes are short,
    /// because a small window leaves them little more than twenty cells.
    pub(super) fn note_text(
        &self,
        view: &TextView,
        search: &Search,
        language: Language,
    ) -> Option<(String, bool)> {
        if let Some(error) = &self.pattern.error {
            return Some((error.message(language), true));
        }
        if self.replacing
            && let Err(error) = self.replacement(view, search)
        {
            return Some((error.message(language), true));
        }
        let (english, german) = match self.note.as_ref()? {
            Note::End { forward, key } => {
                let key = key
                    .clone()
                    .unwrap_or_else(|| if *forward { "F3" } else { "Shift+F3" }.to_owned());
                let from = if *forward { "Anfang" } else { "Ende" };
                (
                    format!("{key} wraps around."),
                    format!("{key} sucht ab {from}."),
                )
            }
            Note::NoSelection => (
                "Select text first.".to_owned(),
                "Zuerst Text auswählen.".to_owned(),
            ),
            Note::Replaced(1) => (
                "1 match replaced.".to_owned(),
                "1 Treffer ersetzt.".to_owned(),
            ),
            Note::Replaced(count) => (
                format!("{count} matches replaced."),
                format!("{count} Treffer ersetzt."),
            ),
        };
        Some((language.pick(&english, &german).into_owned(), false))
    }
}

impl Workspace {
    /// The places of the search bar across `island`; `None` while the tab there
    /// has none open.
    pub(super) fn search_places(&self, island: &Island) -> Option<Places> {
        let bar = self.tab_on(island.side)?.bar.as_ref()?;
        let lines = self.search.input.line_count().min(SHOWN_LINES);
        let replace = bar.replacing.then(|| ReplaceRow {
            lines: self.search.replacement.line_count().min(SHOWN_LINES),
            language: self.language,
        });
        Some(Places::new(&island.viewport, lines, replace))
    }

    /// Whether the point `(x, y)` of the window is over the text of a field of
    /// a search bar.
    pub(in crate::workspace) fn is_over_bar_text(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> bool {
        let island = self.island_at(x, viewport);
        let Some(places) = self.search_places(&island) else {
            return false;
        };
        let (x, y) = (x - island.left, y - self.search_top(&island));
        let replace = places.replace.as_ref().map(|replace| &replace.field);
        [Some(&places.query), replace]
            .into_iter()
            .flatten()
            .any(|field| field.is_over_text(x, y))
    }

    /// The buttons of the bar, how many matches there are and what else it says, for
    /// whoever reads it aloud. `line` is the one that the search went to.
    fn describe_buttons(
        &self,
        places: &Places,
        top: f32,
        (counter, failed, line): (&str, bool, &str),
        note: Option<(&str, bool)>,
        layer: &mut Layer,
    ) {
        let at = |x: f32, width: f32| Rect {
            x,
            y: top + places.previous.y,
            width,
            height: places.previous.height,
        };
        let count = at(places.counter_left, places.previous.x - places.counter_left);
        let count = Part::new(Role::Label, counter, count).keyed("counter");
        layer.parts.push(count.about(line).wrong(failed).live());
        let (previous, next) = (Command::FindPrevious, Command::FindNext);
        for (rect, name, keys) in [
            (
                places.previous,
                self.name_of(previous),
                self.keys_of(previous),
            ),
            (places.next, self.name_of(next), self.keys_of(next)),
            (places.close, self.word("Close", "Schließen"), ""),
        ] {
            let own = Part::new(Role::Button, name, at(rect.x, rect.width));
            layer.parts.push(own.unnamed(keys));
        }
        if let Some((note, error)) = note {
            let area = at(places.note_left, places.close.x - places.note_left);
            let own = Part::new(Role::Label, note, area).keyed("note");
            layer.parts.push(own.wrong(error).live());
        }
    }

    /// Draws the search bar of the tab on `island`, if it has one, below the
    /// bar about the file.
    pub(in crate::workspace) fn draw_search(&self, island: &Island, frame: &mut Frame) {
        let Some(places) = self.search_places(island) else {
            return;
        };
        let Some(tab) = self.tab_on(island.side) else {
            return;
        };
        let (viewport, top) = (&island.viewport, self.search_top(island));
        let Some(bar) = &tab.bar else {
            return;
        };
        let doc = tab.doc();
        let view = &doc.view;
        let search = &self.search;
        let palette = viewport.palette();
        let font = viewport.interface;
        let cell = font.cell_width;
        let width = viewport.area().width;
        let thin = viewport.scale.round().max(1.0);
        let mut layer = Layer::default();
        let layer = &mut layer;
        // A line parts it from the text.
        let foot = Rect {
            x: 0.0,
            y: places.height - thin,
            width,
            height: thin,
        };
        push(layer, top, foot, palette.border);
        let (counter, failed) = bar.counter(view, search, self.language);
        // The field with the keys, unless something else took them.
        let focus = if self.has_keys_on(island.side) {
            bar.focus
        } else {
            Focus::Text
        };
        let edge = |failed: bool, keys: bool| {
            if failed {
                palette.failed
            } else if keys {
                palette.accent
            } else {
                palette.field_line
            }
        };
        let baseline = |row: f32| top + row + font.ascent;
        let keys = focus == Focus::Query;
        places.query.draw(
            &search.input,
            keys,
            edge(failed, keys),
            viewport,
            top,
            layer,
        );
        let name = self.language.pick("Search", "Suchen");
        if search.input.is_empty() {
            places.query.text.draw_hint(&name, viewport, top, layer);
        }
        let own = (&search.input, keys);
        let place = (viewport, top);
        places
            .query
            .describe(&name, own, self.language, place, layer);
        let on = [
            search.options.case,
            search.options.words,
            search.options.regex,
            bar.scope.is_some(),
        ];
        for ((rect, label), on) in places.toggles.iter().zip(toggle_labels()).zip(on) {
            draw_toggle(rect, label, on, viewport, top, layer);
        }
        let [case, words, regex] = OPTIONS.map(|(command, _)| command);
        let commands = [case, words, regex, Command::ToggleInSelection];
        for ((rect, command), on) in places.toggles.iter().zip(commands).zip(on) {
            let own = (command, self.keys_of(command));
            describe_toggle(rect, own, on, self.language, place, layer);
        }
        let row = baseline(places.query.text.top);
        let counter_color = if failed {
            palette.failed
        } else {
            palette.secondary
        };
        let limit = places.previous.x;
        label::put(
            &mut layer.glyphs,
            &viewport.interface,
            &counter,
            places.counter_left,
            row,
            counter_color,
            limit,
        );
        let note = bar.note_text(view, search, self.language);
        if viewport.describes {
            let line = bar.current_line(view).unwrap_or_default();
            let note = note.as_ref().map(|(note, error)| (&**note, *error));
            self.describe_buttons(&places, top, (&counter, failed, &line), note, layer);
        }
        for (rect, character, color) in [
            (places.previous, PREVIOUS, palette.secondary),
            (places.next, NEXT, palette.secondary),
            (places.close, CLOSE, palette.dim),
        ] {
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                character.encode_utf8(&mut [0; 4]),
                rect.x + cell / 2.0,
                row,
                color,
                rect.x + rect.width,
            );
        }
        if let Some((note, error)) = note {
            let color = if error { palette.failed } else { palette.dim };
            let limit = places.close.x;
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                &label::fitted(&font, &note, (limit - places.note_left) / cell),
                places.note_left,
                row,
                color,
                limit,
            );
        }
        if let Some(replace) = &places.replace {
            let keys = focus == Focus::Replacement;
            let is_valid = bar.pattern.error.is_none();
            let failed = is_valid && bar.replacement(view, search).is_err();
            let shown = Shown {
                input: &search.replacement,
                edge: edge(failed, keys),
                keys,
                preserve_case: search.preserve_case,
                preserve_keys: self.keys_of(Command::TogglePreserveCase),
                excluded: bar.current_is_excluded(view),
                language: self.language,
            };
            replace.draw(&shown, viewport, top, layer);
        }
        if viewport.describes {
            let area = Rect {
                x: 0.0,
                y: top,
                width,
                height: places.height,
            };
            let name = self.word("Find", "Suchen");
            let parts = std::mem::take(&mut layer.parts);
            layer
                .parts
                .push(Part::new(Role::Group, name, area).keyed("find").with(parts));
        }
        frame.append(layer);
    }
}
