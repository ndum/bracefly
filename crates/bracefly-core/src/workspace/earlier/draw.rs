//! How the page with the earlier states of a file looks: what went has a red
//! ground and what came a green one, stronger behind the words that differ, and
//! where a text has no line for one of the other it is grey. The place that the
//! keys are at has a bar at its left edge.

use super::layout::{Layout, width_of_list};
use super::{Chosen, Entry, Kind, Line, Obstacle, Page, Target, What, words};
use crate::access::{Part, Role};
use crate::chronicle::Refusal;
use crate::chronicle::calendar::Moment;
use crate::frame::{Color, FontUse, Frame, Glyph, Layer, Quad, Rect, Viewport};
use crate::git::log::Commit;
use crate::leveled::{Columns, Row, differing};
use crate::theme::Palette;
use crate::ui::Language;
use crate::view::PlacedLine;
use crate::workspace::describing::{joined, or_empty, state_of};
use crate::workspace::page;
use crate::workspace::pointer::Spot;
use crate::workspace::repository::draw_changed_file;
use crate::workspace::sides::Side;
use crate::workspace::{Workspace, label};

/// The width of the bar at the place that the keys are at, in pixels at 100 %.
const BAR: f32 = 3.0;
/// The room beside the rows of the list and beside its texts.
const INSET: f32 = 6.0;
const BESIDE: f32 = 8.0;

/// What the parts of the page are drawn with.
struct Brush<'a> {
    viewport: &'a Viewport,
    palette: &'a Palette,
    layout: &'a Layout,
    language: Language,
    /// The part under the pointer.
    over: Option<Target>,
}

impl Brush<'_> {
    /// `text` alone on the page `whole`, which has nothing to hold against each other.
    fn message(&self, text: &str, whole: Rect, layer: &mut Layer) {
        let font = &self.viewport.interface;
        let left = self.scaled(24.0);
        let room = (whole.width - 2.0 * left) / font.cell_width;
        let mut area = Rect {
            y: left,
            height: font.line_height,
            ..whole
        };
        for row in label::in_rows(font, text, room.clamp(1.0, 80.0), 6) {
            let place = (left, &area, f32::MAX);
            self.write(&row, place, self.palette.secondary, layer);
            area.y += font.line_height;
        }
        self.say(text, &whole, layer);
    }

    fn pick(&self, english: &str, german: &str) -> String {
        self.language.pick(english, german).into_owned()
    }

    /// Notes that `text` stands in `area`.
    fn say(&self, text: &str, area: &Rect, layer: &mut Layer) {
        if self.viewport.describes {
            layer.parts.push(Part::new(Role::Label, text, *area));
        }
    }

    /// The row of `line` at `at`, which lies in `row`, for whoever reads it aloud.
    fn describe_time(&self, page: &Page, (at, line): (usize, Line), row: Rect) -> Part {
        let today = page.now.as_ref().map(|(now, _)| *now);
        let index = match line {
            Line::Day(index) => {
                let moment = page.entries[index].moment;
                let day = moment.day(today.unwrap_or(moment), self.language);
                return Part::new(Role::Heading, day, row).keyed(at);
            }
            Line::Time(index) => index,
        };
        let entry = &page.entries[index];
        let time = entry.moment.time(self.language);
        let (name, about) = match &entry.what {
            What::File(file) => {
                let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
                let state = state_of(file.kind, self.language);
                (name.to_owned(), joined([&state, folder]))
            }
            What::Head(_) => (self.pick("Last commit", "Letzter Commit"), String::new()),
            What::Commit(own) => (own.commit.subject.clone(), time),
            What::State(state) => {
                let sizes = match entry.sizes {
                    Some((_, Some((came, gone)))) => {
                        let (english, german) = (
                            format!("+{came}, \u{2212}{gone} lines"),
                            format!("+{came}, \u{2212}{gone} Zeilen"),
                        );
                        self.pick(&english, &german)
                    }
                    _ => String::new(),
                };
                let from = if state.is_own {
                    String::new()
                } else {
                    self.pick("external change", "externe Änderung")
                };
                (time, joined([&from, &sizes]))
            }
        };
        let own = Part::new(Role::ListItem, name, row).keyed(at);
        own.about(about).placed(index, page.entries.len())
    }

    fn scaled(&self, pixels: f32) -> f32 {
        (pixels * self.viewport.scale).round()
    }

    /// The baseline of a text of the interface in the middle of `area`.
    fn baseline(&self, area: &Rect) -> f32 {
        let font = &self.viewport.interface;
        label::baseline_in(font, area.y, area.height)
    }

    /// The width of `text`, in physical pixels.
    fn width(&self, text: &str) -> f32 {
        label::width(&self.viewport.interface, text) * self.viewport.interface.cell_width
    }

    /// Writes `text` from `x` in the middle of `area`, with an ellipsis where it
    /// would pass `right`; returns where it ends.
    fn write(
        &self,
        text: &str,
        (x, area, right): (f32, &Rect, f32),
        color: Color,
        layer: &mut Layer,
    ) -> f32 {
        let font = &self.viewport.interface;
        let text = label::fitted(font, text, ((right - x) / font.cell_width).max(0.0));
        let baseline = self.baseline(area);
        let glyphs = &mut layer.glyphs;
        label::put(
            glyphs,
            &self.viewport.interface,
            &text,
            x,
            baseline,
            color,
            right,
        )
    }

    /// Draws a button that shows `text`, with the ground `ground` unless the
    /// pointer is over it, and dimmed when it `is_idle`.
    fn button(
        &self,
        text: &str,
        (area, target): (&Rect, Target),
        (ground, color): (Option<Color>, Color),
        is_idle: bool,
        layer: &mut Layer,
    ) {
        // One that is idle is no part that answers, so the pointer is not over it.
        let is_over = self.over == Some(target);
        let over = if ground.is_some() {
            self.palette.chosen
        } else {
            self.palette.hover
        };
        if let Some(ground) = is_over.then_some(over).or(ground) {
            let radius = self.viewport.chrome.corner;
            layer.quads.push(Quad::round(*area, ground, radius));
        }
        let color = if is_idle { self.palette.dim } else { color };
        if self.viewport.describes {
            // The arrows have no words on them.
            let name = match target {
                Target::Previous => self.pick("Previous Difference", "Vorheriger Unterschied"),
                Target::Next => self.pick("Next Difference", "Nächster Unterschied"),
                Target::Place(_) => self.pick("Restore This Place", "Diese Stelle zurückholen"),
                _ => text.trim_end_matches(['\u{2026}', ' ']).to_owned(),
            };
            let own = Part::new(Role::Button, name, *area).enabled(!is_idle);
            let has_words = !matches!(target, Target::Previous | Target::Next | Target::Place(_));
            layer
                .parts
                .push(if has_words { own } else { own.unnamed("") });
        }
        let font = &self.viewport.interface;
        let text = label::fitted(font, text, area.width / font.cell_width);
        let x = (area.x + ((area.width - self.width(&text)) / 2.0).max(0.0)).round();
        self.write(&text, (x, area, area.x + area.width), color, layer);
    }

    /// Draws the list of the times.
    fn times(&self, page: &Page, has_keys: bool, layer: &mut Layer) {
        let (area, step) = (&self.layout.times, self.layout.step);
        let today = page.now.as_ref().map(|(now, _)| *now);
        let (inset, beside) = (self.scaled(INSET), self.scaled(BESIDE));
        let name = self.pick("Versions", "Versionen");
        let mut told = Part::new(Role::List, name, *area);
        let rows = page.lines.iter().enumerate().skip(page.list.first);
        for (at, line) in rows {
            #[expect(clippy::cast_precision_loss, reason = "a few rows of a window")]
            let top = area.y + (at - page.list.first) as f32 * step;
            if top >= area.y + area.height {
                break;
            }
            let row = Rect {
                x: area.x + inset,
                y: top,
                width: area.width - 2.0 * inset,
                height: step,
            };
            let (left, right) = (row.x + beside, row.x + row.width - beside);
            if self.viewport.describes {
                let is_chosen = at == page.list.chosen;
                let own = self.describe_time(page, (at, *line), row);
                told.parts.push(match line {
                    Line::Day(_) => own,
                    Line::Time(_) => own.selected(is_chosen).focused(is_chosen && has_keys),
                });
            }
            match *line {
                Line::Day(index) => {
                    let moment = page.entries[index].moment;
                    let day = moment.day(today.unwrap_or(moment), self.language);
                    self.write(&day, (left, &row, right), self.palette.dim, layer);
                }
                Line::Time(index) => {
                    let entry = &page.entries[index];
                    let is_chosen = at == page.list.chosen;
                    let ground = if is_chosen && has_keys {
                        Some(self.palette.chosen)
                    } else if is_chosen {
                        Some(self.palette.chosen_unfocused)
                    } else {
                        (self.over == Some(Target::Time(index))).then_some(self.palette.hover)
                    };
                    if let Some(ground) = ground {
                        let radius = self.viewport.chrome.corner;
                        layer.quads.push(Quad::round(row, ground, radius));
                    }
                    if let What::File(file) = &entry.what {
                        let changed = (file.path.as_str(), file.kind, false);
                        draw_changed_file(changed, left, &row, self.viewport, layer);
                        continue;
                    }
                    if self.commit(&entry.what, entry.moment, (left, &row, right), layer) {
                        continue;
                    }
                    let time = entry.moment.time(self.language);
                    let end = self.write(&time, (left, &row, right), self.palette.name, layer);
                    let mut sizes = Vec::new();
                    if let Some((_, Some((came, gone)))) = entry.sizes {
                        if came > 0 {
                            sizes.push(format!("+{came}"));
                        }
                        if gone > 0 {
                            sizes.push(format!("\u{2212}{gone}"));
                        }
                    }
                    let sizes = sizes.join(" ");
                    let x = right - self.width(&sizes);
                    if x > end + beside {
                        self.write(&sizes, (x, &row, f32::MAX), self.palette.dim, layer);
                    }
                    // Another program wrote it, which is said where there is room.
                    let is_external = matches!(&entry.what, What::State(state) if !state.is_own);
                    let word = self.pick("external", "extern");
                    if is_external && end + beside + self.width(&word) + beside < x {
                        let place = (end + beside, &row, f32::MAX);
                        self.write(&word, place, self.palette.dim, layer);
                    }
                }
            }
        }
        if self.viewport.describes {
            layer.parts.push(told);
        }
    }

    /// Writes above the list what the commit says that the page is about.
    fn about(&self, page: &Page, layer: &mut Layer) {
        let about = page.commits.as_ref().and_then(|own| own.about.as_ref());
        let Some(commit) = about else {
            return;
        };
        let area = self.layout.about;
        let font = &self.viewport.interface;
        let left = area.x + self.scaled(INSET) + self.scaled(BESIDE);
        let right = area.x + area.width - self.scaled(INSET);
        let rows = rows_about(commit, self.viewport);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let above = (area.height - rows.len() as f32 * font.line_height) / 2.0;
        let mut row = Rect {
            y: area.y + above.round(),
            height: font.line_height,
            ..area
        };
        for (kind, text) in rows {
            let text = match kind {
                About::When => {
                    let Some((moment, (today, _))) = page.about_at.zip(page.now) else {
                        continue;
                    };
                    moment_in_words(moment, today, self.language)
                }
                _ => text,
            };
            let color = match kind {
                About::Subject => self.palette.name,
                About::Body => self.palette.secondary,
                About::Who | About::When => self.palette.dim,
            };
            self.write(&text, (left, &row, right), color, layer);
            self.say(&text, &row, layer);
            row.y += font.line_height;
        }
    }

    /// Writes the row of a commit into `place`: what it did behind the time. Returns
    /// whether it is one.
    fn commit(
        &self,
        what: &What,
        moment: Moment,
        (left, row, right): (f32, &Rect, f32),
        layer: &mut Layer,
    ) -> bool {
        match what {
            What::State(_) | What::File(_) => false,
            What::Head(_) => {
                let text = self.language.pick("Last commit", "Letzter Commit");
                self.write(&text, (left, row, right), self.palette.name, layer);
                true
            }
            What::Commit(own) => {
                let time = moment.time(self.language);
                self.write(&time, (left, row, right), self.palette.dim, layer);
                // The widest time, so that the texts stand below each other.
                let widest = if self.language == Language::English {
                    "12:00 PM"
                } else {
                    "00:00"
                };
                let left = left + self.width(widest) + self.scaled(BESIDE);
                let subject = &own.commit.subject;
                self.write(subject, (left, row, right), self.palette.name, layer);
                true
            }
        }
    }

    /// Draws the row of buttons, and below it what says which text stands where.
    fn head(&self, page: &Page, layer: &mut Layer) {
        let layout = self.layout;
        let count = page.chosen.as_ref().map_or(0, |chosen| chosen.both.count());
        let words = words(self.language);
        let color = self.palette.name;
        for (area, target, sign) in [
            (&layout.previous, Target::Previous, "\u{2191}"),
            (&layout.next, Target::Next, "\u{2193}"),
        ] {
            self.button(sign, (area, target), (None, color), count == 0, layer);
        }
        if page.can_take_back() && layout.whole.width > 0.0 {
            let ground = (count > 0).then_some(self.palette.button);
            let whole = (&layout.whole, Target::Whole);
            self.button(&words.whole, whole, (ground, color), count == 0, layer);
        }
        let (english, german) = match count {
            0 => ("No differences".to_owned(), "Keine Unterschiede".to_owned()),
            1 => ("1 difference".to_owned(), "1 Unterschied".to_owned()),
            _ => (
                format!("{count} differences"),
                format!("{count} Unterschiede"),
            ),
        };
        let text = self.language.pick(&english, &german);
        let left = layout.next.x + layout.next.width + self.scaled(BESIDE);
        let right = layout.whole.x - self.scaled(BESIDE);
        if self.viewport.describes && page.chosen.is_some() {
            // Which one the keys are at.
            let here = if count == 0 {
                String::new()
            } else {
                let here = page.place + 1;
                let (english, german) =
                    (format!("{here} of {count}"), format!("{here} von {count}"));
                self.pick(&english, &german)
            };
            let own = Part::new(Role::Label, text.as_ref(), layout.tools);
            layer.parts.push(own.keyed("count").about(here).live());
        }
        // While the texts are being read nobody knows.
        if page.chosen.is_some() && left + self.width(&text) <= right {
            self.write(
                &text,
                (left, &layout.tools, right),
                self.palette.secondary,
                layer,
            );
        }
        let Some(entry) = page.chosen_entry().map(|index| &page.entries[index]) else {
            return;
        };
        let today = page.now.as_ref().map_or(entry.moment, |(now, _)| *now);
        let about = page.commits.as_ref().and_then(|own| own.about.as_ref());
        let names = page.commits.as_ref().and_then(|own| own.names.clone());
        let (then, now) = match (names, about) {
            // A request has the names of its branches.
            (Some([into, from]), _) => (into, from),
            (None, Some(commit)) => (
                self.language.pick("Before", "Vorher").into_owned(),
                format!("Commit {}", commit.short()),
            ),
            (None, None) => (then(entry, today, self.language), words.now),
        };
        let edge = self.scaled(BESIDE);
        let right = layout.heads.x + layout.heads.width;
        if layout.columns == Columns::Two {
            let column = layout.column(0);
            let end = column.x + column.width;
            let left = column.x + edge;
            self.write(&then, (left, &layout.heads, end), self.palette.dim, layer);
            let left = layout.column(1).x + edge;
            self.write(&now, (left, &layout.heads, right), self.palette.dim, layer);
        } else {
            let text = format!("{then} \u{2192} {now}");
            let left = layout.heads.x + edge;
            self.write(&text, (left, &layout.heads, right), self.palette.dim, layer);
        }
        self.say(&then, &layout.heads, layer);
        self.say(&now, &layout.heads, layer);
    }

    /// The `rows` that show of both texts, whose lines `old` and `new` read, for whoever
    /// reads them aloud.
    fn describe_rows(
        &self,
        rows: &[(Row, f32)],
        old: impl Fn(usize) -> String,
        new: impl Fn(usize) -> String,
    ) -> Part {
        let line = self.pick("Line", "Zeile");
        let told = rows.iter().enumerate().map(|(index, (row, top))| {
            let area = Rect {
                y: *top,
                height: self.layout.line,
                ..self.layout.body
            };
            let (text, state) = match (row.old, row.new, row.place) {
                (_, Some(own), None) => (new(own), String::new()),
                (Some(before), Some(own), Some(_)) => {
                    let was = self.pick("changed, before:", "geändert, vorher:");
                    (new(own), format!("{was} {}", old(before).trim()))
                }
                (Some(before), None, _) => (old(before), self.pick("removed", "entfernt")),
                (None, Some(own), Some(_)) => (new(own), self.pick("added", "hinzugefügt")),
                (None, None, _) => (String::new(), String::new()),
            };
            let number = row.new.or(row.old).map_or(0, |own| own + 1);
            let text = or_empty(&text, self.language);
            let own = Part::new(Role::ListItem, text, area).keyed(index);
            own.about(joined([&state, &format!("{line} {number}")]))
        });
        let name = self.pick("Comparison", "Vergleich");
        Part::new(Role::List, name, self.layout.body).with(told)
    }

    /// Draws the ground of `row`, which begins at `top`, and its numbers.
    fn row(&self, row: &Row, top: f32, is_here: bool, grounds: &mut Layer, numbers: &mut Layer) {
        let (layout, palette) = (self.layout, self.palette);
        let lines = [row.old, row.new];
        if row.place.is_some() {
            let colors = [palette.gone, palette.came];
            let mut fill = |side: usize, color: Color| {
                let area = Rect {
                    y: top,
                    height: layout.line,
                    ..layout.column(side)
                };
                grounds.quads.push(Quad::new(area, color));
            };
            match layout.columns {
                Columns::Two => {
                    for side in 0..2 {
                        let color = lines[side].map_or(palette.no_line, |_| colors[side]);
                        fill(side, color);
                    }
                }
                Columns::One => fill(0, colors[usize::from(row.old.is_none())]),
            }
            if is_here {
                let bar = Rect {
                    x: layout.body.x,
                    y: top,
                    width: self.scaled(BAR),
                    height: layout.line,
                };
                grounds.quads.push(Quad::new(bar, palette.rail_mark));
            }
        }
        let color = if row.place.is_some() {
            palette.current_line_number
        } else {
            palette.line_number
        };
        let (cell, baseline) = (
            self.viewport.text.cell_width,
            top + self.viewport.text.ascent,
        );
        for (line, end) in lines.into_iter().zip(layout.numbers) {
            let Some(line) = line else {
                continue;
            };
            let number = (line + 1).to_string();
            #[expect(clippy::cast_precision_loss, reason = "a few digits")]
            let left = end - number.len() as f32 * cell;
            for (offset, character) in number.chars().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a few digits")]
                let x = left + offset as f32 * cell;
                numbers.glyphs.push(Glyph {
                    character,
                    x,
                    baseline,
                    color,
                });
            }
        }
        if layout.columns == Columns::One && row.place.is_some() {
            let (character, color) = if row.old.is_some() {
                ('\u{2212}', palette.failed)
            } else {
                ('+', palette.string)
            };
            numbers.glyphs.push(Glyph {
                character,
                x: layout.signs,
                baseline,
                color,
            });
        }
    }
}

/// A row above the list of the files of a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum About {
    Subject,
    Body,
    Who,
    When,
}

/// The most rows of the first line of a message and of the rest.
const MOST: (usize, usize) = (3, 8);

/// What stands above the list of the files of `commit`: its message, who made it, and
/// when.
pub(super) fn rows_about(commit: &Commit, viewport: &Viewport) -> Vec<(About, String)> {
    let font = &viewport.interface;
    let beside = (2.0f32.mul_add(INSET, BESIDE) * viewport.scale).round();
    let room = (width_of_list(viewport, Kind::Commit) - beside) / font.cell_width.max(1.0);
    let subject = label::in_rows(font, &commit.subject, room, MOST.0);
    let mut rows: Vec<(About, String)> = { subject.into_iter() }
        .map(|row| (About::Subject, row.into_owned()))
        .collect();
    let lines = commit.body.trim().lines();
    let body = lines.flat_map(|line| label::in_rows(font, line, room, MOST.1));
    let body: Vec<String> = body
        .map(std::borrow::Cow::into_owned)
        .take(MOST.1)
        .collect();
    rows.extend(body.into_iter().map(|row| (About::Body, row)));
    rows.push((
        About::Who,
        format!("{} \u{B7} {}", commit.short(), commit.author),
    ));
    rows.push((About::When, String::new()));
    rows
}

/// Which text of a file an entry is, as in "today, 14:32", "Thursday, December 24, 11:05"
/// or "Last commit", and for another commit with its number and who made it.
fn then(entry: &Entry, today: Moment, language: Language) -> String {
    let moment = moment_in_words(entry.moment, today, language);
    match &entry.what {
        What::State(_) => moment,
        What::Head(_) | What::File(_) => {
            language.pick("Last commit", "Letzter Commit").into_owned()
        }
        What::Commit(own) => {
            let commit = &own.commit;
            format!(
                "{} \u{B7} {} \u{B7} {moment}",
                commit.short(),
                commit.author
            )
        }
    }
}

/// `moment` as in "today, 14:32" or "Thursday, December 24, 11:05".
fn moment_in_words(moment: Moment, today: Moment, language: Language) -> String {
    let day = moment.day(today, language);
    // In the middle of a line "Today" is a word like others.
    let is_near = (0..2).contains(&(today.days - moment.days));
    let day = if is_near { day.to_lowercase() } else { day };
    let time = moment.time(language);
    let german = format!("{day}, {time} Uhr");
    language
        .pick(&format!("{day}, {time}"), &german)
        .into_owned()
}

/// The lines of the text on `side` that `rows` show, each with the top edge of its
/// row, and in them the words that differ, which are looked for once.
fn placed(
    chosen: &mut Chosen,
    new: impl Fn(usize) -> String,
    rows: &[(Row, f32)],
    side: usize,
) -> Vec<PlacedLine> {
    let is_new = side == 1;
    let Chosen {
        view, both, marks, ..
    } = chosen;
    let lines = rows.iter().filter_map(|(row, top)| {
        let line = [row.old, row.new][side]?;
        let mut own = Vec::new();
        if let Some(place) = row.place
            && let Some(other) = both.beside(place, line, is_new)
        {
            let (old, line_of_new) = if is_new { (other, line) } else { (line, other) };
            let found = || differing(&view.line_text(old), &new(line_of_new));
            let known = marks.entry((place, old)).or_insert_with(found);
            own.clone_from(&known[side]);
        }
        Some(PlacedLine {
            line,
            top: *top,
            marks: own,
        })
    });
    lines.collect()
}

/// What the page says where there are no earlier states of the file.
fn nothing(refusal: Option<Refusal>, is_on: bool, language: Language) -> String {
    let (english, german) = match refusal {
        Some(Refusal::Secret) => (
            "No local history: files with this name often contain secrets.",
            "Kein lokaler Verlauf: Dateien mit diesem Namen enthalten häufig vertrauliche Daten.",
        ),
        Some(Refusal::Ignored) => (
            "No local history: this file is ignored by Git.",
            "Kein lokaler Verlauf: Diese Datei wird von Git ignoriert.",
        ),
        None if !is_on => (
            "The local history is turned off in the settings.",
            "Der lokale Verlauf ist in den Einstellungen deaktiviert.",
        ),
        None => (
            "No earlier versions yet. A version is stored each time the file is saved (up to 1 \
             MB).",
            "Noch keine früheren Versionen. Bei jedem Speichern wird eine Version aufbewahrt \
             (bis 1 MB).",
        ),
    };
    language.pick(english, german).into_owned()
}

/// What it says where no state can be held against the present text.
fn hindered(obstacle: Obstacle, language: Language) -> String {
    let (english, german) = match obstacle {
        // That takes a moment only.
        Obstacle::Reading => return String::new(),
        Obstacle::NoText => (
            "This file currently contains no text to compare.",
            "Diese Datei enthält derzeit keinen Text zum Vergleichen.",
        ),
        Obstacle::TooLong => (
            "This file is too large to compare with an earlier version.",
            "Diese Datei ist zu groß für einen Vergleich mit einer früheren Version.",
        ),
        Obstacle::NoOldText => (
            "In this commit the file is not a text file.",
            "In diesem Commit ist die Datei keine Textdatei.",
        ),
        Obstacle::TooLongBefore => (
            "In this commit the file is too large to compare.",
            "In diesem Commit ist die Datei zu groß für einen Vergleich.",
        ),
        Obstacle::Elsewhere => (
            "This commit only contains a reference to the file, which is managed by Git LFS.",
            "Dieser Commit enthält nur einen Verweis auf die Datei, die von Git LFS verwaltet \
             wird.",
        ),
        Obstacle::Unreadable => (
            "Git could not read the file from this commit.",
            "Git konnte die Datei nicht aus diesem Commit lesen.",
        ),
    };
    language.pick(english, german).into_owned()
}

impl Workspace {
    /// The page on `side` in the part `viewport` of the window; `None` for every
    /// other tab.
    pub(in crate::workspace) fn draw_history(
        &mut self,
        side: Side,
        viewport: &Viewport,
    ) -> Option<Frame> {
        let language = self.language;
        let has_keys = self.has_keys_on(side);
        let is_on = self.settings().keeps_history();
        let over = match self.pointer.spot() {
            Some(Spot::Page(own, page::Target::Earlier(target))) if own == side => Some(target),
            _ => None,
        };
        let page = self.earlier_mut_on(side)?;
        // Another window can have changed the text since the last event of this one.
        page.compare();
        let layout = page.layout(viewport, language);
        let palette = viewport.palette();
        let brush = Brush {
            viewport,
            palette,
            layout: &layout,
            language,
            over,
        };
        let whole = viewport.area();
        let mut ground = Layer {
            clip: Some(whole),
            ..Layer::default()
        };
        let mut frame = Frame {
            background: palette.background,
            ..Frame::default()
        };
        if page.entries.is_empty() || page.obstacle.is_some() {
            let text = page.obstacle.map_or_else(
                || {
                    let from_git = page.nothing_from_git(language);
                    from_git.unwrap_or_else(|| nothing(page.refusal, is_on, language))
                },
                |obstacle| hindered(obstacle, language),
            );
            brush.message(&text, whole, &mut ground);
            frame.layers.push(ground);
            return Some(frame);
        }
        // The lines between the parts.
        let thin = viewport.scale.round().max(1.0);
        for line in [
            Rect {
                x: layout.times.width,
                y: 0.0,
                width: if page.is_listed { 0.0 } else { thin },
                height: whole.height,
            },
            Rect {
                y: layout.tools.height,
                height: thin,
                ..layout.tools
            },
        ] {
            ground.quads.push(Quad::new(line, palette.border));
        }
        if !page.is_listed {
            brush.about(page, &mut ground);
            brush.times(page, has_keys, &mut ground);
        }
        brush.head(page, &mut ground);
        frame.layers.push(ground);
        let columns = layout.columns;
        let (down, place) = (page.down, page.place);
        let Some(chosen) = &page.chosen else {
            return Some(frame);
        };
        let count = chosen.both.rows(columns);
        let shown = down.shown_in(layout.room());
        let rows: Vec<(Row, f32)> = (shown.start..shown.end.min(count))
            .map(|row| (chosen.both.row(row, columns), page.top_of(row, &layout)))
            .collect();
        let body = Layer {
            clip: Some(layout.body),
            ..Layer::default()
        };
        let mut grounds = body.clone();
        let mut numbers = Layer {
            font: FontUse::TEXT,
            ..body.clone()
        };
        for (row, top) in &rows {
            let is_here = row.place == Some(place);
            brush.row(row, *top, is_here, &mut grounds, &mut numbers);
        }
        // The arrows stand on their places, also over a text in one column.
        let mut arrows = body;
        let count = if page.can_take_back() {
            chosen.both.count()
        } else {
            0
        };
        for index in 0..count {
            let first = chosen.both.rows_of(index, columns).start;
            if !shown.contains(&first) {
                continue;
            }
            let area = layout.arrow(page.top_of(first, &layout));
            let colors = (Some(palette.button), palette.rail_mark);
            let target = (&area, Target::Place(index));
            brush.button("\u{BB}", target, colors, false, &mut arrows);
        }
        frame.layers.extend([grounds, numbers]);
        let across = page.across;
        let file = page.file();
        let Some((file, chosen)) = file.as_ref().zip(page.chosen.as_mut()) else {
            return Some(frame);
        };
        let mut document = file.borrow_mut();
        let new = |line: usize| document.view.line_text(line);
        if viewport.describes {
            let old = |line: usize| chosen.view.line_text(line);
            frame.parts.push(brush.describe_rows(&rows, old, new));
        }
        let [old, new] = [0, 1].map(|side| placed(chosen, new, &rows, side));
        let marks = [palette.gone_word, palette.came_word];
        let old = chosen
            .view
            .draw_level(&old, layout.texts[0], across, marks[0], viewport);
        // In one column a line that both have is drawn once.
        let new: Vec<PlacedLine> = match columns {
            Columns::Two => new,
            Columns::One => {
                let tops: Vec<f32> = { rows.iter() }
                    .filter(|(row, _)| row.old.is_none())
                    .map(|(_, top)| *top)
                    .collect();
                new.into_iter()
                    .filter(|line| tops.contains(&line.top))
                    .collect()
            }
        };
        let new = document
            .view
            .draw_level(&new, layout.texts[1], across, marks[1], viewport);
        frame.layers.extend([old, new, arrows]);
        Some(frame)
    }
}
