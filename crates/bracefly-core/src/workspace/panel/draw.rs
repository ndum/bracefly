//! How the panel of the folder search looks: where its parts are, what the line
//! below the fields says, and the drawing of the list.

use super::results::{Results, Row};
use super::{Focus, Panel};
use crate::access::{Part, Role};
use crate::folder_search::{LIMIT, Line, Reason};
use crate::frame::{Chrome, Color, Frame, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::Command;
use crate::ui::Language;
use crate::workspace::bars::List;
use crate::workspace::closing::Goes;
use crate::workspace::describing::{joined, or_empty};
use crate::workspace::edges::Edge;
use crate::workspace::fields::{
    CLOSE, FieldPlaces, OPTIONS, SHOWN_LINES, describe_toggle, draw_toggle, push,
};
use crate::workspace::lower::Lower;
use crate::workspace::overlay::{beside_icon, row_height, text_in_row};
use crate::workspace::replace_row::{ReplacePlaces, Shown, widest_field};
use crate::workspace::replacings::{Action, either, files_in, matches_in};
use crate::workspace::{Workspace, label};

/// The rows that the list has at least, where the window is high enough,
/// while the fields have a line each.
const LEAST_ROWS: usize = 5;
/// The rows that fields of several lines leave it, and the least that the
/// user can give it.
const KEPT_ROWS: usize = 3;
/// What a panel whose height the user chose leaves for the text, in lines.
const KEPT_LINES: f32 = 3.0;
/// The part of the width for the query; the patterns take the rest.
const QUERY_PART: f32 = 0.6;
/// The widths of the two fields, in cells, at most.
const QUERY_CELLS: f32 = 72.0;
const PATTERNS_CELLS: f32 = 48.0;
/// The width of the panel at least, in cells; a narrower window does not
/// show it.
const LEAST_CELLS: f32 = 12.0;
/// What stands before a line that the list shows from its middle.
const CUT: char = '\u{2026}';

/// Where the parts of the panel are, in physical pixels from its top left
/// corner.
pub(super) struct Places {
    /// The top of the panel in the window.
    pub(super) top: f32,
    pub(super) height: f32,
    pub(super) query: FieldPlaces,
    /// The toggles Match Case, Words and Regex, where they have room.
    pub(super) toggles: Option<[Rect; 3]>,
    pub(super) patterns: FieldPlaces,
    /// The row of Replace, while it is open.
    pub(super) replace: Option<ReplacePlaces>,
    pub(super) close: Rect,
    /// The top of the line that says what was found.
    status_top: f32,
    /// The toggle for the ignored files, at the right end of that line,
    /// where it has room.
    pub(super) ignored: Option<Rect>,
    list_top: f32,
    /// How many rows the list shows.
    pub(super) rows: usize,
}

/// The label of the toggle for the ignored files.
fn ignored_label(language: Language) -> String {
    language
        .pick("Ignored Files", "Ignorierte Dateien")
        .into_owned()
}

/// How many lines the fields show that have `lines` and, while the row of
/// Replace is open, `replace` of them, with room for `room` lines after the
/// first one of each: the longer field gives way first.
fn shown_lines(
    mut lines: usize,
    mut replace: Option<usize>,
    room: usize,
) -> (usize, Option<usize>) {
    while lines + replace.unwrap_or(1) > 2 + room {
        match &mut replace {
            Some(replace) if *replace >= lines => *replace -= 1,
            _ => lines -= 1,
        }
    }
    (lines, replace)
}

impl Places {
    /// The places of a panel whose fields have `lines` lines, the field of the
    /// replacement `replace` of them while its row is open, `width` pixels wide
    /// at the bottom of the window `viewport`. It is as high as the user chose,
    /// but for [`KEPT_LINES`] of the text, or takes about a third of the
    /// window's height, at least [`LEAST_ROWS`] rows of results and at most
    /// half of the window. Fields of several lines take their room from the
    /// list, down to [`KEPT_ROWS`], then from the text, and show fewer lines
    /// where that is not enough. `None` in a window that is too small for the
    /// panel below the tabs.
    fn new(
        viewport: &Viewport,
        width: f32,
        lines: usize,
        replace: Option<usize>,
        chosen: Option<f32>,
        language: Language,
    ) -> Option<Self> {
        let font = viewport.interface;
        let cell = font.cell_width;
        let line = font.line_height;
        let window = viewport.area().height;
        let base = Workspace::bar_height(viewport);
        // The space above and below a field, as in the search bar.
        let pad = ((base - line) / 4.0).round();
        let text_top = ((base - line) / 2.0).round();
        // The height of a field with the space above it.
        let taken = |lines: usize| {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let text = lines.max(1) as f32 * line;
            text + 2.0 * text_top - pad
        };
        let head = |lines: usize, replace: Option<usize>| {
            let fields = taken(lines) + replace.map_or(0.0, taken) + pad;
            // The line that says what was found lies right below.
            (fields, fields + line + pad)
        };
        let row = row_height(viewport);
        let least = head(1, replace.map(|_| 1)).1 + viewport.chrome.inset;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small number of rows, not negative"
        )]
        let rows_in = |height: f32| ((height - least) / row).max(0.0) as usize;
        // The rows of the list, with the lines that the fields have after
        // their first ones.
        let more = lines + replace.unwrap_or(1) - 2;
        let kept = more + KEPT_ROWS;
        #[expect(clippy::cast_precision_loss, reason = "a small number of rows")]
        let height_of = |rows: usize| least + rows as f32 * row;
        let (rows, height) = if let Some(chosen) = chosen {
            let most = window - base - KEPT_LINES * line;
            let height = chosen.max(height_of(kept)).min(most).max(height_of(1));
            // The part of a row that is left stays free below the list. The
            // sum of the rows may miss their number by a trifle.
            let height = height.round();
            (rows_in(height + 0.5).max(1), height)
        } else {
            let rows = rows_in(window / 3.0)
                .max(LEAST_ROWS)
                .max(kept)
                .min(rows_in(window / 2.0))
                .max(1);
            (rows, height_of(rows))
        };
        if window - height < base || width < LEAST_CELLS * cell {
            return None;
        }
        let (lines, replace) = shown_lines(lines, replace, rows - rows.min(KEPT_ROWS));
        let rows = rows + 2 - lines - replace.unwrap_or(1);
        let (status_top, list_top) = head(lines, replace);
        let free = (width - 6.0 * cell).max(0.0);
        let field = |left: f32, width: f32| Rect {
            x: left.round(),
            y: pad,
            width: width.round(),
            height: taken(lines) - pad,
        };
        // The buttons of the row of Replace stand below the patterns.
        let widest = replace.map_or(f32::MAX, |_| widest_field(width - cell, language, viewport));
        let query = field(
            cell,
            (free * QUERY_PART).min(QUERY_CELLS * cell).min(widest),
        );
        let patterns = field(
            query.x + query.width + cell,
            (free - query.width).min(PATTERNS_CELLS * cell),
        );
        let inner = (4.0 * viewport.scale).round();
        let end = query.x + query.width;
        let mut right = end - inner;
        let mut toggles = [query; 3];
        for (rect, (_, label)) in toggles.iter_mut().zip(OPTIONS).rev() {
            let width = (label::width(&font, label) + 1.0) * cell;
            right -= width;
            *rect = Rect {
                x: right.round(),
                y: text_top,
                width: width.round(),
                height: line,
            };
        }
        let beside = FieldPlaces::new(query, text_top, toggles[0].x, viewport);
        let toggles = beside.has_room(viewport).then_some(toggles);
        // The row of Replace: its field below the query, its buttons below
        // the patterns.
        let replace = replace.map(|shown| {
            let above = taken(lines);
            let field = Rect {
                y: above + pad,
                height: taken(shown) - pad,
                ..query
            };
            let beside = (patterns.x, width - cell);
            ReplacePlaces::new(field, above + text_top, beside, language, viewport)
        });
        let ignored = ((label::width(&font, &ignored_label(language)) + 1.0) * cell).round();
        Some(Self {
            top: window - height,
            height,
            query: if toggles.is_some() {
                beside
            } else {
                FieldPlaces::new(query, text_top, end, viewport)
            },
            toggles,
            patterns: FieldPlaces::new(patterns, text_top, patterns.x + patterns.width, viewport),
            replace,
            close: Rect {
                x: (width - 3.0 * cell).round(),
                y: text_top,
                width: 2.0 * cell,
                height: line,
            },
            status_top,
            ignored: (ignored + 2.0 * cell <= width).then(|| Rect {
                x: (width - ignored - cell).round(),
                y: status_top,
                width: ignored,
                height: line,
            }),
            list_top,
            rows,
        })
    }

    /// The row of the list at `y`, counted from the first row shown.
    pub(super) fn row_at(&self, y: f32, viewport: &Viewport) -> Option<usize> {
        if y < self.list_top {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a row of the list, not negative"
        )]
        let row = ((y - self.list_top) / row_height(viewport)).floor() as usize;
        (row < self.rows).then_some(row)
    }
}

/// Why a file was not searched, in `language`.
fn reason_text(reason: Reason, language: Language) -> String {
    let (english, german) = match reason {
        Reason::TooLarge => ("larger than 20 MB", "größer als 20 MB"),
        Reason::Unreadable => ("cannot be read", "nicht lesbar"),
        Reason::Online => ("online only", "nur online"),
    };
    language.pick(english, german).into_owned()
}

/// What the line below the fields says while `action` is done in files in the
/// background, of which `percent` hundredths are done when there are many.
/// When something waits for the end of it to close, `closes`, that comes first:
/// the line has little room.
fn running_text(
    action: Action,
    percent: Option<u8>,
    closes: Option<Goes>,
    language: Language,
) -> String {
    let what = closes.map(|goes| goes.name(language));
    let (english, german) = match (action, what) {
        (Action::Replace | Action::Redo, None) => {
            ("Replacing…".to_owned(), "Wird ersetzt …".to_owned())
        }
        (Action::Undo, None) => (
            "Undoing the replacement…".to_owned(),
            "Ersetzen wird rückgängig gemacht …".to_owned(),
        ),
        (Action::Replace | Action::Redo, Some(what)) => (
            format!("The {what} will close after the replacement…"),
            format!("{what} wird nach dem Ersetzen geschlossen …"),
        ),
        (Action::Undo, Some(what)) => (
            format!("The {what} will close after the undo…"),
            format!("{what} wird nach dem Rückgängigmachen geschlossen …"),
        ),
    };
    let mut text = language.pick(&english, &german).into_owned();
    text.extend(percent.map(|percent| format!(" {}", language.percent(percent))));
    text
}

impl Panel {
    /// The line below the fields, and the field whose text it is about when
    /// something is wrong with it: a pattern or a replacement that is not
    /// valid, or a query that finds nothing.
    fn status(&self, has_folder: bool, language: Language) -> (String, Option<Focus>) {
        if !has_folder {
            let text = language.pick(
                "Open a folder to search in its files.",
                "Zum Suchen in Dateien zuerst einen Ordner öffnen.",
            );
            return (text.into_owned(), None);
        }
        if let Some(error) = &self.error {
            return (error.message(language), Some(Focus::Query));
        }
        if let Some(error) = self.replacement_error() {
            return (error.message(language), Some(Focus::Replacement));
        }
        let mut text = match self.note {
            Some(note) => note.text(language),
            None if self.replacing && self.results.ended && self.running.is_none() => language
                .pick(
                    "End of the list. Replace continues at the top.",
                    "Ende der Liste. Ersetzen wird oben fortgesetzt.",
                )
                .into_owned(),
            None => String::new(),
        };
        // After a replacing it goes without saying that nothing is left.
        let says_enough = self.note.is_some() && self.results.matches == 0;
        if !self.query.is_empty() && !says_enough {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&self.found_text(language));
        }
        (text, self.failed().then_some(Focus::Query))
    }

    /// How much the search found.
    fn found_text(&self, language: Language) -> String {
        let pick = |english: &str, german: &str| language.pick(english, german).into_owned();
        let results = &self.results;
        // One that is about to begin counts as running.
        let runs = self.running.is_some() || self.due.is_some();
        let (matches, files) = (results.matches, results.file_count());
        let mut text = if matches == 0 {
            if runs {
                pick("Searching…", "Wird gesucht …")
            } else {
                pick("No matches", "Keine Treffer")
            }
        } else {
            let ((matches_en, matches_de), (files_en, files_de)) =
                (matches_in(matches), files_in(files));
            let (mut english, mut german) = if results.more && matches >= LIMIT {
                (
                    format!("More than {matches_en}, showing the first {matches} in {files_en}"),
                    format!(
                        "Mehr als {matches_de}, angezeigt werden die ersten {matches} in \
                         {files_de}"
                    ),
                )
            } else {
                (
                    format!("{matches_en} in {files_en}"),
                    format!("{matches_de} in {files_de}"),
                )
            };
            if runs {
                english.push_str(" so far");
                german.push_str(" bis jetzt");
            }
            pick(&english, &german)
        };
        let excluded = results.excluded_matches();
        if self.replacing && excluded > 0 {
            text.push_str(&either(
                language,
                format!(", {excluded} excluded"),
                format!(", {excluded} ausgeschlossen"),
            ));
        }
        if results.more && matches < LIMIT {
            // Some of them were replaced since the search stopped.
            text.push_str(&pick(
                "; there may be more",
                "; möglicherweise gibt es weitere",
            ));
        }
        let skipped = results.skipped.len();
        if skipped > 0 {
            text.push_str(&pick(
                &format!("; {skipped} not searched"),
                &format!("; {skipped} nicht durchsucht"),
            ));
        }
        text
    }
}

impl Workspace {
    /// The places of the panel in the window `viewport`; `None` while it is
    /// closed or has no room.
    pub(super) fn panel_places(&self, viewport: &Viewport) -> Option<Places> {
        if !self.shows(Lower::Search) {
            return None;
        }
        let width = viewport.area().width - self.beside_tree(viewport);
        let lines = self
            .panel
            .query
            .line_count()
            .max(self.panel.patterns.line_count())
            .min(SHOWN_LINES);
        let replace = self
            .panel
            .replacing
            .then(|| self.panel.replacement.line_count().min(SHOWN_LINES));
        let chosen = self.sizes.chosen(Edge::Lower, viewport.scale);
        Places::new(viewport, width, lines, replace, chosen, self.language)
    }

    /// The line below the fields, and the field that it says is wrong.
    pub(super) fn panel_status(&self) -> (String, Option<Focus>) {
        match self.replacing_now() {
            Some((action, percent)) => {
                let text = running_text(action, percent, self.leaves(), self.language);
                (text, None)
            }
            None => self.panel.status(self.tree.is_some(), self.language),
        }
    }

    /// Where the panel lies in the window `viewport`.
    pub(in crate::workspace) fn panel_area(&self, viewport: &Viewport) -> Option<Rect> {
        let places = self.panel_places(viewport)?;
        let left = self.beside_tree(viewport);
        let window = viewport.area().width;
        Some(Rect {
            x: left,
            y: places.top,
            width: window - left,
            height: places.height,
        })
    }

    /// Whether the point `(x, y)` of the window is over the text of one of
    /// the panel's fields.
    pub(in crate::workspace) fn is_over_panel_text(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> bool {
        let Some(places) = self.panel_places(viewport) else {
            return false;
        };
        let (x, y) = (x - self.beside_tree(viewport), y - places.top);
        let replace = places.replace.as_ref().map(|replace| &replace.field);
        [Some(&places.query), Some(&places.patterns), replace]
            .into_iter()
            .flatten()
            .any(|field| field.is_over_text(x, y))
    }

    /// The list of the results with its scroll bar.
    pub(in crate::workspace) fn panel_list(&self, viewport: &Viewport) -> Option<List> {
        let places = self.panel_places(viewport)?;
        #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
        let height = places.rows as f32 * row_height(viewport);
        Some(List {
            rows: Rect {
                y: places.top + places.list_top,
                height,
                ..self.panel_area(viewport)?
            },
            extent: self.panel.results.extent(places.rows),
        })
    }

    /// The first row of the results that shows.
    pub(in crate::workspace) const fn panel_first(&self) -> usize {
        self.panel.results.first
    }

    /// Scrolls the results to the row nearest to `place`; returns whether
    /// they moved.
    pub(in crate::workspace) fn scroll_panel_to(
        &mut self,
        place: f64,
        viewport: &Viewport,
    ) -> bool {
        let shown = self.panel_places(viewport).map(|places| places.rows);
        shown.is_some_and(|shown| self.panel.results.go(place, shown))
    }

    /// Draws the panel into `frame`, the part of the window `viewport` right
    /// of the tree.
    pub(in crate::workspace) fn draw_panel(&self, viewport: &Viewport, frame: &mut Frame) {
        let Some(places) = self.panel_places(viewport) else {
            return;
        };
        let panel = &self.panel;
        let palette = viewport.palette();
        let font = viewport.interface;
        let top = places.top;
        let width = viewport.area().width - self.beside_tree(viewport);
        let mut layer = Layer::default();
        let layer = &mut layer;
        let (status, failed) = self.panel_status();
        let is_here = self.is_in(Lower::Search) && !self.has_box();
        let keys = |focus| is_here && panel.focus == focus;
        let edge = |focus| {
            if failed == Some(focus) {
                palette.failed
            } else if keys(focus) {
                palette.accent
            } else {
                palette.field_line
            }
        };
        if let Some(row) = &places.replace {
            let results = &panel.results;
            let shown = Shown {
                input: &panel.replacement,
                edge: edge(Focus::Replacement),
                keys: keys(Focus::Replacement),
                preserve_case: panel.preserve_case,
                preserve_keys: self.keys_of(Command::TogglePreserveCase),
                excluded: results
                    .chosen_line()
                    .is_some_and(|(file, line)| results.is_excluded(file, line)),
                language: self.language,
            };
            row.draw(&shown, viewport, top, layer);
        }
        for (focus, field, input, hint) in [
            (
                Focus::Query,
                &places.query,
                &panel.query,
                self.language.pick("Search", "Suchen"),
            ),
            (
                Focus::Patterns,
                &places.patterns,
                &panel.patterns,
                self.language
                    .pick("Files: *.rs, !*.test.ts", "Dateien: *.rs, !*.test.ts"),
            ),
        ] {
            field.draw(input, keys(focus), edge(focus), viewport, top, layer);
            if input.is_empty() {
                field.text.draw_hint(&hint, viewport, top, layer);
            }
            let own = (input, keys(focus));
            field.describe(&hint, own, self.language, (viewport, top), layer);
        }
        let options = panel.options;
        let on = [options.case, options.words, options.regex];
        let place = (viewport, top);
        for ((rect, (command, label)), on) in places.toggles.iter().flatten().zip(OPTIONS).zip(on) {
            draw_toggle(rect, label, on, viewport, top, layer);
            let own = (command, self.keys_of(command));
            describe_toggle(rect, own, on, self.language, place, layer);
        }
        if viewport.describes {
            let area = |rect: &Rect| Rect {
                y: top + rect.y,
                ..*rect
            };
            let close = self.word("Close", "Schließen");
            let line = Rect {
                x: 0.0,
                y: places.status_top,
                width: places.ignored.map_or(width, |rect| rect.x),
                height: font.line_height,
            };
            let said = Part::new(Role::Label, status.as_str(), area(&line)).keyed("status");
            layer.parts.extend([
                Part::new(Role::Button, close, area(&places.close)).unnamed(""),
                said.wrong(failed.is_some()).live(),
            ]);
        }
        let mut text = |text: &str, x: f32, row: f32, color: Color, limit: f32| {
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                text,
                x,
                top + row + font.ascent,
                color,
                limit,
            )
        };
        text(
            CLOSE.encode_utf8(&mut [0; 4]),
            places.close.x + font.cell_width / 2.0,
            places.close.y,
            palette.dim,
            f32::MAX,
        );
        let color = if failed.is_some() {
            palette.failed
        } else {
            palette.secondary
        };
        let cell = font.cell_width;
        let status_end = places.ignored.map_or(width, |rect| rect.x) - cell;
        text(
            &label::fitted(&font, &status, (status_end - cell) / cell),
            cell,
            places.status_top,
            color,
            status_end,
        );
        if let Some(ignored) = &places.ignored {
            let (label, on) = (ignored_label(self.language), self.gathered.include_ignored);
            draw_toggle(ignored, &label, on, viewport, top, layer);
            if viewport.describes {
                let area = Rect {
                    y: top + ignored.y,
                    ..*ignored
                };
                layer
                    .parts
                    .push(Part::new(Role::Toggle, label, area).on(on));
            }
        }
        self.draw_results(&places, width, viewport, layer);
        if viewport.describes {
            let area = Rect {
                x: 0.0,
                y: top,
                width,
                height: places.height,
            };
            let name = self.word("Search in Folder", "In Ordner suchen");
            let parts = std::mem::take(&mut layer.parts);
            let own = Part::new(Role::Group, name, area).keyed("search");
            layer.parts.push(own.with(parts));
        }
        frame.append(layer);
    }

    /// The `row` of the results at `index`, which shows in `area`, for whoever reads it
    /// aloud.
    fn describe_result(&self, row: Row, index: usize, area: Rect) -> Part {
        let results = &self.panel.results;
        // The arrows choose it while the keys stay in a field.
        let is_chosen = results.chosen == Some(index) && self.is_in(Lower::Search);
        let own = |name: String| Part::new(Role::TreeItem, name, area).keyed(index);
        match row {
            Row::File(file) => {
                let file = results.file(file);
                let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
                let (english, german) = matches_in(file.count());
                let count = self.word(&english, &german);
                own(name.to_owned())
                    .about(joined([&count, folder]))
                    .deep(0)
                    .open(true)
            }
            Row::Line { file, line } => {
                let is_excluded = self.panel.replacing && results.is_excluded(file, line);
                let excluded = self.word("excluded", "ausgeschlossen");
                let excluded = if is_excluded { excluded.as_str() } else { "" };
                let line = &results.file(file).lines[line];
                let number = format!("{} {}", self.word("Line", "Zeile"), line.number + 1);
                own(or_empty(&line.shown, self.language))
                    .about(joined([&number, excluded]))
                    .deep(1)
                    .active(is_chosen)
            }
            Row::NotSearched => {
                let count = results.skipped.len().to_string();
                own(self.word("Not searched", "Nicht durchsucht"))
                    .about(count)
                    .deep(0)
                    .open(true)
            }
            Row::Skipped(skipped) => {
                let file = &results.skipped[skipped];
                let reason = reason_text(file.reason, self.language);
                own(file.path.clone()).about(reason).deep(1)
            }
        }
    }

    /// Draws the list of the results into `layer`, `width` pixels wide.
    fn draw_results(&self, places: &Places, width: f32, viewport: &Viewport, layer: &mut Layer) {
        let results = &self.panel.results;
        let palette = viewport.palette();
        let font = viewport.interface;
        let cell = font.cell_width;
        let limit = width - cell;
        // The numbers end in one column, which the largest one fits into.
        #[expect(clippy::cast_precision_loss, reason = "a few digits")]
        let digits = (results.last_number + 1).to_string().len().max(3) as f32;
        let numbers_end = (2.0 + digits) * cell;
        let mut told = Vec::new();
        for shown in 0..places.rows {
            let index = results.first + shown;
            let Some(row) = results.row(index) else {
                break;
            };
            // The first row is the heading of its file, whatever row it
            // hides.
            let hidden = shown == 0 && places.rows > 1;
            let row = if hidden { Results::heading(row) } else { row };
            #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
            let row_top = places.list_top + shown as f32 * row_height(viewport);
            if viewport.describes {
                let area = Rect {
                    x: 0.0,
                    y: places.top + row_top,
                    width,
                    height: row_height(viewport),
                };
                told.push(self.describe_result(row, index, area));
            }
            let baseline = places.top + row_top + text_in_row(viewport);
            let mut put = |text: &str, x: f32, color: Color| {
                label::put(
                    &mut layer.glyphs,
                    &viewport.interface,
                    text,
                    x,
                    baseline,
                    color,
                    limit,
                )
            };
            match row {
                Row::File(file) => {
                    let file = results.file(file);
                    let (folder, name) = file
                        .path
                        .rsplit_once('/')
                        .unwrap_or(("", file.path.as_str()));
                    let x = put(name, cell + beside_icon(viewport), palette.name);
                    let x = put(&file.count().to_string(), x + cell, palette.secondary);
                    put(folder, x + cell, palette.dim);
                    let size = viewport.chrome.icon;
                    layer.icons.push(Mark {
                        icon: Icon::of_file(name),
                        x: cell.round(),
                        y: places.top + row_top + ((row_height(viewport) - size) / 2.0).round(),
                        size,
                        color: palette.name,
                    });
                }
                Row::Line { file, line } => {
                    // What Replace leaves out shows only where it replaces.
                    let excluded = self.panel.replacing && results.is_excluded(file, line);
                    let line = &results.file(file).lines[line];
                    if results.chosen == Some(index) {
                        let color = if self.is_in(Lower::Search) {
                            palette.chosen
                        } else {
                            palette.chosen_unfocused
                        };
                        let Chrome { inset, corner, .. } = viewport.chrome;
                        let chosen = Rect {
                            x: inset,
                            y: places.top + row_top,
                            width: width - 2.0 * inset,
                            height: row_height(viewport),
                        };
                        layer.quads.push(Quad::round(chosen, color, corner));
                    }
                    draw_line(
                        (line, excluded),
                        (numbers_end, limit),
                        (places.top, row_top),
                        viewport,
                        layer,
                    );
                }
                Row::NotSearched => {
                    let text = self.language.pick("Not searched", "Nicht durchsucht");
                    let x = put(&text, cell, palette.name);
                    put(
                        &results.skipped.len().to_string(),
                        x + cell,
                        palette.secondary,
                    );
                }
                Row::Skipped(skipped) => {
                    let file = &results.skipped[skipped];
                    let x = put(&file.path, 3.0 * cell, palette.name);
                    let reason = reason_text(file.reason, self.language);
                    put(&reason, x + 2.0 * cell, palette.dim);
                }
            }
        }
        if viewport.describes {
            #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
            let height = places.rows as f32 * row_height(viewport);
            let area = Rect {
                x: 0.0,
                y: places.top + places.list_top,
                width,
                height,
            };
            let list = Part::new(Role::Tree, self.word("Results", "Ergebnisse"), area);
            layer.parts.push(list.with(told));
        }
    }
}

/// Draws a line with matches: its number ending at `numbers_end`, then its
/// text up to `limit` with the matches marked, or struck out when Replace
/// leaves the line out, in the row at `row_top` of the panel at `top`.
fn draw_line(
    (line, excluded): (&Line, bool),
    (numbers_end, limit): (f32, f32),
    (top, row_top): (f32, f32),
    viewport: &Viewport,
    layer: &mut Layer,
) {
    let palette = viewport.palette();
    let font = viewport.interface;
    let cell = font.cell_width;
    let baseline = top + row_top + text_in_row(viewport);
    let text_top = row_top + (viewport.chrome.air / 2.0).round();
    let number = (line.number + 1).to_string();
    let number_left = numbers_end - label::width(&font, &number) * cell;
    label::put(
        &mut layer.glyphs,
        &viewport.interface,
        &number,
        number_left,
        baseline,
        palette.dim,
        limit,
    );
    let mut left = numbers_end + 2.0 * cell;
    if line.cut {
        let mark = CUT.encode_utf8(&mut [0; 4]).to_owned();
        label::put(
            &mut layer.glyphs,
            &viewport.interface,
            &mark,
            left,
            baseline,
            palette.dim,
            limit,
        );
        left += cell;
    }
    let mut marked = line.marked();
    if excluded && marked.is_empty() {
        // Its matches are empty or not shown.
        marked.push(0..line.shown.len());
    }
    let mut ruler = label::Ruler::over(font, &line.shown);
    for mark in marked {
        let start = ruler.before(mark.start);
        let x = left + start * cell;
        if x >= limit {
            break;
        }
        let width = (ruler.up_to(mark.end) - start).max(1.0) * cell;
        let marked = Rect {
            x,
            y: text_top,
            width: width.min(limit - x),
            height: font.line_height,
        };
        if excluded {
            let strike = Rect {
                y: text_top + (font.line_height / 2.0).round(),
                height: viewport.scale.round().max(1.0),
                ..marked
            };
            push(layer, top, strike, palette.text);
        } else {
            push(layer, top, marked, palette.search_match);
        }
    }
    label::put(
        &mut layer.glyphs,
        &viewport.interface,
        &line.shown,
        left,
        baseline,
        palette.text,
        limit,
    );
}

#[cfg(test)]
#[path = "draw_tests.rs"]
mod tests;
