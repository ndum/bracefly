//! The view of the changes, which shows in the place of the file tree: the files that
//! differ from the last commit, each with a box that says whether it goes into the next
//! one, the message for that, and the commits so far or the open requests of the project.
//! Its heading has the exchange with the server.
//!
//! A commit has just the ticked files, whatever somebody staged on the command line. A
//! new file whose name says that it holds secrets is not ticked by itself.

mod committing;
mod draw;
mod layout;
mod log;
mod requests;

pub(super) use requests::{facts_of, state_of_checks};

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::bars::List;
use super::overlay::Choice;
use super::pointer::Spot;
use super::repository::acting::Plan;
use super::{Keys, Workspace};
use crate::access::Span;
use crate::chronicle::{self, seconds_now};
use crate::frame::{Rect, Viewport};
use crate::git::acts::Act;
use crate::git::status::{Change, Kind};
use crate::git::{Failure, State};
use crate::near::Content;
use crate::ui::{App, Command, Event, Key, MouseAction, Platform, PointerShape};
use crate::view::{Scroll, TextView};
use layout::{Contents, Layout};
use log::Log;

/// How many files the local history gets at most before a merge is given up.
const KEPT: usize = 200;

/// Which part of the view has the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    Files,
    Message,
    Log,
}

/// A part of the view that answers to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A file and the box before it, by their places among the changes.
    File(usize),
    Tick(usize),
    Message,
    /// The box that has the last commit changed instead of adding one.
    Amend,
    Commit,
    CommitAndPush,
    /// The button that stops what goes on.
    Stop,
    /// Those that end what the repository is in the middle of, or go on with it.
    Abort,
    Continue,
    /// The buttons of the heading.
    Fetch,
    Pull,
    Push,
    /// The two words above the list, and in it a commit, by its place, or a request, by its
    /// number.
    History,
    Requests,
    Commits(usize),
    Request(u64),
    /// What begins a request for the branch, and what signs in at the server.
    NewRequest,
    SignIn,
    /// What there is to do without a repository, or without Git.
    Create,
    Clone,
    Install,
    Trust,
}

/// The view, and what the user did in it.
#[derive(Debug)]
pub(super) struct ChangesView {
    pub(super) is_open: bool,
    focus: Focus,
    files: Choice,
    commits: Choice,
    /// How far the list of the requests is scrolled, in rows, and what is chosen there.
    requests: Choice,
    request: Option<Target>,
    /// Whether the requests show in the place of the commits.
    shows_requests: bool,
    /// Which files the user ticked or did not, by their paths; the others are as usual.
    ticked: HashMap<String, bool>,
    message: TextView,
    /// Whether the main button that went down in the message is still held.
    is_selecting: bool,
    /// The last commit while it is to be changed, and the message before that.
    amends: Option<(String, String)>,
    /// Whether that waits until the commits are read.
    wants_to_amend: bool,
    /// The folder of the repository that all of this is about, and the messages for the
    /// other ones that the window showed before.
    of: Option<PathBuf>,
    drafts: HashMap<PathBuf, String>,
    /// What the repository was in the middle of when its message was taken over.
    state: State,
    /// The file that is chosen here and on the page with the changes, as they were
    /// brought together last.
    followed: Option<String>,
    log: Log,
}

impl Default for ChangesView {
    fn default() -> Self {
        Self {
            is_open: false,
            focus: Focus::default(),
            files: Choice::default(),
            commits: Choice::default(),
            requests: Choice::default(),
            request: None,
            shows_requests: false,
            ticked: HashMap::new(),
            message: TextView::field(""),
            is_selecting: false,
            amends: None,
            wants_to_amend: false,
            of: None,
            drafts: HashMap::new(),
            state: State::default(),
            followed: None,
            log: Log::default(),
        }
    }
}

impl ChangesView {
    /// Whether `change` goes into the next commit, in a repository in `state`.
    fn is_ticked(&self, change: &Change, state: State) -> bool {
        if is_part_of(change, state) {
            return true;
        }
        let usual = || {
            let is_new = change.kind == Kind::New;
            let is_secret = is_new && chronicle::holds_secrets(Path::new(&change.path));
            // What is there besides a merge was there before it.
            state == State::Usual && !change.is_module && !is_secret
        };
        self.ticked.get(&change.path).copied().unwrap_or_else(usual)
    }

    /// How many seconds the clock of the user is ahead of Greenwich.
    pub(super) const fn ahead(&self) -> i64 {
        self.log.ahead
    }

    /// Asks the system for that, before a list shows that says when something
    /// was.
    pub(super) fn look_at_clock(&mut self, platform: &dyn Platform) {
        self.log.ahead = platform.ahead_of_greenwich(seconds_now());
    }

    /// What the message says.
    fn text(&self) -> String {
        self.message.text.to_string()
    }

    /// The message for the next commit, which the session keeps; not the one of the last
    /// commit while that is to be changed.
    pub(super) fn draft(&self) -> String {
        let before = self.amends.as_ref().map(|(_, before)| before.clone());
        before.unwrap_or_else(|| self.text())
    }

    /// Takes the message `draft` that the session kept.
    pub(super) fn begin_with(&mut self, draft: &str) {
        self.message = TextView::field(draft);
    }

    /// The repository went out of the window with its folder: the view begins anew, and the
    /// message waits for the case that it comes back.
    pub(super) fn leave_repository(&mut self) {
        let draft = self.draft();
        let mut drafts = std::mem::take(&mut self.drafts);
        drafts.extend(self.of.take().map(|root| (root, draft)));
        *self = Self {
            drafts,
            ..Self::default()
        };
    }
}

/// Whether `change` belongs to what a repository in `state` is in the middle of: a merge
/// is committed with all that it brought.
fn is_part_of(change: &Change, state: State) -> bool {
    state != State::Usual && (change.is_staged || change.kind == Kind::Conflicted)
}

/// Whether `command` works on the text of the message.
const fn is_for_message(command: Command) -> bool {
    matches!(
        command,
        Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Copy
            | Command::Paste
            | Command::SelectAll
            | Command::DuplicateLine
            | Command::DeleteLine
            | Command::MoveLineUp
            | Command::MoveLineDown
            | Command::ExtendSelection
            | Command::ShrinkSelection
            | Command::AddNextOccurrence
            | Command::RemoveLastOccurrence
            | Command::SelectAllOccurrences
            | Command::ScrollToStart
            | Command::ScrollToEnd
            | Command::ScrollPageUp
            | Command::ScrollPageDown
            | Command::Binding(_)
    )
}

impl Workspace {
    /// Whether the view shows and has the keys.
    fn is_in_changes(&self) -> bool {
        self.changes.is_open && self.keys == Keys::Changes
    }

    /// Whether the message has the keys.
    pub(super) fn is_in_message(&self) -> bool {
        self.is_in_changes() && self.changes.focus == Focus::Message
    }

    /// Whether the next commit takes the place of the last one.
    pub(super) const fn amends(&self) -> bool {
        self.changes.amends.is_some()
    }

    /// How many files differ from the last commit.
    pub(super) fn count_of_changes(&self) -> usize {
        self.changed_files().len()
    }

    /// Whether something is selected in the message, which has the keys.
    pub(super) fn has_message_selection(&self) -> bool {
        self.is_in_message() && self.changes.message.selected().is_some()
    }

    /// Shows the view in the place of the tree.
    pub(super) fn open_changes(&mut self) {
        self.changes.is_open = true;
        if self.keys == Keys::Tree {
            self.keys = Keys::Changes;
        }
    }

    /// Show or Hide Changes: showing it gives it the keys. Hiding it leaves the place of
    /// the tree empty, as hiding the tree does.
    pub(super) fn toggle_changes(&mut self) -> bool {
        if self.changes.is_open {
            self.changes.is_open = false;
            if let Some(tree) = &mut self.tree {
                tree.visible = false;
            }
            if self.keys == Keys::Changes {
                self.keys = Keys::Text;
            }
        } else {
            self.leave_search();
            self.changes.is_open = true;
            self.keys = Keys::Changes;
        }
        true
    }

    /// The changes, in a repository that is known.
    fn changed_files(&self) -> &[Change] {
        self.versions.status().map_or(&[], |status| &status.changes)
    }

    fn state_of_repository(&self) -> State {
        self.versions
            .status()
            .map_or(State::Usual, |status| status.state)
    }

    /// Where the parts of the view lie; `None` while it does not show.
    fn changes_layout(&self, viewport: &Viewport) -> Option<Layout> {
        let width = self.tree_width(viewport);
        if !self.changes.is_open || width <= 0.0 {
            return None;
        }
        let names = self.names_for_commit().map(String::from);
        let contents = Contents {
            files: self.changed_files().len(),
            lines: self.changes.message.text.len_lines(),
            has_state: self.state_of_repository() != State::Usual,
            has_requests: self.can_have_requests(),
            buttons: Layout::width_of_buttons(&names, viewport),
        };
        Some(layout::places(width, contents, viewport))
    }

    /// The window of the message, whose letters have the size of the interface.
    fn message_viewport(layout: &Layout, viewport: &Viewport) -> Viewport {
        let mut text = viewport.text.at(viewport.interface.size);
        text.line_height = viewport.interface.line_height;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a part of the window"
        )]
        let whole = |pixels: f32| pixels as u32;
        Viewport {
            width: whole(layout.message.width),
            height: whole(layout.message.height),
            text,
            ..*viewport
        }
    }

    /// What lies at the point `(x, y)` of the view.
    pub(super) fn changes_target_at(&self, at: (f32, f32), viewport: &Viewport) -> Option<Target> {
        let layout = self.changes_layout(viewport)?;
        if self.versions.status().is_none() {
            return self.target_without_repository(at, &layout, viewport);
        }
        let of_head = self.head_buttons(&layout, viewport);
        let is_in = |button: &&draw::HeadButton| super::fields::contains(&button.area, at.0, at.1);
        if let Some(button) = of_head.iter().find(is_in) {
            return self.can_run(button.command).then_some(button.target);
        }
        let targets = self.changes_buttons(&layout, viewport);
        let is_at =
            |(area, ..): &&(Rect, String, Target, bool)| super::fields::contains(area, at.0, at.1);
        if let Some((_, _, target, _)) = targets.iter().find(is_at) {
            return Some(*target);
        }
        if let Some(row) = layout.row_at(&layout.files, at) {
            let index = self.changes.files.first + row;
            if index >= self.changed_files().len() {
                return None;
            }
            let tick = Layout::tick_in(&layout.row_of(&layout.files, row), viewport);
            // The whole height of the row and the room beside the box are for it.
            let is_tick = at.0 < tick.x + tick.width + viewport.chrome.inset / 2.0;
            return Some(if is_tick {
                Target::Tick(index)
            } else {
                Target::File(index)
            });
        }
        if super::fields::contains(&layout.field, at.0, at.1) {
            return Some(Target::Message);
        }
        if self.can_have_requests() && super::fields::contains(&layout.log_head, at.0, at.1) {
            let [history, _] = layout.words_of_log();
            let is_first = super::fields::contains(&history, at.0, at.1);
            return Some(if is_first {
                Target::History
            } else {
                Target::Requests
            });
        }
        if self.shows_requests() {
            return self.request_target_at(at, &layout);
        }
        let row = layout.row_at(&layout.log, at)?;
        let index = self.changes.commits.first + row;
        (index < self.changes.log.commits.len()).then_some(Target::Commits(index))
    }

    /// What the pointer over the view is on.
    pub(super) fn changes_spot_at(&self, at: (f32, f32), viewport: &Viewport) -> Option<Spot> {
        self.changes_target_at(at, viewport).map(Spot::Changes)
    }

    /// The shape of the pointer there.
    pub(super) fn changes_shape(&self, at: (f32, f32), viewport: &Viewport) -> PointerShape {
        match self.changes_target_at(at, viewport) {
            Some(Target::Message) => PointerShape::Text,
            _ => PointerShape::Arrow,
        }
    }

    /// The commands for the view and, while it shows, the mouse over it and its keys.
    /// `None` for an event that is not its, otherwise whether the window changed.
    pub(super) fn changes_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if !self.uses_git() {
            let is_own = matches!(
                event,
                Event::Command(
                    Command::ToggleChanges
                        | Command::Commit
                        | Command::CommitAndPush
                        | Command::AmendCommit
                )
            );
            return is_own.then_some(false);
        }
        match event {
            Event::Command(Command::ToggleChanges) => return Some(self.toggle_changes()),
            Event::Command(Command::Commit) => return Some(self.enter_message(viewport)),
            Event::Command(Command::CommitAndPush) => {
                let has_message = !self.changes.text().trim().is_empty();
                return Some(if self.changes.is_open && has_message {
                    self.commit(true, platform)
                } else {
                    self.enter_message(viewport)
                });
            }
            Event::Command(Command::AmendCommit) => {
                self.enter_message(viewport);
                return Some(self.toggle_amend(platform));
            }
            _ => {}
        }
        if !self.changes.is_open {
            return None;
        }
        let layout = self.changes_layout(viewport);
        match event {
            Event::Mouse { action, x, y, .. } => {
                let layout = layout?;
                let at = (*x, *y);
                match action {
                    MouseAction::Press { clicks } if *x < self.tree_width(viewport) => {
                        self.leave_search();
                        self.keys = Keys::Changes;
                        let target = self.changes_target_at(at, viewport);
                        if target == Some(Target::Message) {
                            self.changes.focus = Focus::Message;
                            self.changes.is_selecting = true;
                            return Some(self.in_message(event, &layout, viewport, platform));
                        }
                        Some(self.press_in_changes(target, *clicks, viewport, platform))
                    }
                    MouseAction::Drag if self.changes.is_selecting => {
                        Some(self.in_message(event, &layout, viewport, platform))
                    }
                    _ => None,
                }
            }
            Event::Scroll { wheel, x, y } if *x < self.beside_tree(viewport) => {
                let layout = layout?;
                if super::fields::contains(&layout.field, *x, *y) {
                    return Some(self.in_message(event, &layout, viewport, platform));
                }
                let is_below = *y >= layout.log_head.y;
                let (list, count, shown) = if is_below && self.shows_requests() {
                    let count = self.rows_of_requests();
                    (&mut self.changes.requests, count, layout.shown_commits())
                } else if is_below {
                    let count = self.changes.log.commits.len();
                    (&mut self.changes.commits, count, layout.shown_commits())
                } else {
                    let count = self.changed_files().len();
                    (&mut self.changes.files, count, layout.shown_files())
                };
                let rows = wheel.rows(shown, layout.row);
                Some(list.scroll(rows, count, shown))
            }
            Event::ContextMenu(Some((x, y))) if *x < self.tree_width(viewport) => {
                Some(self.menu_in_changes((*x, *y), viewport, platform))
            }
            _ if self.keys != Keys::Changes => None,
            Event::ContextMenu(None) => {
                let layout = layout?;
                let row = layout.row_of(&layout.files, 1);
                Some(self.menu_of_changes((row.x, row.y), viewport, platform))
            }
            Event::Key { key, modifiers } => {
                if *key == Key::Enter && modifiers.control {
                    return Some(self.commit(false, platform));
                }
                Some(self.key_in_changes(*key, event, viewport, platform))
            }
            Event::Text(text) => Some(match self.changes.focus {
                Focus::Message => {
                    let layout = layout?;
                    self.in_message(event, &layout, viewport, platform)
                }
                Focus::Files if text == " " => self.tick(self.changes.files.chosen),
                _ => false,
            }),
            Event::Command(command) => match self.changes.focus {
                Focus::Message if is_for_message(*command) => {
                    let layout = layout?;
                    Some(self.in_message(event, &layout, viewport, platform))
                }
                Focus::Files if *command == Command::SelectAll => Some(self.tick_all()),
                Focus::Files if *command == Command::MoveToTrash => {
                    Some(self.discard(self.changes.files.chosen, platform))
                }
                _ => match command.list_key() {
                    Some(key) => Some(self.key_in_changes(key, event, viewport, platform)),
                    None if is_for_message(*command) => Some(false),
                    None => None,
                },
            },
            _ => None,
        }
    }

    /// Commit: shows the view with the keys in the message.
    fn enter_message(&mut self, viewport: &Viewport) -> bool {
        self.leave_search();
        self.changes.is_open = true;
        self.changes.focus = Focus::Message;
        self.keys = Keys::Changes;
        if let Some(layout) = self.changes_layout(viewport) {
            let view = Self::message_viewport(&layout, viewport);
            self.changes.message.reveal(&view);
        }
        true
    }

    /// Selects `span` in the message while it has the keys, as a screen reader asks
    /// for; returns whether anything changed.
    pub(super) fn select_in_message(&mut self, span: Span, viewport: &Viewport) -> bool {
        let layout = self.changes_layout(viewport);
        let layout = layout.filter(|_| self.changes.focus == Focus::Message);
        layout.is_some_and(|layout| {
            let view = Self::message_viewport(&layout, viewport);
            self.changes.message.select_span(span, &view)
        })
    }

    /// Hands `event` to the message, which shows in its field.
    fn in_message(
        &mut self,
        event: &Event,
        layout: &Layout,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let view = Self::message_viewport(layout, viewport);
        let moved = event.moved((-layout.message.x, -layout.message.y));
        let message = &mut self.changes.message;
        let lines = message.text.len_lines();
        let changed = message.handle(moved.as_ref().unwrap_or(event), &view, platform);
        // The field grows with the text, and the cursor stays in sight.
        if message.text.len_lines() != lines
            && let Some(layout) = self.changes_layout(viewport)
        {
            let view = Self::message_viewport(&layout, viewport);
            self.changes.message.reveal(&view);
        }
        changed
    }

    /// The main button was let go, also of the text of the message.
    pub(super) fn end_selecting(&mut self) {
        if std::mem::take(&mut self.changes.is_selecting) {
            self.changes.message.end_drag();
        }
    }

    /// The key `key`, which `event` is, while the view has the keys.
    fn key_in_changes(
        &mut self,
        key: Key,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(layout) = self.changes_layout(viewport) else {
            return false;
        };
        let has_shift = matches!(event, Event::Key { modifiers, .. } if modifiers.shift);
        match (key, self.changes.focus) {
            (Key::Escape, _) => {
                self.keys = Keys::Text;
                return true;
            }
            (Key::Tab, focus) => {
                self.changes.focus = match (focus, has_shift) {
                    (Focus::Files, false) | (Focus::Log, true) => Focus::Message,
                    (Focus::Message, false) | (Focus::Files, true) => Focus::Log,
                    (Focus::Log, false) | (Focus::Message, true) => Focus::Files,
                };
                return true;
            }
            (_, Focus::Message) => return self.in_message(event, &layout, viewport, platform),
            (Key::Enter, Focus::Files) => {
                return self.open_change(self.changes.files.chosen, platform);
            }
            (Key::Left | Key::Right, Focus::Log) if self.can_have_requests() => {
                let shows = key == Key::Right;
                return std::mem::replace(&mut self.changes.shows_requests, shows) != shows;
            }
            (Key::Enter, Focus::Log) if self.shows_requests() => {
                let chosen = self.chosen_request();
                return chosen.is_some_and(|target| self.take_request(target, platform));
            }
            (_, Focus::Log) if self.shows_requests() => {
                return self.step_in_requests(key, layout.shown_commits());
            }
            (Key::Enter, Focus::Log) => {
                return self.open_commit_at(self.changes.commits.chosen);
            }
            (Key::Delete, Focus::Files) => {
                return self.discard(self.changes.files.chosen, platform);
            }
            _ => {}
        }
        let (list, count, shown) = match self.changes.focus {
            Focus::Log => {
                let count = self.changes.log.commits.len();
                (&mut self.changes.commits, count, layout.shown_commits())
            }
            _ => {
                let count = self.changed_files().len();
                (&mut self.changes.files, count, layout.shown_files())
            }
        };
        match key {
            Key::Home => list.choose(0, count, shown),
            Key::End => list.choose(usize::MAX, count, shown),
            _ => return list.key(key, count, shown),
        }
        true
    }

    /// A press on `target` with `clicks` in a row.
    fn press_in_changes(
        &mut self,
        target: Option<Target>,
        clicks: u32,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let Some(layout) = self.changes_layout(viewport) else {
            return false;
        };
        let count = self.changed_files().len();
        match target {
            None | Some(Target::Message) => true,
            Some(Target::Tick(index)) => {
                self.changes.focus = Focus::Files;
                self.changes
                    .files
                    .choose(index, count, layout.shown_files());
                self.tick(index);
                true
            }
            Some(Target::File(index)) => {
                self.changes.focus = Focus::Files;
                self.changes
                    .files
                    .choose(index, count, layout.shown_files());
                if clicks >= 2 {
                    self.open_change(index, platform);
                }
                true
            }
            Some(Target::Commits(index)) => {
                self.changes.focus = Focus::Log;
                let count = self.changes.log.commits.len();
                self.changes
                    .commits
                    .choose(index, count, layout.shown_commits());
                if clicks >= 2 {
                    self.open_commit_at(index);
                }
                true
            }
            Some(target @ (Target::History | Target::Requests)) => {
                self.changes.focus = Focus::Log;
                self.changes.shows_requests = target == Target::Requests;
                true
            }
            Some(target @ (Target::Request(_) | Target::NewRequest | Target::SignIn)) => {
                self.changes.focus = Focus::Log;
                self.choose_request(target, layout.shown_commits());
                // The second press of a double click lies on what the first one led to.
                if clicks == 1 {
                    self.take_request(target, platform);
                }
                true
            }
            Some(Target::Fetch) => self.fetch(platform),
            Some(Target::Pull) => self.pull(platform),
            Some(Target::Push) => self.push(platform),
            Some(Target::Amend) => self.toggle_amend(platform),
            Some(Target::Commit) => self.commit(false, platform),
            Some(Target::CommitAndPush) => self.commit(true, platform),
            Some(Target::Stop) => self.stop_acting(),
            Some(Target::Abort) => self.abort(platform),
            Some(Target::Continue) => self.continue_state(platform),
            Some(Target::Create) => self.create_repository(platform),
            Some(Target::Clone) => {
                self.handle_event(&Event::Command(Command::Clone), viewport, platform)
            }
            Some(Target::Trust) => self.ask_for_trust(platform),
            Some(Target::Install) => {
                if let Some(Failure::Missing(source)) = self.versions.failure().cloned() {
                    self.offer_git(source, viewport, platform);
                }
                true
            }
        }
    }

    /// Ticks the file at `index` or takes the tick away; returns whether the window
    /// changed.
    fn tick(&mut self, index: usize) -> bool {
        let state = self.state_of_repository();
        let Some(change) = self.changed_files().get(index) else {
            return false;
        };
        if is_part_of(change, state) {
            return false;
        }
        let (path, is_ticked) = (change.path.clone(), self.changes.is_ticked(change, state));
        self.changes.ticked.insert(path, !is_ticked);
        true
    }

    /// Ticks all files, or none when all of them are ticked.
    fn tick_all(&mut self) -> bool {
        let state = self.state_of_repository();
        let changes = self.changed_files().iter();
        let ticked: Vec<(String, bool)> = changes
            .map(|change| (change.path.clone(), self.changes.is_ticked(change, state)))
            .collect();
        let has_all = ticked.iter().all(|(_, is_ticked)| *is_ticked);
        let ticked = ticked.into_iter().map(|(path, _)| (path, !has_all));
        self.changes.ticked = ticked.collect();
        !self.changes.ticked.is_empty()
    }

    /// Turns to the repository in `root`: its message comes back, and that of the one
    /// before waits.
    fn turn_to(&mut self, root: &Path) {
        if self.changes.of.as_deref() == Some(root) {
            return;
        }
        let own = self.changes.drafts.remove(root);
        let Some(before) = self.changes.of.replace(root.to_path_buf()) else {
            // The first one gets the message that the session kept, unless it was in the
            // window before.
            if let Some(own) = own {
                self.changes.begin_with(&own);
            }
            return;
        };
        let draft = self.changes.draft();
        let mut drafts = std::mem::take(&mut self.changes.drafts);
        drafts.insert(before, draft);
        let own = own.unwrap_or_default();
        self.changes = ChangesView {
            is_open: self.changes.is_open,
            focus: self.changes.focus,
            shows_requests: self.changes.shows_requests,
            message: TextView::field(&own),
            of: Some(root.to_path_buf()),
            drafts,
            ..ChangesView::default()
        };
    }

    /// The commits are there by now, for which Amend waited.
    fn commits_came(&mut self, platform: &mut dyn Platform) {
        if std::mem::take(&mut self.changes.wants_to_amend) && !self.amends() {
            self.toggle_amend(platform);
        }
    }

    /// Keeps the lists within their ends, and takes the message that `git` prepared for
    /// a merge.
    pub(super) fn settle_changes(&mut self, viewport: &Viewport) {
        let Some(look) = self.versions.look().cloned() else {
            return;
        };
        self.turn_to(&look.known.repository.root);
        let state = look.status.state;
        if self.changes.state != state {
            self.changes.state = state;
            let is_empty = self.changes.text().trim().is_empty();
            if let Some(prepared) = look.prepared.as_ref().filter(|_| is_empty) {
                self.changes.message = TextView::field(prepared);
            }
        }
        // Another commit is the last one by now.
        let last = look.status.commit.as_ref();
        if self
            .changes
            .amends
            .as_ref()
            .is_some_and(|(id, _)| Some(id) != last)
        {
            self.stop_amending();
        }
        let Some(layout) = self.changes_layout(viewport) else {
            return;
        };
        let count = look.status.changes.len();
        self.changes.files.settle(count, layout.shown_files());
        self.changes.files.chosen = self.changes.files.chosen.min(count.saturating_sub(1));
        let count = self.changes.log.commits.len();
        self.changes.commits.settle(count, layout.shown_commits());
        self.changes.commits.chosen = self.changes.commits.chosen.min(count.saturating_sub(1));
        if self.shows_requests() {
            let count = self.rows_of_requests();
            self.changes.requests.settle(count, layout.shown_commits());
        }
    }

    /// Shows the commit at `index` with its files.
    fn open_commit_at(&mut self, index: usize) -> bool {
        let commit = self.changes.log.commits.get(index).cloned();
        commit.is_some_and(|commit| self.open_commit(commit))
    }

    /// Whether a commit is chosen while the list of the commits has the keys.
    pub(super) fn can_show_commit(&self) -> bool {
        let has_any = !self.changes.log.commits.is_empty() && !self.shows_requests();
        has_any && self.is_in_changes() && self.changes.focus == Focus::Log
    }

    /// Show Commit from the menu: the one that is chosen.
    pub(super) fn show_chosen_commit(&mut self) -> bool {
        self.open_commit_at(self.changes.commits.chosen)
    }

    /// Compare with Last Commit in the list: the file that is chosen.
    pub(super) fn open_chosen_change(&mut self, platform: &mut dyn Platform) -> bool {
        self.open_change(self.changes.files.chosen, platform)
    }

    /// Open File in the list: the chosen file as a tab.
    pub(super) fn open_changed_file(&mut self, platform: &mut dyn Platform) -> bool {
        let path = self.chosen_change().filter(|path| Content::is_at(path));
        path.is_some_and(|path| self.open_path(path, platform))
    }

    /// The page with the changes and the list show one file: whichever of them went to
    /// another one, the other follows. Returns whether one did.
    pub(super) fn follow_choice(&mut self, viewport: &Viewport) -> bool {
        let Some(on_page) = self.change_on_page() else {
            self.changes.followed = None;
            return false;
        };
        let chosen = self.changed_files().get(self.changes.files.chosen);
        let chosen = chosen.map(|change| change.path.clone());
        let is_same = chosen.as_ref() == Some(&on_page);
        let had = self.changes.followed.replace(on_page.clone());
        if is_same {
            return false;
        }
        // Without a file of before the page is new, and says which one it is.
        if had.is_none() || had.as_ref() != Some(&on_page) {
            let index = self
                .changed_files()
                .iter()
                .position(|own| own.path == on_page);
            let count = self.changed_files().len();
            let shown = self
                .changes_layout(viewport)
                .map(|layout| layout.shown_files());
            if let Some(index) = index {
                self.changes.files.choose(index, count, shown.unwrap_or(1));
            }
            return index.is_some();
        }
        // A new file has no text in the last commit, but the page shows it as well.
        let Some(chosen) = chosen else {
            return false;
        };
        self.choose_on_page(&chosen);
        self.changes.followed = Some(chosen);
        true
    }

    /// The file of the change at `index`.
    pub(super) fn file_of_change(&self, index: usize) -> Option<(PathBuf, Change)> {
        let look = self.versions.look()?;
        let change = look.status.changes.get(index)?;
        Some((look.known.repository.file(&change.path), change.clone()))
    }

    /// Discard Changes: after a question the file at `index` gets back what the last
    /// commit has of it, and the local history keeps what it had. A new one goes into the
    /// trash. Returns whether the window changed.
    fn discard(&mut self, index: usize, platform: &mut dyn Platform) -> bool {
        let Some((path, change)) = self.file_of_change(index) else {
            return false;
        };
        let pick = |english: &str, german: &str| self.language.pick(english, german).into_owned();
        let name = &change.path;
        let is_new = change.kind == Kind::New;
        let question = if is_new {
            pick(
                &format!("Move the new file {name} to the trash?"),
                &format!("Neue Datei {name} in den Papierkorb verschieben?"),
            )
        } else {
            pick(
                &format!(
                    "Discard the changes in {name}?\n\
                     \n\
                     The file will be restored to the last commit."
                ),
                &format!(
                    "Änderungen in {name} verwerfen?\n\
                     \n\
                     Die Datei wird auf den Stand des letzten Commits zurückgesetzt."
                ),
            )
        };
        let action = if is_new {
            pick("Move to Trash", "In den Papierkorb verschieben")
        } else {
            pick("Discard", "Verwerfen")
        };
        let cancel = pick("Cancel", "Abbrechen");
        if !platform.confirm_with_care(&question, &action, &cancel) {
            return false;
        }
        if is_new {
            self.trash_entry(&path, platform);
            self.repository_changed();
            // One that stayed where it is stays known as well.
            if change.is_known && path.symlink_metadata().is_err() {
                self.begin_act(Plan::of(Act::Forget(change.path)), platform);
            }
            return true;
        }
        self.keep_in_history(&path, platform);
        let act = Act::Discard(vec![self.named(&change)]);
        self.begin_act(Plan::of(act), platform)
    }

    /// Ends what the repository is in the middle of, after a question.
    fn abort(&mut self, platform: &mut dyn Platform) -> bool {
        let state = self.state_of_repository();
        let name = draw::state_name(state);
        let english = format!(
            "Abort the {name}?\n\
             \n\
             The files will be restored to their previous state."
        );
        let german = format!(
            "{name} abbrechen?\n\
             \n\
             Die Dateien werden auf den vorherigen Stand zurückgesetzt."
        );
        let question = self.language.pick(&english, &german);
        let action = self.language.pick("Abort", "Abbrechen").into_owned();
        let cancel = self.language.pick("Go Back", "Zurück").into_owned();
        if state == State::Usual || !platform.confirm_with_care(&question, &action, &cancel) {
            return false;
        }
        // What was changed besides can go with it, so the local history gets that.
        let changes = self.changed_files().iter();
        let kept = changes.filter(|change| change.kind != Kind::Deleted && !change.is_module);
        let kept: Vec<String> = kept.take(KEPT).map(|change| change.path.clone()).collect();
        if let Some(known) = self.known_repository() {
            for path in kept {
                self.keep_in_history(&known.repository.file(&path), platform);
            }
        }
        let act = Act::Abort(state);
        self.begin_act(Plan::of(act), platform)
    }

    /// Goes on with it, with the files in conflict as they are now.
    fn continue_state(&mut self, platform: &mut dyn Platform) -> bool {
        if !self.may_commit_conflicts(platform) {
            return false;
        }
        let state = self.state_of_repository();
        let conflicts = self.changed_files().iter();
        let conflicts = conflicts.filter(|change| change.kind == Kind::Conflicted);
        let act = Act::Continue(state, conflicts.map(|own| self.named(own)).collect());
        self.begin_act(Plan::of(act), platform)
    }

    /// The list of the files or of the commits with its scroll bar.
    pub(super) fn changes_list(&self, is_log: bool, viewport: &Viewport) -> Option<List> {
        let layout = self.changes_layout(viewport)?;
        let (rows, list, count, shown) = if is_log && self.shows_requests() {
            let count = self.rows_of_requests();
            (
                layout.log,
                self.changes.requests,
                count,
                layout.shown_commits(),
            )
        } else if is_log {
            let count = self.changes.log.commits.len();
            (
                layout.log,
                self.changes.commits,
                count,
                layout.shown_commits(),
            )
        } else {
            let count = self.changed_files().len();
            (
                layout.files,
                self.changes.files,
                count,
                layout.shown_files(),
            )
        };
        let width = self.tree_width(viewport);
        Some(List {
            rows: Rect {
                x: 0.0,
                width,
                ..rows
            },
            extent: list.extent(count, shown),
        })
    }

    /// Scrolls one of them to the row nearest to `place`; returns whether it moved.
    pub(super) fn scroll_changes_to(
        &mut self,
        is_log: bool,
        place: f64,
        viewport: &Viewport,
    ) -> bool {
        let Some(layout) = self.changes_layout(viewport) else {
            return false;
        };
        let shown = layout.shown_commits();
        if is_log && self.shows_requests() {
            let count = self.rows_of_requests();
            return self.changes.requests.go(place, count, shown);
        }
        if is_log {
            let count = self.changes.log.commits.len();
            return self.changes.commits.go(place, count, shown);
        }
        let count = self.changed_files().len();
        self.changes.files.go(place, count, layout.shown_files())
    }

    /// How far both are scrolled.
    pub(super) fn changes_scrolled(&self) -> [Option<(u64, Scroll)>; 2] {
        if !self.changes.is_open {
            return [None; 2];
        }
        let of_log = if self.shows_requests() {
            (1, self.changes.requests.first)
        } else {
            (0, self.changes.commits.first)
        };
        [(0, self.changes.files.first), of_log].map(|(id, first)| Some((id, Scroll::at(first, 0))))
    }

    /// The menu of the row at the point `at`, which is chosen first, or of the message.
    fn menu_in_changes(
        &mut self,
        at: (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let target = self.changes_target_at(at, viewport);
        self.leave_search();
        self.keys = Keys::Changes;
        if target == Some(Target::Message) {
            self.changes.focus = Focus::Message;
        } else if let Some(Target::File(_) | Target::Tick(_) | Target::Commits(_)) = target {
            let target = match target {
                Some(Target::Tick(index)) => Some(Target::File(index)),
                other => other,
            };
            self.press_in_changes(target, 1, viewport, platform);
        } else if let Some(own @ Target::Request(_)) = target
            && let Some(layout) = self.changes_layout(viewport)
        {
            self.changes.focus = Focus::Log;
            self.choose_request(own, layout.shown_commits());
        }
        self.menu_of_changes(at, viewport, platform)
    }

    /// The menu of what has the keys, at the point `at`.
    fn menu_of_changes(
        &self,
        at: (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let entries = match self.changes.focus {
            Focus::Message => super::menus::joined(self.editing()),
            Focus::Files => super::menus::joined([
                self.entries(&[Command::CompareWithCommit, Command::OpenChanged]),
                self.entries(&[Command::SelectAll]),
                self.entries(&[Command::DiscardChanges]),
            ]),
            Focus::Log if self.shows_requests() => {
                super::menus::joined([self.entries(&Self::FOR_A_REQUEST)])
            }
            Focus::Log => {
                super::menus::joined([self.entries(&[Command::ShowCommit, Command::OpenOnServer])])
            }
        };
        platform.show_context_menu(&entries, super::menus::in_window(at, viewport));
        true
    }

    /// The path of the change that is chosen while the list of the files has the keys.
    pub(super) fn chosen_change(&self) -> Option<PathBuf> {
        let has_keys = self.is_in_changes() && self.changes.focus == Focus::Files;
        let (path, _) = self.file_of_change(self.changes.files.chosen)?;
        has_keys.then_some(path)
    }

    /// Discard Changes from the menu: of the chosen file.
    pub(super) fn discard_chosen(&mut self, platform: &mut dyn Platform) -> bool {
        self.chosen_change().is_some() && self.discard(self.changes.files.chosen, platform)
    }

    /// Whether the status is known, for what needs a repository.
    pub(super) fn has_repository(&self) -> bool {
        self.versions.status().is_some()
    }

    /// Puts the text that the file at `path` has into the local history, before it gets
    /// another one.
    fn keep_in_history(&self, path: &Path, platform: &mut dyn Platform) {
        let keeper = self.editor.borrow().keeper();
        // It is read before the act begins, which gives the file another text.
        let texts = super::saving::former_text(path);
        let path = path.to_path_buf();
        platform.run_in_background(Box::new(move || {
            keeper.keep(&path, &texts);
            None
        }));
    }

    /// The commit that is chosen while the list of the commits has the keys, or the one
    /// that the active page is about.
    pub(super) fn commit_at_keys(&self) -> Option<String> {
        if self.is_in_changes() {
            let commits = &self.changes.log.commits;
            let chosen = commits.get(self.changes.commits.chosen)?;
            let is_there = self.changes.focus == Focus::Log && !self.shows_requests();
            return is_there.then(|| chosen.id.clone());
        }
        let page = self.earlier_on(self.tabs.side())?;
        page.commit().filter(|_| self.keys == Keys::Text)
    }
}

#[cfg(test)]
mod tests;
