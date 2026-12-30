//! The commits below the message: the last ones first, read on a thread while the view
//! shows, and more of them when the list is scrolled to its end.

use std::path::PathBuf;

use crate::frame::Viewport;
use crate::git::Failure;
use crate::git::log::{self, Commit};
use crate::ui::{Event, Platform};
use crate::workspace::Workspace;
use crate::workspace::slot::Slot;

/// How many commits are read at once, and how many rows before the end of the list the
/// next ones are asked for.
const AT_ONCE: usize = if cfg!(test) { 4 } else { 100 };
const EARLY: usize = if cfg!(test) { 1 } else { 20 };

/// The commits, as far as they were read.
#[derive(Debug, Default)]
pub(super) struct Log {
    /// The repository and its last commit when they were read.
    of: Option<(PathBuf, String)>,
    pub(super) commits: Vec<Commit>,
    /// Those that a thread reads, and whether they follow these.
    reading: Option<Slot<Result<Vec<Commit>, Failure>>>,
    is_next: bool,
    /// Whether there are none behind them.
    is_whole: bool,
    /// How many seconds the clock of the user is ahead of Greenwich.
    pub(super) ahead: i64,
}

impl Log {
    /// Whether nothing is known yet of the commits that there are now.
    pub(super) const fn is_being_read(&self) -> bool {
        self.commits.is_empty() && !self.is_whole
    }

    /// Whether it is known that there is none.
    pub(super) const fn is_known_empty(&self) -> bool {
        self.is_whole && self.commits.is_empty()
    }
}

impl Workspace {
    /// After an event: has the commits read that the view needs, and takes those that
    /// are there. Returns whether the window changed.
    pub(in crate::workspace) fn follow_log(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.settle_changes(viewport);
        let Some(look) = self
            .versions
            .look()
            .filter(|_| self.changes.is_open)
            .cloned()
        else {
            return false;
        };
        self.changes.look_at_clock(platform);
        let last = look.status.commit.clone();
        let of = last.map(|last| (look.known.repository.root.clone(), last));
        let log = &mut self.changes.log;
        let mut changed = false;
        if log.of != of || (of.is_none() && !log.is_whole) {
            // The commits of before show until those of now are there.
            log.of = of;
            log.reading = None;
            log.is_whole = false;
            if log.of.is_none() {
                changed = !log.commits.is_empty();
                log.commits.clear();
                log.is_whole = true;
            } else {
                self.read_commits(0, platform);
            }
        }
        let log = &mut self.changes.log;
        if let Some(read) = log.reading.as_ref().and_then(Slot::take) {
            log.reading = None;
            let mut read = read.unwrap_or_default();
            log.is_whole = read.len() < AT_ONCE;
            if log.is_next {
                log.commits.append(&mut read);
            } else {
                log.commits = read;
            }
            changed = true;
            self.settle_changes(viewport);
            self.commits_came(platform);
        }
        // The next ones come before somebody sees the end.
        let shown = self
            .changes_layout(viewport)
            .map_or(0, |layout| layout.shown_commits());
        let end = self.changes.commits.first + shown + EARLY;
        let log = &self.changes.log;
        if !log.is_whole && log.reading.is_none() && end >= log.commits.len() {
            self.read_commits(log.commits.len(), platform);
        }
        changed
    }

    /// Has a thread read commits from the one behind the first `skip` on.
    fn read_commits(&mut self, skip: usize, platform: &mut dyn Platform) {
        let Some(known) = self.known_repository() else {
            return;
        };
        let Some((_, last)) = self.changes.log.of.clone() else {
            return;
        };
        self.changes.log.is_next = skip > 0;
        self.changes.log.reading = Some(Slot::of(Event::Repository, platform, move || {
            log::commits(&known.git, &known.repository, &last, (skip, AT_ONCE))
        }));
    }
}
