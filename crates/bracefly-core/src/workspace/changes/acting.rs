//! What the keys, the mouse and the menus do in the view of the changes.

use std::path::Path;

use super::super::fields::contains;
use super::super::menus::{in_window, joined};
use super::super::{Keys, Workspace};
use super::layout::Layout;
use super::{ChangesView, Focus, Target, is_for_message, is_part_of};
use crate::access::Span;
use crate::frame::Viewport;
use crate::git::Failure;
use crate::ui::{App, Command, Event, Key, MouseAction, Platform};
use crate::view::TextView;

impl Workspace {
    /// The commands for the view and, while it shows, the mouse over it and its keys.
    /// `None` for an event that is not its, otherwise whether the window changed.
    pub(in crate::workspace) fn changes_event(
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
                if contains(&layout.field, *x, *y) {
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
    pub(in crate::workspace) fn select_in_message(
        &mut self,
        span: Span,
        viewport: &Viewport,
    ) -> bool {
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
    pub(in crate::workspace) fn end_selecting(&mut self) {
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
    pub(super) fn turn_to(&mut self, root: &Path) {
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
            Focus::Message => joined(self.editing()),
            Focus::Files => joined([
                self.entries(&[Command::CompareWithCommit, Command::OpenChanged]),
                self.entries(&[Command::SelectAll]),
                self.entries(&[Command::DiscardChanges]),
            ]),
            Focus::Log if self.shows_requests() => joined([self.entries(&Self::FOR_A_REQUEST)]),
            Focus::Log => joined([self.entries(&[Command::ShowCommit, Command::OpenOnServer])]),
        };
        platform.show_context_menu(&entries, in_window(at, viewport));
        true
    }
}
