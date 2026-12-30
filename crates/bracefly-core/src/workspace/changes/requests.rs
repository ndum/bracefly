//! The open requests in the view of the changes, which show in the place of the commits:
//! the one of the branch that is checked out first, then the others. Each has two lines,
//! its title with the state of its checks before it, and its number, who made it and when
//! it changed last.
//!
//! What the server is asked for is in [`super::super::repository::accounts`].

use super::draw::Brush;
use super::layout::Layout;
use super::{Focus, Target};
use crate::access::{Part, Role};
use crate::chronicle::calendar::Moment;
use crate::chronicle::seconds_now;
use crate::frame::{Color, Layer, Rect, Viewport};
use crate::git::hosts::Service;
use crate::git::service::{Checks, Opened};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::ui::{Command, Key, Language, Platform};
use crate::workspace::describing::joined;
use crate::workspace::overlay::{beside_icon, icon_in};
use crate::workspace::repository::accounts::{Note, shown};
use crate::workspace::{Keys, Workspace};

/// The branches from which nobody makes a request, whatever else is known.
const MAIN: [&str; 2] = ["main", "master"];

/// Something in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
    /// What the ones below it are, and how many.
    Heading(String, String),
    /// The request with this number.
    Request(u64),
    /// To begin one for the branch.
    New,
    /// To sign in at the server, and to do it once more.
    SignIn,
    Again,
    /// What is only there to be read, and whether it tells of something wrong.
    Note(String, bool),
}

impl Item {
    /// How many rows it takes.
    const fn rows(&self) -> usize {
        match self {
            Self::Request(_) => 2,
            _ => 1,
        }
    }

    /// What a press on it is on.
    const fn target(&self) -> Option<Target> {
        match self {
            Self::Request(number) => Some(Target::Request(*number)),
            Self::New => Some(Target::NewRequest),
            Self::SignIn | Self::Again => Some(Target::SignIn),
            Self::Heading(..) | Self::Note(..) => None,
        }
    }
}

/// `count`, unless that is none.
pub(super) fn counted(count: usize) -> String {
    if count > 0 {
        count.to_string()
    } else {
        String::new()
    }
}

/// The first row of each of `items`, and behind them how many rows there are.
fn starts(items: &[Item]) -> Vec<usize> {
    let mut starts = vec![0];
    for item in items {
        starts.push(starts.last().copied().unwrap_or(0) + item.rows());
    }
    starts
}

/// The icon for the state of the checks, its colour in `palette`, and what it says.
pub(in crate::workspace) const fn state_of_checks(
    checks: Checks,
    palette: &Palette,
) -> (Icon, Color, (&'static str, &'static str)) {
    match checks {
        Checks::None => (Icon::Request, palette.dim, ("", "")),
        Checks::Running => (
            Icon::Pending,
            palette.modified,
            ("checks running", "Prüfungen laufen"),
        ),
        Checks::Passed => (
            Icon::Passed,
            palette.added,
            ("checks passed", "Prüfungen bestanden"),
        ),
        Checks::Failed => (
            Icon::Failed,
            palette.failed,
            ("checks failed", "Prüfungen fehlgeschlagen"),
        ),
    }
}

/// What stands below the title of `own`: its number, who made it, when it changed last, as
/// `moment` says it, and whether it is a draft.
pub(in crate::workspace) fn facts_of(
    own: &Opened,
    service: Service,
    moment: impl Fn(i64) -> String,
    language: Language,
) -> String {
    let draft = language.pick("Draft", "Entwurf");
    let parts = [
        service.numbered(own.number),
        own.author.clone(),
        own.at.map(moment).unwrap_or_default(),
        if own.is_draft {
            draft.into_owned()
        } else {
            String::new()
        },
    ];
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<String>>().join(" \u{B7} ")
}

impl Workspace {
    /// What the list has.
    pub(super) fn request_items(&self) -> Vec<Item> {
        if self.server_of_project().is_none() {
            return vec![Item::SignIn];
        }
        let Some(requests) = self.requests() else {
            return Vec::new();
        };
        let mut items = Vec::new();
        let own = self.request_of_branch().map(|own| own.number);
        if own.is_some() || self.can_begin_request() {
            let text = self.word("This Branch", "Dieser Branch");
            items.push(Item::Heading(text, String::new()));
            items.push(own.map_or(Item::New, Item::Request));
        }
        let others = requests.all().iter().map(|other| other.number);
        let others: Vec<u64> = others.filter(|number| Some(*number) != own).collect();
        let note = requests.note().map(|note| match note {
            Note::Loads => Item::Note(self.word("Loading\u{2026}", "Wird geladen \u{2026}"), false),
            Note::Again => Item::Again,
            Note::Trouble(trouble) => {
                let host = shown(&requests.project.site);
                let text = trouble.told(&host, self.language).replace('\n', " ");
                Item::Note(text, true)
            }
        });
        let is_empty = others.is_empty() && note.is_none();
        if !others.is_empty() || (own.is_none() && is_empty) {
            let text = self.word("Open", "Offen");
            let count = others.len();
            let count = counted(count);
            items.push(Item::Heading(text, count));
        }
        items.extend(others.into_iter().map(Item::Request));
        if own.is_none() && is_empty {
            let all = requests.service.requests()[1];
            let (english, german) = (format!("No open {all}"), format!("Keine offenen {all}"));
            items.push(Item::Note(self.word(&english, &german), false));
        }
        items.extend(note);
        items
    }

    /// Whether a request can begin for the branch: it is none that others go into.
    fn can_begin_request(&self) -> bool {
        let status = self.versions.status();
        let Some(branch) = status.and_then(|status| status.branch.as_deref()) else {
            return false;
        };
        let requests = self.requests().map_or(&[][..], |own| own.all());
        let is_target = MAIN.contains(&branch) || requests.iter().any(|own| own.into == branch);
        !is_target && self.can_use_server()
    }

    /// How many requests there are, for the word that shows them; nothing before the server
    /// said it.
    pub(super) fn count_of_requests(&self) -> Option<usize> {
        let requests = self.requests()?;
        let count = requests.all().len();
        (count > 0).then_some(count)
    }

    /// Pull and Merge Requests: shows the view with them. Where the user is not signed in
    /// the dialog comes first.
    pub(in crate::workspace) fn show_requests(&mut self) -> bool {
        if !self.can_have_requests() && self.project().is_none() {
            return false;
        }
        if self.server_of_project().is_none() {
            return self.sign_in_for_requests();
        }
        self.leave_search();
        self.changes.is_open = true;
        self.changes.shows_requests = true;
        self.changes.focus = Focus::Log;
        self.keys = Keys::Changes;
        true
    }

    /// The part of the list at the point `at`.
    pub(super) fn request_target_at(&self, at: (f32, f32), layout: &Layout) -> Option<Target> {
        let row = layout.row_at(&layout.log, at)? + self.changes.requests.first;
        let items = self.request_items();
        let index = starts(&items).partition_point(|start| *start <= row);
        items.get(index.checked_sub(1)?)?.target()
    }

    /// How many rows the list has.
    pub(super) fn rows_of_requests(&self) -> usize {
        starts(&self.request_items()).last().copied().unwrap_or(0)
    }

    /// The parts of the list that one can choose.
    fn choosable(&self) -> Vec<Target> {
        let items = self.request_items();
        items.iter().filter_map(Item::target).collect()
    }

    /// The chosen one: the first one at the start and where the chosen one is gone.
    pub(super) fn chosen_request(&self) -> Option<Target> {
        let all = self.choosable();
        let own = self.changes.request;
        let own = own.filter(|own| all.contains(own));
        own.or_else(|| all.first().copied())
    }

    /// Chooses `target`, and brings its rows into the `shown` ones.
    pub(super) fn choose_request(&mut self, target: Target, shown: usize) {
        self.changes.request = Some(target);
        let items = self.request_items();
        let starts = starts(&items);
        let is_it = |item: &Item| item.target() == Some(target);
        let Some(index) = items.iter().position(is_it) else {
            return;
        };
        let (count, own) = (starts.last().copied().unwrap_or(0), starts[index]);
        // The heading above the first one shows with it.
        let first = match index.checked_sub(1).map(|above| &items[above]) {
            Some(Item::Heading(..)) => own - 1,
            _ => own,
        };
        let list = &mut self.changes.requests;
        list.choose(starts[index + 1] - 1, count, shown);
        list.choose(first, count, shown);
        list.choose(own, count, shown);
    }

    /// Goes by `key` to another part of the list, of which `shown` rows show; returns
    /// whether it is a key for that.
    pub(super) fn step_in_requests(&mut self, key: Key, shown: usize) -> bool {
        let all = self.choosable();
        let own = self.chosen_request();
        let at = all.iter().position(|one| Some(*one) == own).unwrap_or(0);
        let page = (shown / 2).max(1);
        let last = all.len().saturating_sub(1);
        let next = match key {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::PageUp => at.saturating_sub(page),
            Key::PageDown => at + page,
            Key::Home => 0,
            Key::End => last,
            _ => return false,
        };
        if let Some(target) = all.get(next.min(last)) {
            self.choose_request(*target, shown);
        }
        true
    }

    /// Does what a press on `target` of the list stands for.
    pub(super) fn take_request(&mut self, target: Target, platform: &mut dyn Platform) -> bool {
        match target {
            Target::Request(number) => self.open_request(number, platform),
            Target::NewRequest => self.new_request(platform),
            Target::SignIn => self.sign_in_for_requests(),
            _ => false,
        }
    }

    /// The number of the request that is chosen while the list has the keys.
    pub(in crate::workspace) fn request_in_list(&self) -> Option<u64> {
        let is_there = self.is_in_changes() && self.changes.focus == Focus::Log;
        let shows = is_there && self.shows_requests();
        match self.chosen_request().filter(|_| shows)? {
            Target::Request(number) => Some(number),
            _ => None,
        }
    }

    /// Whether the view has the requests in the place of the commits.
    pub(in crate::workspace) fn shows_requests(&self) -> bool {
        self.changes.shows_requests && self.can_have_requests()
    }

    /// Draws the list in a layer of its own, which is cut off at its edges; `over` is under
    /// the pointer.
    pub(super) fn draw_requests(
        &self,
        layout: &Layout,
        (has_keys, over): (bool, Option<Target>),
        viewport: &Viewport,
    ) -> Layer {
        let palette = viewport.palette();
        let chrome = viewport.chrome;
        let mut brush = Brush {
            viewport,
            palette,
            layer: Layer {
                clip: Some(layout.log),
                ..Layer::default()
            },
            over,
        };
        let mut told = Part::new(Role::List, self.name_of_requests(), layout.log);
        let items = self.request_items();
        let starts = starts(&items);
        let first = self.changes.requests.first;
        let has_keys = has_keys && self.changes.focus == Focus::Log;
        let chosen = self.chosen_request();
        let shown = self.request_that_shows();
        for (index, item) in items.iter().enumerate() {
            let (from, to) = (starts[index], starts[index + 1]);
            if to <= first || from > first + layout.shown_commits() {
                continue;
            }
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let row = Rect {
                y: (from as f32 - first as f32).mul_add(layout.row, layout.log.y),
                height: (to - from) as f32 * layout.row,
                ..layout.log
            };
            let (left, right) = (row.x + chrome.inset, row.x + row.width - chrome.inset);
            let target = item.target();
            let is_chosen = target.is_some() && target == chosen;
            let is_over = target.is_some() && target == over;
            // The one whose page shows stands out as well.
            let is_open = matches!(item, Item::Request(own) if shown == Some(*own));
            let has_ground = is_open || (is_chosen && has_keys);
            brush.ground(row, has_ground, is_chosen && has_keys, is_over);
            let icon = |brush: &mut Brush<'_>, icon: Icon, color: Color| {
                let place = Rect {
                    x: left,
                    width: chrome.icon,
                    ..row
                };
                let mark = icon_in(&place, icon, chrome.icon, color);
                brush.layer.icons.push(mark);
                left + beside_icon(viewport)
            };
            let mut part = match item {
                Item::Heading(text, count) => {
                    let end = brush.write_to(count, right, &row, palette.dim);
                    brush.write(text, left, &row, end - chrome.inset, palette.dim);
                    Part::new(Role::Heading, text.as_str(), row).about(count.as_str())
                }
                Item::Note(text, is_wrong) => {
                    let color = if *is_wrong {
                        palette.failed
                    } else {
                        palette.secondary
                    };
                    brush.write(text, left, &row, right, color);
                    Part::new(Role::Label, text.as_str(), row).wrong(*is_wrong)
                }
                Item::New | Item::SignIn | Item::Again => {
                    let (mark, text) = self.offer_of(item);
                    let x = icon(&mut brush, mark, palette.dim);
                    brush.write(&text, x, &row, right, palette.name);
                    let name = text.trim_end_matches(['\u{2026}', ' ']);
                    Part::new(Role::ListItem, name, row)
                }
                Item::Request(number) => {
                    let Some((requests, own)) = self.request(*number) else {
                        continue;
                    };
                    let (mark, color, state) = state_of_checks(own.checks, palette);
                    let x = icon(&mut brush, mark, color);
                    // Both lines stand close to each other in the middle.
                    let line = viewport.interface.line_height;
                    let top = (row.y + (row.height - 2.0 * line) / 2.0).round();
                    let line_at = |y: f32| Rect {
                        y,
                        height: line,
                        ..row
                    };
                    let title = crate::programs::command::open_to_see(&own.title);
                    brush.write(&title, x, &line_at(top), right, palette.name);
                    let moment = |at: i64| self.time_ago(at);
                    let facts = facts_of(own, requests.service, moment, self.language);
                    brush.write(&facts, x, &line_at(top + line), right, palette.dim);
                    let state = self.language.pick(state.0, state.1);
                    Part::new(Role::ListItem, title, row).about(joined([&facts, &state]))
                }
            };
            if target.is_some() {
                part = part.selected(is_chosen).focused(is_chosen && has_keys);
            }
            told.parts
                .push(part.keyed(index).placed(index, items.len()));
        }
        brush.tell(|| told);
        brush.layer
    }

    /// How long ago the moment `at` was, in seconds from the start of 1970.
    pub(in crate::workspace) fn time_ago(&self, at: i64) -> String {
        let now = seconds_now();
        let moment = |at: i64| Moment::of(at, self.changes.ahead());
        moment(at).ago(moment(now), now - at, self.language)
    }

    /// The icon and the text of an item that leads to something else.
    fn offer_of(&self, item: &Item) -> (Icon, String) {
        let one = self.project().map_or("", |(_, own)| own.requests()[0]);
        let host = self.project().map(|(project, _)| shown(&project.site));
        let host = host.unwrap_or_default();
        let (icon, english, german) = match item {
            Item::New => (
                Icon::Add,
                format!("Create {one}\u{2026}"),
                format!("{one} erstellen \u{2026}"),
            ),
            Item::Again => (
                Icon::Warning,
                format!("Sign In to {host} Again\u{2026}"),
                format!("Erneut bei {host} anmelden \u{2026}"),
            ),
            _ => (
                Icon::Server,
                format!("Sign In to {host}\u{2026}"),
                format!("Bei {host} anmelden \u{2026}"),
            ),
        };
        (icon, self.word(&english, &german))
    }

    /// What the server of the project calls its requests, as `Pull Requests`.
    pub(in crate::workspace) fn name_of_requests(&self) -> &'static str {
        self.project().map_or("", |(_, own)| own.requests()[1])
    }

    /// Open on GitHub or GitLab, for the request that is chosen in the list or that the
    /// active page is about: its page.
    pub(in crate::workspace) fn page_of_request_at_keys(&self) -> Option<String> {
        let (project, service, own) = self.request_at_keys()?;
        Some(project.page_of_request(service, own.number))
    }

    /// Check Out Pull or Merge Request: the one that is chosen in the list, or that the
    /// active page is about. Returns whether the window changed.
    pub(in crate::workspace) fn check_out_at_keys(&mut self, platform: &mut dyn Platform) -> bool {
        let Some((project, service, own)) = self.request_at_keys() else {
            return false;
        };
        self.check_out_request((&project, service, &own), platform)
    }

    /// Whether that has something to check out.
    pub(in crate::workspace) fn can_check_out_request(&self) -> bool {
        self.request_at_keys().is_some() && !self.is_acting()
    }

    /// The commands for a request, for the menu of the list.
    pub(super) const FOR_A_REQUEST: [Command; 2] =
        [Command::CheckOutRequest, Command::OpenOnServer];
}

#[cfg(test)]
mod tests {
    use super::{Item, starts};

    #[test]
    fn a_request_takes_two_rows() {
        let heading = || Item::Heading("Open".to_owned(), "2".to_owned());
        let items = [heading(), Item::Request(7), heading(), Item::Request(8)];
        assert_eq!(starts(&items), [0, 1, 3, 4, 6]);
        assert_eq!(starts(&[]), [0]);
    }
}
