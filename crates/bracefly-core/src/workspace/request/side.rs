//! The left side of the page of a request: its title, who made it and when, its branches,
//! two buttons, and below them the checks, the reviews and the files, one below the other as
//! high as they are. All of it scrolls together.

use super::super::changes::{facts_of, state_of_checks};
use super::super::describing::{joined, state_of};
use super::super::pointer::Spot;
use super::super::repository::accounts::shown;
use super::super::repository::{draw_changed_file, told};
use super::super::sheet::{Sheet, Style};
use super::super::sides::Side;
use super::super::{Workspace, earlier, page};
use super::{Page, parts};
use crate::access::{Part, Role};
use crate::frame::{Color, FontUse, Frame, Quad, Rect, Viewport};
use crate::git::Failure;
use crate::git::service::{Check, Checks, Opinion, Stage, Standing};
use crate::icons::Icon;
use crate::programs::command::open_to_see;

/// The room beside the texts, and between the parts, in pixels of the measures.
const BESIDE: f32 = 14.0;
const ABOVE: f32 = 14.0;
const BETWEEN: f32 = 10.0;
/// The heights of a row and of a button, and the side of an icon.
const ROW: f32 = 26.0;
const BUTTON: f32 = 28.0;
const ICON: f32 = 16.0;
/// How far the ground of a row stands from the edges, and the radius of its corners.
const INSET: f32 = 6.0;
const CORNER: f32 = 6.0;
/// The title.
const TITLE: Style = Style::of(FontUse::HEADING, 15.0, 21.0);
/// How many checks show one by one; of more, those that passed are counted.
const CHECKS: usize = 8;

/// A part of the page that answers to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Target {
    /// The two buttons: to check it out, and to show it in the browser.
    CheckOut,
    Browser,
    /// A check with a page of its own, by its place.
    Check(usize),
    /// The description, and a file, by its place.
    Text,
    File(usize),
    /// What signs in at the server, and what asks for the missing once more.
    SignIn,
    Again,
    /// A part of the comparison.
    Files(earlier::Target),
}

/// `seconds` as a clock shows them: `1:12`, or `1:02:03`.
fn clock(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Which of `checks` show one by one, by their places, and of the others how many there are
/// of each kind.
fn listed(checks: &[Check]) -> (Vec<usize>, Vec<(Standing, usize)>) {
    let all = 0..checks.len();
    if checks.len() <= CHECKS {
        return (all.collect(), Vec::new());
    }
    let is_quiet = |index: &usize| checks[*index].standing > Standing::Running;
    let (quiet, loud): (Vec<usize>, Vec<usize>) = all.partition(is_quiet);
    let mut counts: Vec<(Standing, usize)> = Vec::new();
    for index in quiet {
        let standing = checks[index].standing;
        match counts.iter_mut().find(|(own, _)| *own == standing) {
            Some((_, count)) => *count += 1,
            None => counts.push((standing, 1)),
        }
    }
    counts.sort_unstable();
    (loud, counts)
}

/// The left side while it is being laid out.
struct Brush<'a, 'b> {
    sheet: Sheet<'a, Target>,
    workspace: &'b Workspace,
    page: &'b Page,
    /// Its left edge and its width without the room beside the texts, and where the next
    /// part begins.
    left: f32,
    width: f32,
    top: f32,
    /// Whether the page has the keys, and whether the user is signed in at its server.
    has_keys: bool,
    has_server: bool,
}

impl Brush<'_, '_> {
    /// The next part, `height` pixels high.
    fn next(&mut self, height: f32) -> Rect {
        let area = Rect {
            x: self.left,
            y: self.top,
            width: self.width,
            height,
        };
        self.top += height;
        area
    }

    /// Leaves `pixels` of the measures free.
    fn leave(&mut self, pixels: f32) {
        self.top += self.sheet.px(pixels);
    }

    /// `text` in as many rows as it takes.
    fn write(&mut self, text: &str, style: Style, color: Color, role: Role) {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = self.sheet.rows_of(text, style, self.width).len() as f32;
        let height = rows * self.sheet.px(style.line);
        let area = self.next(height);
        let start = (area.x, area.y);
        self.sheet.write_rows(text, style, start, area.width, color);
        self.sheet.tell(area, || {
            let part = Part::new(role, text, area);
            if role == Role::Heading {
                part.deep(0)
            } else {
                part
            }
        });
    }

    /// A row that takes the whole width, with its ground where it `is_chosen` or under the
    /// pointer.
    fn row(&mut self, target: Option<Target>, is_chosen: bool) -> Rect {
        let height = self.sheet.px(ROW);
        let area = self.next(height);
        let around = self.sheet.px(BESIDE - INSET);
        let whole = Rect {
            x: area.x - around,
            width: 2.0f32.mul_add(around, area.width),
            ..area
        };
        let palette = self.sheet.palette;
        let ground = match (is_chosen, self.has_keys) {
            (true, true) => Some(palette.chosen),
            (true, false) => Some(palette.chosen_unfocused),
            _ => target
                .is_some_and(|target| self.sheet.is_over(target))
                .then_some(palette.hover),
        };
        if let Some(ground) = ground {
            self.sheet.fill(whole, ground, CORNER);
        }
        if let Some(target) = target {
            self.sheet.place(whole, target);
        }
        area
    }

    /// The heading of a part: `text` at the left, and at the right what it comes to.
    fn heading(&mut self, text: &str, ends: &[(String, Color)]) {
        self.leave(BETWEEN);
        let height = self.sheet.px(ROW);
        let area = self.next(height);
        let palette = self.sheet.palette;
        let mut right = area.x + area.width;
        let gap = self.sheet.px(6.0);
        for (end, color) in ends.iter().rev() {
            let width = self.sheet.width(end, Style::SMALL);
            let x = (right - width).round();
            let room = Rect {
                width: width + self.sheet.px(2.0),
                x,
                ..area
            };
            self.sheet.write(end, Style::SMALL, x, room, *color);
            right = x - gap;
        }
        let room = Rect {
            width: (right - area.x).max(0.0),
            ..area
        };
        self.sheet
            .write(text, Style::SMALL, area.x, room, palette.secondary);
        self.sheet.tell(area, || {
            let ends: Vec<&str> = ends.iter().map(|(end, _)| &**end).collect();
            Part::new(Role::Heading, text, area)
                .deep(1)
                .about(ends.join(" "))
        });
    }

    /// A row with an icon, a text and what stands at its end.
    fn line(
        &mut self,
        target: Option<Target>,
        (icon, color): (Icon, Color),
        text: &str,
        end: &str,
    ) {
        let area = self.row(target, false);
        let palette = self.sheet.palette;
        let side = Rect {
            width: self.sheet.px(ICON),
            ..area
        };
        self.sheet.icon(side, icon, ICON, color);
        let gap = self.sheet.px(8.0);
        let left = side.x + side.width + gap;
        let right = area.x + area.width;
        // Where both have too little room, neither gets less than half of it.
        let half = ((right - left) / 2.0).round();
        let text_width = self.sheet.width(text, Style::PLAIN).ceil();
        let most = (right - left - text_width - gap).max(half);
        let width = self.sheet.width(end, Style::SMALL).ceil().min(most);
        let x = (right - width).round();
        let own = Rect {
            x,
            width: width + self.sheet.px(1.0),
            ..area
        };
        self.sheet.write(end, Style::SMALL, x, own, palette.dim);
        let room = Rect {
            width: (x - gap - area.x).max(0.0),
            ..area
        };
        self.sheet
            .write(text, Style::PLAIN, left, room, palette.name);
        self.sheet
            .tell(area, || Part::new(Role::ListItem, text, area).about(end));
    }

    /// The buttons side by side, or one below the other where there is too little room.
    fn buttons(&mut self, buttons: &[(String, Target, bool, bool)]) {
        let (height, gap) = (self.sheet.px(BUTTON), self.sheet.px(8.0));
        let widths: Vec<f32> = { buttons.iter() }
            .map(|(text, ..)| {
                let own = self.sheet.width(text, Style::PLAIN);
                2.0f32.mul_add(self.sheet.px(12.0), own).ceil()
            })
            .collect();
        let whole: f32 = widths.iter().sum::<f32>() + gap;
        let is_beside = whole <= self.width;
        let mut x = self.left;
        for (index, (text, target, is_main, can_run)) in buttons.iter().enumerate() {
            if index > 0 && !is_beside {
                self.top += height + gap;
                x = self.left;
            }
            let area = Rect {
                x,
                y: self.top,
                width: widths[index].min(self.width),
                height,
            };
            x += area.width + gap;
            let palette = self.sheet.palette;
            let is_over = *can_run && self.sheet.is_over(*target);
            let (ground, color) = match (*is_main && *can_run, is_over) {
                (true, _) => (palette.accent, palette.on_accent),
                (false, true) => (palette.chosen, palette.name),
                (false, false) if *can_run => (palette.button, palette.name),
                (false, false) => (palette.button, palette.dim),
            };
            self.sheet.fill(area, ground, CORNER);
            self.sheet.write_middle(text, Style::PLAIN, area, color);
            if *can_run {
                self.sheet.place(area, *target);
            }
            self.sheet.tell(area, || {
                let name = text.trim_end_matches(['\u{2026}', ' ']);
                Part::new(Role::Button, name, area).enabled(*can_run)
            });
        }
        self.top += height;
    }

    /// What the request is, and what one can do with it.
    fn head(&mut self) {
        let palette = self.sheet.palette;
        let (page, workspace) = (self.page, self.workspace);
        let opened = &page.opened;
        self.leave(ABOVE);
        let title = open_to_see(&opened.title);
        self.write(&title, TITLE, palette.name, Role::Heading);
        self.leave(4.0);
        let language = workspace.language;
        let moment = |at: i64| workspace.time_ago(at);
        let mut facts = facts_of(opened, page.service, moment, language);
        let stage = match page.details.as_ref().map(|details| details.stage) {
            Some(Stage::Merged) => workspace.word("Merged", "Gemergt"),
            Some(Stage::Closed) => workspace.word("Closed", "Geschlossen"),
            _ => String::new(),
        };
        if !stage.is_empty() {
            facts = format!("{facts} \u{B7} {stage}");
        }
        self.write(&facts, Style::SMALL, palette.dim, Role::Label);
        self.leave(6.0);
        let (from, into) = (open_to_see(&opened.branch), open_to_see(&opened.into));
        let branches = format!("{from} \u{2192} {into}");
        self.write(&branches, Style::CODE, palette.secondary, Role::Label);
        self.leave(BETWEEN + 2.0);
        let is_out = workspace.is_checked_out(page.service, opened);
        let check_out = if is_out {
            workspace.word("Checked Out", "Ausgecheckt")
        } else {
            workspace.word("Check Out", "Auschecken")
        };
        let browser = workspace.word("Open in Browser", "Im Browser öffnen");
        let can_check_out = !is_out && !workspace.is_acting();
        self.buttons(&[
            (check_out, Target::CheckOut, !is_out, can_check_out),
            (browser, Target::Browser, false, true),
        ]);
    }

    /// The button that asks for the missing once more.
    fn again(&mut self) {
        self.leave(BETWEEN);
        let text = self.workspace.word("Try Again", "Erneut versuchen");
        self.buttons(&[(text, Target::Again, false, true)]);
    }

    /// Why the server says nothing more, or that it is being asked.
    fn trouble(&mut self) {
        let (page, workspace) = (self.page, self.workspace);
        let palette = self.sheet.palette;
        let host = shown(&page.project.site);
        if !self.has_server {
            self.leave(BETWEEN);
            let text = workspace.word("Sign In\u{2026}", "Anmelden \u{2026}");
            self.buttons(&[(text, Target::SignIn, false, true)]);
        } else if let Some(trouble) = &page.trouble {
            self.leave(BETWEEN);
            let text = trouble.told(&host, workspace.language);
            self.write(&text, Style::SMALL, palette.failed, Role::Label);
            if trouble.is_about_sign_in() {
                self.leave(BETWEEN);
                let text = workspace.word("Sign In Again\u{2026}", "Erneut anmelden \u{2026}");
                self.buttons(&[(text, Target::SignIn, false, true)]);
            } else {
                self.again();
            }
        } else if page.details.is_none() {
            self.leave(BETWEEN);
            let text = workspace.word("Loading\u{2026}", "Wird geladen \u{2026}");
            self.write(&text, Style::SMALL, palette.dim, Role::Label);
        }
    }

    /// The checks: all of a few, and of many those that need somebody.
    fn checks(&mut self) {
        let (page, workspace) = (self.page, self.workspace);
        let Some(details) = &page.details else {
            return;
        };
        if details.checks.is_empty() && page.opened.checks == Checks::None {
            return;
        }
        let palette = self.sheet.palette;
        let name = page.service.checks();
        let (_, color, _) = state_of_checks(page.opened.checks, palette);
        let state = match page.opened.checks {
            Checks::None => String::new(),
            Checks::Running => workspace.word("running", "läuft"),
            Checks::Passed => workspace.word("passed", "bestanden"),
            Checks::Failed => workspace.word("failed", "fehlgeschlagen"),
        };
        self.heading(name, &[(state, color)]);
        let (listed, others) = listed(&details.checks);
        for index in listed {
            let check = &details.checks[index];
            let target = check.page.map(|_| Target::Check(index));
            let end = match (check.standing, check.took) {
                (Standing::Failed | Standing::Passed, Some(took)) => clock(took),
                (standing, _) => workspace.name_of_standing(standing),
            };
            let icon = icon_of(check.standing, &self.sheet);
            self.line(target, icon, &open_to_see(&check.name), &end);
        }
        for (standing, count) in others {
            let icon = icon_of(standing, &self.sheet);
            let text = workspace.count_of_checks(standing, count);
            self.line(None, icon, &text, "");
        }
    }

    /// The reviewers and what each of them thinks.
    fn reviews(&mut self) {
        let (page, workspace) = (self.page, self.workspace);
        let reviews = page.details.as_ref().map(|details| &details.reviews);
        let Some(reviews) = reviews.filter(|reviews| !reviews.is_empty()) else {
            return;
        };
        self.heading("Reviews", &[]);
        let palette = self.sheet.palette;
        for review in reviews {
            let (icon, color, english, german) = match review.opinion {
                Opinion::Asked => (Icon::Pending, palette.dim, "requested", "angefragt"),
                Opinion::Commented => (Icon::Lines, palette.dim, "commented", "kommentiert"),
                Opinion::Approved => (Icon::Passed, palette.added, "approved", "genehmigt"),
                Opinion::Refused => (
                    Icon::Failed,
                    palette.failed,
                    "changes requested",
                    "Änderungen verlangt",
                ),
            };
            let end = workspace.word(english, german);
            self.line(None, (icon, color), &open_to_see(&review.who), &end);
        }
    }

    /// The description and the files, of which one shows at the right.
    fn files(&mut self) {
        let (page, workspace) = (self.page, self.workspace);
        let palette = self.sheet.palette;
        let count = page.files.files().count();
        let mut ends = Vec::new();
        let (came, gone) = page.fetched.as_ref().map_or((0, 0), |own| own.sizes);
        if came > 0 {
            ends.push((format!("+{came}"), palette.added));
        }
        if gone > 0 {
            ends.push((format!("\u{2212}{gone}"), palette.failed));
        }
        let mut name = workspace.word("Files", "Dateien");
        if count > 0 {
            name = format!("{name} {count}");
        }
        self.heading(&name, &ends);
        let text = workspace.word("Description", "Beschreibung");
        let row = self.row(Some(Target::Text), page.shows_text);
        let side = Rect {
            width: self.sheet.px(ICON),
            ..row
        };
        self.sheet.icon(side, Icon::Lines, ICON, palette.dim);
        let left = side.x + side.width + self.sheet.px(8.0);
        self.sheet
            .write(&text, Style::PLAIN, left, row, palette.name);
        let has_keys = self.has_keys;
        let top = row.y;
        let mut told = Vec::new();
        if self.sheet.viewport.describes && self.sheet.shows(row.y, row.height) {
            let part = Part::new(Role::ListItem, text, row).keyed("text");
            let part = part.selected(page.shows_text).placed(0, count + 1);
            told.push(part.focused(page.shows_text && has_keys));
        }
        let chosen = page.files.chosen_file().filter(|_| !page.shows_text);
        for (index, file) in page.files.files().enumerate() {
            let is_chosen = chosen == Some(index);
            let row = self.row(Some(Target::File(index)), is_chosen);
            if !self.sheet.shows(row.y, row.height) {
                continue;
            }
            let viewport = self.sheet.viewport;
            let changed = (file.path.as_str(), file.kind, false);
            // The letter at the end stands as far from the edge as the texts.
            let own = Rect {
                width: row.width + viewport.chrome.inset,
                ..row
            };
            draw_changed_file(changed, row.x, &own, viewport, self.sheet.ground());
            if !viewport.describes {
                continue;
            }
            let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
            let state = state_of(file.kind, workspace.language);
            let part = Part::new(Role::ListItem, name, row).keyed(&file.path);
            let part = part
                .about(joined([&state, folder]))
                .placed(index + 1, count + 1);
            told.push(part.selected(is_chosen).focused(is_chosen && has_keys));
        }
        let area = Rect {
            y: top,
            height: self.top - top,
            ..row
        };
        self.sheet.tell(area, || {
            let name = workspace.word("Files", "Dateien");
            Part::new(Role::List, name, area).with(told)
        });
        // Where the files are not there, that is said below the description.
        if let Some(failure) = &page.failure {
            self.leave(4.0);
            let text = told_of(failure, workspace);
            self.write(&text, Style::SMALL, palette.failed, Role::Label);
            self.again();
        } else if page.fetching.is_some() && count == 0 {
            self.leave(4.0);
            let text = workspace.word(
                "Fetching commits\u{2026}",
                "Commits werden abgerufen \u{2026}",
            );
            self.write(&text, Style::SMALL, palette.dim, Role::Label);
        }
    }
}

/// Why Git did not fetch the commits.
fn told_of(failure: &Failure, workspace: &Workspace) -> String {
    if matches!(failure, Failure::Distrusted(..)) {
        return workspace.word(
            "The configuration of this repository can make Git run programs or contact other \
             servers. The commits of the request are only fetched once this is allowed.",
            "Die Konfiguration dieses Repositorys kann Git veranlassen, Programme auszuführen \
             oder andere Server zu kontaktieren. Die Commits des Requests werden erst nach \
             Zustimmung abgerufen.",
        );
    }
    told(failure, workspace.language)
}

/// The icon for how a check stands, with its colour.
const fn icon_of(standing: Standing, sheet: &Sheet<'_, Target>) -> (Icon, Color) {
    let palette = sheet.palette;
    match standing {
        Standing::Failed => (Icon::Failed, palette.failed),
        Standing::Running => (Icon::Pending, palette.modified),
        Standing::Waiting | Standing::Manual => (Icon::Pending, palette.dim),
        Standing::Allowed => (Icon::Warning, palette.changed),
        Standing::Passed => (Icon::Passed, palette.added),
        Standing::Canceled | Standing::Skipped => (Icon::Stop, palette.dim),
    }
}

impl Workspace {
    /// How a check stands, in a word.
    fn name_of_standing(&self, standing: Standing) -> String {
        let (english, german) = match standing {
            Standing::Failed => ("failed", "fehlgeschlagen"),
            Standing::Running => ("running", "läuft"),
            Standing::Waiting => ("waiting", "wartet"),
            Standing::Manual => ("manual", "manuell"),
            Standing::Allowed => ("allowed to fail", "Fehler zulässig"),
            Standing::Passed => ("passed", "bestanden"),
            Standing::Canceled => ("cancelled", "abgebrochen"),
            Standing::Skipped => ("skipped", "übersprungen"),
        };
        self.word(english, german)
    }

    /// How many checks stand so.
    fn count_of_checks(&self, standing: Standing, count: usize) -> String {
        let german = match standing {
            Standing::Waiting => "wartend",
            Standing::Manual => "manuell",
            Standing::Allowed => "mit zulässigem Fehler",
            Standing::Canceled => "abgebrochen",
            Standing::Skipped => "übersprungen",
            _ => return format!("{count} {}", self.name_of_standing(standing)),
        };
        let english = match standing {
            Standing::Waiting => "waiting",
            Standing::Manual => "manual",
            Standing::Allowed => "failed, which is allowed",
            Standing::Canceled => "cancelled",
            _ => "skipped",
        };
        self.word(&format!("{count} {english}"), &format!("{count} {german}"))
    }

    /// Lays out the left side of `page` in its area `view`; returns it with how high it is.
    fn lay_beside<'a>(
        &self,
        page: &Page,
        view: &'a Viewport,
        (is_drawn, has_keys): (bool, bool),
        over: Option<Target>,
    ) -> (Sheet<'a, Target>, f32) {
        let (width, _) = parts(view);
        let clip = Rect {
            width,
            ..view.area()
        };
        let sheet = Sheet::new(view, clip, is_drawn, over);
        let beside = sheet.px(BESIDE);
        let mut brush = Brush {
            left: beside,
            width: 2.0f32.mul_add(-beside, width).max(0.0),
            top: -page.scroll,
            sheet,
            workspace: self,
            page,
            has_keys,
            has_server: self.server_at(&page.project.site).is_some(),
        };
        brush.head();
        brush.trouble();
        brush.checks();
        brush.reviews();
        brush.files();
        brush.leave(ABOVE);
        (brush.sheet, brush.top + page.scroll)
    }

    /// What lies at the point `at` of the left side.
    pub(super) fn target_beside(
        &self,
        page: &Page,
        at: (f32, f32),
        view: &Viewport,
    ) -> Option<Target> {
        let (sheet, _) = self.lay_beside(page, view, (false, false), None);
        sheet.at(at.0, at.1)
    }

    /// Where `target` lies on the left side, and how high all of that is.
    pub(super) fn place_beside(
        &self,
        page: &Page,
        target: Option<Target>,
        view: &Viewport,
    ) -> (Option<Rect>, f32) {
        let (sheet, height) = self.lay_beside(page, view, (false, false), None);
        (target.and_then(|target| sheet.area_of(target)), height)
    }

    /// Draws the left side of the page on `side` into `frame`, with the line at its right.
    pub(super) fn draw_side_of_request(&self, side: Side, view: &Viewport, frame: &mut Frame) {
        let Some(page) = self.request_on(side) else {
            return;
        };
        let over = match self.pointer.spot() {
            Some(Spot::Page(own, page::Target::Request(target))) if own == side => Some(target),
            _ => None,
        };
        let has_keys = self.has_keys_on(side);
        let (width, _) = parts(view);
        let (sheet, _) = self.lay_beside(page, view, (true, has_keys), over);
        let mut layers = sheet.into_layers();
        if view.describes {
            // It is read before what stands beside it.
            let own = layers.iter_mut().flat_map(|layer| layer.parts.drain(..));
            let own: Vec<Part> = own.collect();
            let area = Rect {
                width,
                ..view.area()
            };
            let group = Part::new(Role::Group, page.name(), area);
            frame.parts.push(group.keyed("request").with(own));
        }
        if let Some(ground) = layers.first_mut() {
            let line = Rect {
                x: width - view.scale.round().max(1.0),
                width: view.scale.round().max(1.0),
                ..view.area()
            };
            ground.quads.push(Quad::new(line, view.palette().border));
        }
        frame.layers.append(&mut layers);
    }
}

#[cfg(test)]
mod tests {
    use super::{Check, Standing, clock, listed};

    #[test]
    fn a_time_shows_as_on_a_clock() {
        for (seconds, text) in [(0, "0:00"), (72, "1:12"), (3723, "1:02:03")] {
            assert_eq!(clock(seconds), text);
        }
    }

    #[test]
    fn of_many_checks_those_that_need_somebody_show() {
        let checks = |all: &[(Standing, usize)]| -> Vec<Check> {
            let all = all.iter().flat_map(|(own, count)| vec![*own; *count]);
            let check = |standing| Check {
                name: "x".to_owned(),
                standing,
                took: None,
                page: None,
            };
            all.map(check).collect()
        };
        let few = checks(&[(Standing::Failed, 1), (Standing::Passed, 7)]);
        assert_eq!(listed(&few), ((0..8).collect(), Vec::new()));
        let many = checks(&[
            (Standing::Failed, 2),
            (Standing::Running, 1),
            (Standing::Waiting, 4),
            (Standing::Passed, 9),
            (Standing::Skipped, 3),
            (Standing::Passed, 1),
        ]);
        let others = vec![
            (Standing::Waiting, 4),
            (Standing::Passed, 10),
            (Standing::Skipped, 3),
        ];
        assert_eq!(listed(&many), (vec![0, 1, 2], others));
    }
}
