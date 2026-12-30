//! How the view of the changes looks: the rows of the files with a box, the icon, the
//! name and the folder and at their end the letter of what became of them, the field of
//! the message with the buttons, and the commits with how long ago each was made.

use std::borrow::Cow;

use super::layout::Layout;
use super::requests::counted;
use super::{Focus, Target, is_part_of};
use crate::access::{Part, Role, put_in_order};
use crate::chronicle::calendar::Moment;
use crate::chronicle::seconds_now;
use crate::frame::{Color, Fill, FontUse, Frame, Layer, Quad, Rect, Viewport};
use crate::git::status::Kind;
use crate::git::{Failure, State};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::ui::Command;
use crate::view::Extras;
use crate::workspace::describing::{joined, state_of};
use crate::workspace::overlay::{icon_in, row_height};
use crate::workspace::pointer::Spot;
use crate::workspace::repository::{draw_changed_file, told};
use crate::workspace::{Keys, Workspace, label, shift};

/// A button: where it is, what it says, what it does, and whether it can now.
pub(super) type Button = (Rect, String, Target, bool);

/// A small button in the heading.
pub(super) struct HeadButton {
    pub(super) area: Rect,
    icon: Icon,
    /// How many commits it is about; nothing for none.
    count: String,
    pub(super) target: Target,
    pub(super) command: Command,
}

/// What `git` calls what a repository is in the middle of.
pub(super) const fn state_name(state: State) -> &'static str {
    match state {
        State::Usual => "",
        State::Merge => "Merge",
        State::Rebase => "Rebase",
        State::CherryPick => "Cherry-Pick",
        State::Revert => "Revert",
    }
}

/// What the parts are drawn with.
pub(super) struct Brush<'a> {
    pub(super) viewport: &'a Viewport,
    pub(super) palette: &'static Palette,
    pub(super) layer: Layer,
    /// The part under the pointer.
    pub(super) over: Option<Target>,
}

impl Brush<'_> {
    /// Notes what `part` makes, while somebody wants to know.
    pub(super) fn tell(&mut self, part: impl FnOnce() -> Part) {
        if self.viewport.describes {
            self.layer.parts.push(part());
        }
    }

    /// How wide `text` is, in physical pixels.
    fn width(&self, text: &str) -> f32 {
        let font = &self.viewport.interface;
        label::width(font, text) * font.cell_width
    }

    /// Writes `text` from `x` in the middle of `area`, with an ellipsis where it would
    /// pass `right`; returns where it ends.
    pub(super) fn write(
        &mut self,
        text: &str,
        x: f32,
        area: &Rect,
        right: f32,
        color: Color,
    ) -> f32 {
        let font = &self.viewport.interface;
        let text = label::fitted(font, text, ((right - x) / font.cell_width).max(0.0));
        let baseline = label::baseline_in(font, area.y, area.height);
        let glyphs = &mut self.layer.glyphs;
        label::put(glyphs, font, &text, x, baseline, color, f32::MAX)
    }

    /// Writes `text` so that it ends at `right`; returns where it begins.
    pub(super) fn write_to(&mut self, text: &str, right: f32, area: &Rect, color: Color) -> f32 {
        let x = (right - self.width(text)).round();
        self.write(text, x, area, f32::MAX, color);
        x
    }

    /// The ground of a row: chosen, with the keys or without, or under the pointer.
    pub(super) fn ground(&mut self, area: Rect, is_chosen: bool, has_keys: bool, is_over: bool) {
        let palette = self.palette;
        let color = match (is_chosen, has_keys) {
            (true, true) => Some(palette.chosen),
            (true, false) => Some(palette.chosen_unfocused),
            _ => is_over.then_some(palette.hover),
        };
        if let Some(color) = color {
            let radius = self.viewport.chrome.corner;
            self.layer.quads.push(Quad::round(area, color, radius));
        }
    }

    /// A box to tick.
    fn tick(&mut self, area: Rect, is_ticked: bool, can_change: bool) {
        let palette = self.palette;
        let radius = (area.width / 4.0).round();
        let thin = self.viewport.scale.round().max(1.0);
        if is_ticked {
            let ground = if can_change {
                palette.accent
            } else {
                palette.dim
            };
            self.layer.quads.push(Quad::round(area, ground, radius));
            let mark = icon_in(&area, Icon::Done, area.width, palette.on_accent);
            self.layer.icons.push(mark);
        } else {
            let ground = Quad::round(area, palette.field, radius);
            let edge = Quad::round(area, palette.dim, radius).filled(Fill::Edge(thin));
            self.layer.quads.extend([ground, edge]);
        }
    }

    /// A button, the first one on a page or another one.
    fn button(&mut self, (area, text, target, can_run): &Button, is_first: bool) {
        let palette = self.palette;
        let name = text.trim_end_matches(['\u{2026}', ' ']);
        self.tell(|| Part::new(Role::Button, name, *area).enabled(*can_run));
        let is_over = *can_run && self.over == Some(*target);
        let (ground, color) = match (is_first && *can_run, is_over) {
            (true, _) => (palette.accent, palette.on_accent),
            (false, true) => (palette.chosen, palette.name),
            (false, false) => (palette.button, palette.name),
        };
        let color = if *can_run { color } else { palette.dim };
        let radius = self.viewport.chrome.corner;
        self.layer.quads.push(Quad::round(*area, ground, radius));
        if is_first && is_over {
            let thin = self.viewport.scale.round().max(1.0);
            let edge = Quad::round(*area, palette.rail_mark, radius);
            self.layer.quads.push(edge.filled(Fill::Edge(thin)));
        }
        let font = &self.viewport.interface;
        let text = label::fitted(font, text, area.width / font.cell_width);
        let x = (area.x + ((area.width - self.width(&text)) / 2.0).max(0.0)).round();
        self.write(&text, x, area, area.x + area.width, color);
    }
}

impl Workspace {
    /// The names of the buttons for a commit.
    pub(super) fn names_for_commit(&self) -> [Cow<'static, str>; 2] {
        [("Commit", "Commit"), ("Commit and Push", "Commit und Push")]
            .map(|(english, german)| self.language.pick(english, german))
    }

    /// The small buttons at the end of the heading, which have an icon and, behind it, how
    /// many commits wait: what stands for the exchange with the server.
    pub(super) fn head_buttons(&self, layout: &Layout, viewport: &Viewport) -> Vec<HeadButton> {
        let status = self.versions.status();
        let upstream = status.and_then(|status| status.upstream.as_ref()?.apart);
        let (ahead, behind) = upstream.unwrap_or((0, 0));
        let has_server = self
            .known_repository()
            .is_some_and(|known| !known.own.remotes.is_empty());
        let mut all = vec![(Icon::Push, ahead, Target::Push, Command::Push)];
        if has_server {
            all.push((Icon::Pull, behind, Target::Pull, Command::Pull));
            all.push((Icon::Fetch, 0, Target::Fetch, Command::Fetch));
        }
        let (font, chrome) = (&viewport.interface, viewport.chrome);
        let side = row_height(viewport);
        let mut right = layout.head.x + layout.head.width;
        let button = |(icon, count, target, command): (Icon, usize, Target, Command)| {
            let count = counted(count);
            let text = label::width(font, &count) * font.cell_width;
            let width = side
                + if count.is_empty() {
                    0.0
                } else {
                    text.ceil() + chrome.inset
                };
            right -= width;
            HeadButton {
                area: Rect {
                    x: right,
                    y: layout.head.y + ((layout.head.height - side) / 2.0).round(),
                    width,
                    height: side,
                },
                icon,
                count,
                target,
                command,
            }
        };
        all.into_iter().map(button).collect()
    }

    /// What such a button does, with how many commits.
    fn name_of_head_button(&self, button: &HeadButton) -> String {
        let count = &button.count;
        let (one, many) = match (button.target, count.as_str()) {
            (Target::Push, "") => return "Push".to_owned(),
            (Target::Pull, "") => return "Pull".to_owned(),
            (Target::Fetch, _) => return "Fetch".to_owned(),
            (Target::Push, _) => (
                ("Push 1 commit", "1 Commit pushen"),
                (
                    format!("Push {count} commits"),
                    format!("{count} Commits pushen"),
                ),
            ),
            _ => (
                ("Pull 1 commit", "1 Commit pullen"),
                (
                    format!("Pull {count} commits"),
                    format!("{count} Commits pullen"),
                ),
            ),
        };
        if count == "1" {
            self.word(one.0, one.1)
        } else {
            self.word(&many.0, &many.1)
        }
    }

    /// Draws them; returns where the first one begins.
    fn draw_head_buttons(&self, layout: &Layout, brush: &mut Brush<'_>) -> f32 {
        let (palette, chrome) = (brush.palette, brush.viewport.chrome);
        let mut left = layout.head.x + layout.head.width - chrome.inset;
        for button in self.head_buttons(layout, brush.viewport) {
            let can_run = self.can_run(button.command);
            if can_run && brush.over == Some(button.target) {
                let ground = Quad::round(button.area, palette.hover, chrome.corner);
                brush.layer.quads.push(ground);
            }
            // What waits to be exchanged stands out.
            let color = match (can_run, button.count.is_empty()) {
                (false, _) => palette.dim,
                (true, true) => palette.secondary,
                (true, false) => palette.rail_mark,
            };
            let place = Rect {
                width: button.area.height,
                ..button.area
            };
            let mark = icon_in(&place, button.icon, chrome.icon, color);
            brush.layer.icons.push(mark);
            let x = place.x + place.width - (chrome.inset / 2.0).round();
            brush.write(&button.count, x, &button.area, f32::MAX, color);
            left = left.min(button.area.x);
            let name = self.name_of_head_button(&button);
            let keys = self.keys_of(button.command);
            brush.tell(|| {
                Part::new(Role::Button, name, button.area)
                    .enabled(can_run)
                    .unnamed(keys)
            });
        }
        left
    }

    /// The buttons of the view, each with its place.
    pub(super) fn changes_buttons(&self, layout: &Layout, viewport: &Viewport) -> Vec<Button> {
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let state = self.state_of_repository();
        let cancel = pick("Cancel", "Abbrechen");
        let row = |area: &Rect, texts: Vec<(String, Target, bool)>, at_end: bool| {
            let names: Vec<String> = texts.iter().map(|(text, ..)| text.clone()).collect();
            let areas = Layout::buttons_in(area, &names, at_end, viewport);
            let own = areas.into_iter().zip(texts);
            own.map(|(area, (text, target, can_run))| (area, text, target, can_run))
                .collect::<Vec<Button>>()
        };
        let mut buttons = if self.is_acting() {
            row(&layout.buttons, vec![(cancel, Target::Stop, true)], true)
        } else {
            let can_run = self.can_commit();
            let texts = if self.changes.amends.is_some() {
                vec![(
                    pick("Amend Commit", "Commit ändern"),
                    Target::Commit,
                    can_run,
                )]
            } else {
                let names = self.names_for_commit().into_iter().map(String::from);
                let targets = [Target::Commit, Target::CommitAndPush];
                let texts = names.zip(targets);
                texts
                    .map(|(name, target)| (name, target, can_run))
                    .collect()
            };
            row(&layout.buttons, texts, false)
        };
        if state != State::Usual {
            let area = layout.buttons_of_state(viewport);
            let can_run = !self.is_acting();
            let name = state_name(state);
            let abort = pick(&format!("Abort {name}"), &format!("{name} abbrechen"));
            let mut texts = vec![(abort, Target::Abort, can_run)];
            // A merge goes on with the commit.
            if state != State::Merge {
                texts.insert(
                    0,
                    (pick("Continue", "Fortsetzen"), Target::Continue, can_run),
                );
            }
            buttons.extend(row(&area, texts, false));
        }
        // The box for Amend stands at the end of the row above the message.
        if state == State::Usual && !self.changes.log.commits.is_empty() {
            let font = &viewport.interface;
            let text = "Amend".to_owned();
            let tick = Layout::tick_in(&layout.label, viewport);
            let gap = viewport.chrome.inset;
            let width = label::width(font, &text).mul_add(font.cell_width, tick.width + 2.0 * gap);
            let area = Rect {
                x: (layout.label.x + layout.label.width - width - gap).round(),
                width: width.ceil(),
                ..layout.label
            };
            buttons.push((area, text, Target::Amend, !self.is_acting()));
        }
        buttons
    }

    /// Those that a window without a repository has.
    fn buttons_without_repository(&self, layout: &Layout, viewport: &Viewport) -> Vec<Button> {
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let mut texts = Vec::new();
        let has_none = self.versions.failure().is_none();
        if has_none && self.tree.is_some() {
            let create = pick("Create Repository", "Repository erstellen");
            texts.push((create, Target::Create));
        }
        if has_none {
            texts.push((pick("Clone…", "Klonen …"), Target::Clone));
        }
        if let Some(Failure::Missing(_)) = self.versions.failure() {
            texts.push((pick("Install Git…", "Git installieren …"), Target::Install));
        }
        if self.needs_trust() {
            texts.push((pick("Allow…", "Zulassen …"), Target::Trust));
        }
        let rows = self.rows_without_repository(layout, viewport).len();
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let text = rows as f32 * viewport.interface.line_height;
        let mut top = (layout.files.y + text + 2.0 * viewport.chrome.inset).round();
        // One below the other, because their names are long.
        let button = |(text, target): (String, Target)| {
            let row = Rect {
                y: top,
                height: layout.row,
                ..layout.files
            };
            top += layout.row + viewport.chrome.inset;
            let areas = Layout::buttons_in(&row, std::slice::from_ref(&text), false, viewport);
            let area = areas.into_iter().next().unwrap_or(row);
            (area, text, target, true)
        };
        texts.into_iter().map(button).collect()
    }

    /// The part at the point `at` in a window without a repository.
    pub(super) fn target_without_repository(
        &self,
        (x, y): (f32, f32),
        layout: &Layout,
        viewport: &Viewport,
    ) -> Option<Target> {
        let buttons = self.buttons_without_repository(layout, viewport);
        let mut buttons = buttons.iter();
        let is_at = |(area, ..): &&Button| crate::workspace::fields::contains(area, x, y);
        buttons.find(is_at).map(|(_, _, target, _)| *target)
    }

    /// What the view says where nothing is known of a repository.
    fn missing_repository(&self) -> String {
        match self.versions.failure() {
            Some(failure) => told(failure, self.language),
            None => {
                let text = self.language.pick(
                    "This folder is not part of a Git repository.",
                    "Dieser Ordner gehört zu keinem Git-Repository.",
                );
                text.into_owned()
            }
        }
    }

    /// That in the rows in which it shows.
    fn rows_without_repository(&self, layout: &Layout, viewport: &Viewport) -> Vec<String> {
        const MOST: usize = 6;
        let font = &viewport.interface;
        let width = layout.head.width - 2.0 * viewport.chrome.inset;
        let text = self.missing_repository();
        let rows = label::in_rows(font, &text, width / font.cell_width, MOST);
        rows.into_iter().map(Cow::into_owned).collect()
    }

    /// Draws the view into `frame`, in the place of the tree.
    pub(in crate::workspace) fn draw_changes(&mut self, viewport: &Viewport, frame: &mut Frame) {
        let Some(layout) = self.changes_layout(viewport) else {
            return;
        };
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: self.tree_width(viewport),
            height: viewport.area().height,
        };
        let over = match self.pointer.spot() {
            Some(Spot::Changes(target)) => Some(target),
            _ => None,
        };
        let mut brush = Brush {
            viewport,
            palette: viewport.palette(),
            layer: Layer {
                clip: Some(area),
                ..Layer::default()
            },
            over,
        };
        let has_keys = self.keys == Keys::Changes && !self.has_box();
        if self.versions.status().is_none() {
            self.draw_missing(&layout, &mut brush);
            if viewport.describes {
                let area = Rect {
                    height: brush.viewport.interface.line_height,
                    ..layout.files
                };
                let said = Part::new(Role::Label, self.missing_repository(), area);
                let parts = std::mem::take(&mut brush.layer.parts);
                let own = Part::new(Role::Group, self.word("Changes", "Änderungen"), area);
                frame.parts.push(own.with([said]).with(parts));
            }
            frame.layers.push(brush.layer);
            return;
        }
        self.draw_files(&layout, has_keys, &mut brush);
        self.draw_message(&layout, has_keys, &mut brush);
        let mut requests = None;
        if self.can_have_requests() && layout.shown_commits() > 0 {
            self.draw_words_of_log(&layout, &mut brush);
        }
        if self.shows_requests() {
            requests = Some(self.draw_requests(&layout, (has_keys, over), viewport));
        } else {
            self.draw_log(&layout, has_keys, &mut brush);
        }
        let mut parts = std::mem::take(&mut brush.layer.parts);
        frame.layers.push(brush.layer);
        if let Some(mut requests) = requests {
            parts.append(&mut requests.parts);
            frame.layers.push(requests);
        }
        self.draw_text_of_message(&layout, has_keys, viewport, frame);
        if viewport.describes {
            // The message stands between the files and the buttons, as it is drawn.
            let message = frame.parts.pop();
            let mut parts: Vec<Part> = parts.into_iter().chain(message).collect();
            put_in_order(&mut parts, |part| part);
            let name = self.word("Changes", "Änderungen");
            let own = Part::new(Role::Group, name, area).keyed("changes");
            frame.parts.push(own.with(parts));
        }
    }

    fn draw_missing(&self, layout: &Layout, brush: &mut Brush<'_>) {
        let palette = brush.palette;
        let inset = brush.viewport.chrome.inset;
        let title = self.language.pick("Changes", "Änderungen");
        let left = layout.head.x + inset;
        let right = layout.head.x + layout.head.width - inset;
        brush.write(&title, left, &layout.head, right, palette.dim);
        let font = &brush.viewport.interface;
        let rows = self.rows_without_repository(layout, brush.viewport);
        let mut area = Rect {
            height: font.line_height,
            ..layout.files
        };
        for row in rows {
            brush.write(&row, left, &area, right, palette.secondary);
            area.y += font.line_height;
        }
        for button in self.buttons_without_repository(layout, brush.viewport) {
            let is_first = matches!(button.2, Target::Create | Target::Install | Target::Trust);
            brush.button(&button, is_first);
        }
    }

    /// The heading, what goes on in the repository, and the files.
    fn draw_files(&self, layout: &Layout, has_keys: bool, brush: &mut Brush<'_>) {
        let palette = brush.palette;
        let chrome = brush.viewport.chrome;
        let Some(status) = self.versions.status() else {
            return;
        };
        let (left, right) = (
            layout.head.x + chrome.inset,
            layout.head.x + layout.head.width - chrome.inset,
        );
        let title = self.language.pick("Changes", "Änderungen");
        let end = self.draw_head_buttons(layout, brush) - chrome.inset;
        let x = brush.write(&title, left, &layout.head, end, palette.dim);
        if !status.changes.is_empty() {
            let more = if status.is_cut { "+" } else { "" };
            let count = format!("{}{more}", status.changes.len());
            let x = x + brush.width("  ").max(chrome.inset);
            brush.write(&count, x, &layout.head, end, palette.dim);
        }
        if status.state != State::Usual {
            let name = state_name(status.state);
            let conflicts = status.changes.iter();
            let conflicts = conflicts.filter(|change| change.kind == Kind::Conflicted);
            let (english, german) = match conflicts.count() {
                0 => (
                    format!("{name} in progress"),
                    format!("{name} nicht abgeschlossen"),
                ),
                1 => (
                    format!("{name}: 1 file in conflict"),
                    format!("{name}: 1 Datei mit Konflikten"),
                ),
                count => (
                    format!("{name}: {count} files in conflict"),
                    format!("{name}: {count} Dateien mit Konflikten"),
                ),
            };
            let row = Rect {
                height: layout.row,
                ..layout.state
            };
            let text = self.language.pick(&english, &german);
            let color = if status.has_conflicts() {
                palette.failed
            } else {
                palette.name
            };
            brush.write(&text, left, &row, right, color);
            brush.tell(|| {
                Part::new(Role::Label, text.as_ref(), row)
                    .keyed("state")
                    .live()
            });
        }
        if status.changes.is_empty() {
            let text = self.language.pick("No changes", "Keine Änderungen");
            let row = layout.row_of(&layout.files, 0);
            brush.write(&text, left, &row, right, palette.secondary);
            let has_keys = has_keys && self.changes.focus == Focus::Files;
            brush.tell(|| Part::new(Role::Label, text.as_ref(), row).focused(has_keys));
            return;
        }
        let list = self.changes.files;
        let has_keys = has_keys && self.changes.focus == Focus::Files;
        let mut told = Part::new(
            Role::List,
            self.word("Changed Files", "Geänderte Dateien"),
            layout.files,
        )
        .valued(status.changes.len().to_string());
        let shown = status.changes.iter().enumerate().skip(list.first);
        for (index, change) in shown.take(layout.shown_files()) {
            let row = layout.row_of(&layout.files, index - list.first);
            let is_over = matches!(
                brush.over,
                Some(Target::File(own) | Target::Tick(own)) if own == index
            );
            brush.ground(row, index == list.chosen, has_keys, is_over);
            let is_ticked = self.changes.is_ticked(change, status.state);
            let can_change = !is_part_of(change, status.state);
            let tick = Layout::tick_in(&row, brush.viewport);
            brush.tick(tick, is_ticked, can_change);
            if brush.viewport.describes {
                let path = change.path.trim_end_matches('/');
                let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
                let state = state_of(change.kind, self.language);
                let is_chosen = index == list.chosen;
                let mut own = Part::new(Role::ListItem, name, row).keyed(path);
                // The box is what Space ticks.
                own.opens_at = Some((tick.x + tick.width / 2.0, tick.y + tick.height / 2.0));
                let own = own.about(joined([&state, folder])).on(is_ticked);
                let own = own.placed(index, status.changes.len());
                let own = own.selected(is_chosen).focused(is_chosen && has_keys);
                told.parts.push(own);
            }
            let left = tick.x + tick.width + chrome.inset;
            let changed = (change.path.as_str(), change.kind, change.is_module);
            draw_changed_file(changed, left, &row, brush.viewport, &mut brush.layer);
        }
        brush.tell(|| told);
    }

    /// What stands above the message, its field and the buttons.
    fn draw_message(&self, layout: &Layout, has_keys: bool, brush: &mut Brush<'_>) {
        let palette = brush.palette;
        let chrome = brush.viewport.chrome;
        let left = layout.label.x + chrome.inset;
        let buttons = self.changes_buttons(layout, brush.viewport);
        let amend = buttons
            .iter()
            .find(|(_, _, target, _)| *target == Target::Amend);
        let right = amend.map_or(layout.label.x + layout.label.width, |(area, ..)| area.x);
        let title = self.language.pick("Message", "Nachricht");
        brush.write(
            &title,
            left,
            &layout.label,
            right - chrome.inset,
            palette.dim,
        );
        if let Some((area, text, ..)) = amend {
            let tick = Layout::tick_in(area, brush.viewport);
            brush.tick(tick, self.changes.amends.is_some(), true);
            let x = tick.x + tick.width + chrome.inset;
            let is_over = brush.over == Some(Target::Amend);
            let color = if is_over { palette.name } else { palette.dim };
            brush.write(text, x, area, f32::MAX, color);
            let is_on = self.changes.amends.is_some();
            brush.tell(|| Part::new(Role::CheckBox, text.as_str(), *area).on(is_on));
        }
        let is_in = has_keys && self.changes.focus == Focus::Message;
        let thin = brush.viewport.scale.round().max(1.0);
        let (edge, thick) = if is_in {
            (
                palette.accent,
                (1.5 * brush.viewport.scale).round().max(1.0),
            )
        } else {
            (palette.field_line, thin)
        };
        let ground = Quad::round(layout.field, palette.field, chrome.corner);
        let line = Quad::round(layout.field, edge, chrome.corner).filled(Fill::Edge(thick));
        brush.layer.quads.extend([ground, line]);
        if let Some(text) = self.acting_text() {
            let stop = buttons
                .iter()
                .find(|(_, _, target, _)| *target == Target::Stop);
            let right = stop.map_or(f32::MAX, |(area, ..)| area.x - chrome.inset);
            brush.write(&text, left, &layout.buttons, right, palette.name);
            let area = layout.buttons;
            brush.tell(|| Part::new(Role::Label, text, area).keyed("acting").live());
        }
        let others = buttons
            .iter()
            .filter(|(_, _, target, _)| *target != Target::Amend);
        for button in others {
            brush.button(
                button,
                matches!(button.2, Target::Commit | Target::Continue),
            );
        }
    }

    /// The text of the message in its field.
    fn draw_text_of_message(
        &mut self,
        layout: &Layout,
        has_keys: bool,
        viewport: &Viewport,
        frame: &mut Frame,
    ) {
        let view = Self::message_viewport(layout, viewport);
        let is_quiet = !(has_keys && self.changes.focus == Focus::Message);
        let extras = Extras {
            is_quiet,
            composed: self.composition.as_ref().filter(|_| !is_quiet),
            ..Extras::default()
        };
        let mut own = self.changes.message.frame_with(&view, extras, Vec::new());
        shift(&mut own, layout.message.x, layout.message.y);
        for layer in &mut own.layers {
            layer.size = Some(viewport.interface.size);
            layer.font = FontUse::TEXT;
        }
        frame.layers.append(&mut own.layers);
        for mut part in own.parts {
            part.name = self.word("Commit Message", "Commit-Nachricht");
            part.rect = layout.field;
            part.state.has_keys = !is_quiet;
            frame.parts.push(part.keyed("message"));
        }
    }

    /// The two words above the list, of which the one counts whose list shows.
    fn draw_words_of_log(&self, layout: &Layout, brush: &mut Brush<'_>) {
        let (palette, chrome) = (brush.palette, brush.viewport.chrome);
        let area = layout.log_head;
        let thin = brush.viewport.scale.round().max(1.0);
        let ground = Quad::round(area, palette.field, chrome.corner);
        let edge = Quad::round(area, palette.field_line, chrome.corner);
        brush
            .layer
            .quads
            .extend([ground, edge.filled(Fill::Edge(thin))]);
        let requests = match self.count_of_requests() {
            Some(count) => format!("{} {count}", self.name_of_requests()),
            None => self.name_of_requests().to_owned(),
        };
        let words = [self.word("History", "Verlauf"), requests];
        let targets = [Target::History, Target::Requests];
        let chosen = usize::from(self.shows_requests());
        let mut told = Vec::new();
        let around = (2.0 * brush.viewport.scale).round();
        for (index, place) in layout.words_of_log().into_iter().enumerate() {
            let own = Rect {
                x: place.x + around,
                y: place.y + around,
                width: 2.0f32.mul_add(-around, place.width),
                height: 2.0f32.mul_add(-around, place.height),
            };
            let is_chosen = index == chosen;
            let is_over = brush.over == Some(targets[index]);
            let color = match (is_chosen, is_over) {
                (true, _) => Some(palette.chosen),
                (false, true) => Some(palette.hover),
                (false, false) => None,
            };
            let radius = (chrome.corner - around).max(0.0);
            if let Some(color) = color {
                brush.layer.quads.push(Quad::round(own, color, radius));
            }
            let font = &brush.viewport.interface;
            let room = (own.width - 2.0 * chrome.inset) / font.cell_width;
            let text = label::fitted(font, &words[index], room.max(0.0)).into_owned();
            let x = (own.x + (own.width - brush.width(&text)) / 2.0).round();
            let color = if is_chosen {
                palette.name
            } else {
                palette.secondary
            };
            brush.write(&text, x, &own, f32::MAX, color);
            let word = Part::new(Role::Option, words[index].as_str(), own).keyed(index);
            told.push(word.placed(index, words.len()).selected(is_chosen));
        }
        let name = self.word("List", "Liste");
        brush.tell(|| {
            let own = Part::new(Role::Choice, name, area);
            own.valued(words[chosen].as_str()).with(told)
        });
    }

    /// The commits.
    fn draw_log(&self, layout: &Layout, has_keys: bool, brush: &mut Brush<'_>) {
        if layout.shown_commits() == 0 {
            return;
        }
        if !self.can_have_requests() {
            self.draw_head_of_log(layout, brush);
        }
        self.draw_commits(layout, has_keys, brush);
    }

    /// What stands above the commits of a repository whose server has no requests.
    fn draw_head_of_log(&self, layout: &Layout, brush: &mut Brush<'_>) {
        let palette = brush.palette;
        let chrome = brush.viewport.chrome;
        let (left, right) = (
            layout.log_head.x + chrome.inset,
            layout.log_head.x + layout.log_head.width - chrome.inset,
        );
        let title = self.language.pick("History", "Verlauf");
        let end = brush.write(&title, left, &layout.log_head, right, palette.dim);
        let status = self.versions.status();
        if let Some(branch) = status.and_then(|status| status.branch.as_ref()) {
            let font = &brush.viewport.interface;
            let room = (right - end) / font.cell_width - 2.0;
            let branch = label::fitted(font, branch, room.max(0.0)).into_owned();
            brush.write_to(&branch, right, &layout.log_head, palette.dim);
        }
        let branch = status.and_then(|status| status.branch.clone());
        let head = layout.log_head;
        brush.tell(|| {
            let name = joined([&title, &branch.unwrap_or_default()]);
            Part::new(Role::Heading, name, head)
        });
    }

    fn draw_commits(&self, layout: &Layout, has_keys: bool, brush: &mut Brush<'_>) {
        let palette = brush.palette;
        let chrome = brush.viewport.chrome;
        let (left, right) = (
            layout.log.x + chrome.inset,
            layout.log.x + layout.log.width - chrome.inset,
        );
        let commits = &self.changes.log.commits;
        if commits.is_empty() && self.changes.log.is_known_empty() {
            let text = self.language.pick("No commits yet", "Noch keine Commits");
            let row = layout.row_of(&layout.log, 0);
            brush.write(&text, left, &row, right, palette.secondary);
            brush.tell(|| Part::new(Role::Label, text.as_ref(), row));
            return;
        }
        let mut told = Part::new(Role::List, self.word("Commits", "Commits"), layout.log);
        let now = seconds_now();
        let moment = |at: i64| Moment::of(at, self.changes.log.ahead);
        let list = self.changes.commits;
        let has_keys = has_keys && self.changes.focus == Focus::Log;
        let shown = commits.iter().enumerate().skip(list.first);
        for (index, commit) in shown.take(layout.shown_commits()) {
            let row = layout.row_of(&layout.log, index - list.first);
            let is_over = brush.over == Some(Target::Commits(index));
            brush.ground(row, index == list.chosen && has_keys, has_keys, is_over);
            let ago = moment(commit.at).ago(moment(now), now - commit.at, self.language);
            let end = brush.write(&ago, left, &row, right, palette.dim);
            let x = end + chrome.inset;
            brush.write(&commit.subject, x, &row, right, palette.name);
            if brush.viewport.describes {
                let is_chosen = index == list.chosen;
                let own = Part::new(Role::ListItem, commit.subject.as_str(), row).keyed(index);
                let own = own.about(ago).placed(index, commits.len());
                let is_focused = is_chosen && has_keys;
                told.parts.push(own.selected(is_chosen).focused(is_focused));
            }
        }
        brush.tell(|| told);
    }
}
