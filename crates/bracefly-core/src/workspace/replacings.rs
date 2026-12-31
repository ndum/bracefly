//! Replacing in the files of a folder as one step: what the windows share of
//! it, so that it can be taken back and brought back in all of its files. How a
//! step is done is in [`steps`].
//!
//! A [`Record`] keeps what a replacing did until the editor ends. One step at
//! a time writes files in the background, and what the user asks for in the
//! meantime waits for its turn. Undo and Redo go by what was asked for, as if
//! all of it were done: right after Replace All, Undo means that one, whether
//! its files are written or not.

mod messages;
mod steps;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::editor::place_below;
use super::quick_open::below;
use super::tree;
use crate::file::{file_key, name_key};
use crate::folder_search::job::Job;
use crate::folder_search::replace::{Failure, Outcome, Step, TextChange, Way};
pub(super) use messages::{ask, either, files_in, limit_text, matches_in, question};

/// The most replacings over several files that can be taken back.
const SEVERAL: usize = 10;
/// The most replacings in a single file that are kept besides, so that
/// replacing match by match does not push the large ones out.
const SINGLE: usize = 100;
/// A step in more files than this tells how far it is.
const MANY: usize = 100;

/// What is done in the files of a replacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// The matches are replaced.
    Replace,
    /// The replacing is taken back.
    Undo,
    /// It is brought back.
    Redo,
}

impl Action {
    /// Where it leads.
    pub(super) const fn way(self) -> Way {
        match self {
            Self::Undo => Way::Back,
            Self::Replace | Self::Redo => Way::Forth,
        }
    }
}

/// The query, the replacement and the file patterns of a replacing as they
/// stood in their fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Texts {
    pub(super) query: String,
    pub(super) replacement: String,
    pub(super) patterns: String,
}

/// A replacing in the files of a folder.
#[derive(Debug)]
struct Record {
    /// The number by which the documents of its files know it.
    number: u64,
    /// The folder.
    root: PathBuf,
    /// The folder as [`file_key`] gives it.
    key: String,
    texts: Texts,
    /// What it did to each file, by the path from the folder with `/`; none
    /// while its files are being written.
    files: Vec<(String, Arc<TextChange>)>,
    /// When it was taken back, by the count of [`Replacings::undone`]; zero
    /// while it stands.
    undone: u64,
    /// Whether it was stopped before its last file. It can be taken back
    /// then, and is not brought back, which would replace in a part of the
    /// files.
    is_partial: bool,
    /// Whether an Undo or a Redo of it did not come to all of its files, so that some of
    /// them are as it left them and others are not.
    is_mixed: bool,
    /// What came of its steps that were stopped, with the windows that asked
    /// for them, until the next step changes its files. When that one is
    /// refused, this is told after all.
    stopped: Vec<(u64, Report)>,
}

impl Record {
    /// What `action`, Undo or Redo, does in each of its files.
    fn steps(&self, action: Action) -> Vec<(String, Step)> {
        let step = |change: &Arc<TextChange>| Step::Put(Arc::clone(change), action.way());
        self.files
            .iter()
            .map(|(path, change)| (path.clone(), step(change)))
            .collect()
    }
}

/// A step of a replacing that the user asked a window for.
#[derive(Clone, Copy, Debug)]
struct Request {
    window: u64,
    /// The number of the tab where it was asked for; none in the panel.
    tab: Option<u64>,
    /// The number of the replacing.
    number: u64,
    action: Action,
    /// Whether it is about the file of the tab alone, which leaves the
    /// replacing with it.
    is_alone: bool,
}

/// A file that a step changes.
#[derive(Debug)]
struct File {
    /// Its path from the folder with `/`.
    path: String,
    /// The number of its places.
    places: usize,
    /// What came of it in its tab. The job has the files that no tab shows,
    /// in the same order.
    outcome: Option<Outcome>,
}

/// The step whose files are being looked at or written in the background.
#[derive(Debug)]
struct Running {
    request: Request,
    /// Whether the job only looks if the step can be done, at the files that
    /// no tab shows.
    is_look: bool,
    files: Vec<File>,
    job: Arc<Job>,
    /// Whether something else was asked of the replacing since, so that no
    /// other file is begun.
    is_stopped: bool,
}

impl Running {
    /// What the step did by now to the file whose path from the folder is
    /// `place`, as [`name_key`] spells it.
    fn change_of(&self, place: &str) -> Option<Arc<TextChange>> {
        let mut files = self.files.iter();
        let index = files.position(|file| name_key(&file.path) == place)?;
        if let Some(outcome) = &self.files[index].outcome {
            return outcome.as_ref().ok()?.clone();
        }
        let before = self.files[..index].iter();
        let task = before.filter(|file| file.outcome.is_none()).count();
        self.job.change(task)
    }
}

/// What came of a replacing, or of undoing or redoing one.
#[derive(Clone, Debug)]
pub(super) struct Report {
    pub(super) action: Action,
    /// The folder, as [`file_key`] gives it.
    pub(super) folder: String,
    /// What stood in the fields.
    pub(super) texts: Texts,
    /// The files that are now as they were to be, and the matches in them.
    pub(super) files: usize,
    pub(super) matches: usize,
    /// What changed in them, by their paths; a file that was so already is
    /// missing here.
    pub(super) changes: Vec<(String, Arc<TextChange>)>,
    /// The other files, each with the reason.
    pub(super) left_out: Vec<(String, Failure)>,
}

/// What the windows share of the replacings in folders.
#[derive(Debug, Default)]
pub(super) struct Replacings {
    /// Those that can be taken back or brought back, the latest last.
    records: Vec<Record>,
    /// How many times one was taken back.
    undone: u64,
    /// The step that runs.
    running: Option<Running>,
    /// Those that wait for their turn, at most one of each replacing.
    waiting: VecDeque<Request>,
    /// What came of the steps that another window ended, with the number of
    /// the window that asked for each.
    reports: Vec<(u64, Report)>,
}

/// Gives the entry at `place`, a path as [`name_key`] spells it, the name `name` in each
/// of `paths` that leads to it or through it.
fn rename_in<'a>(paths: impl Iterator<Item = &'a mut String>, place: &str, name: &str) {
    let depth = place.split('/').count();
    for path in paths {
        let mut parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= depth && name_key(&parts[..depth].join("/")) == place {
            parts[depth - 1] = name;
            *path = parts.join("/");
        }
    }
}

impl Replacings {
    /// The record of the replacing `number`, while it is kept.
    fn record(&self, number: u64) -> Option<&Record> {
        self.records.iter().find(|record| record.number == number)
    }

    /// What is still to be done, in its order.
    fn requests(&self) -> impl DoubleEndedIterator<Item = &Request> {
        let running = self.running.iter().filter(|running| !running.is_stopped);
        running.map(|running| &running.request).chain(&self.waiting)
    }

    /// Those of them that have not begun: they have not come to the texts of
    /// the tabs either.
    fn ahead(&self) -> impl DoubleEndedIterator<Item = &Request> {
        let looks = self.running.iter().filter(|running| running.is_look);
        looks
            .filter(|look| !look.is_stopped)
            .map(|look| &look.request)
            .chain(&self.waiting)
    }

    /// Whether a step runs or waits.
    const fn is_busy(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty()
    }

    /// Takes `request` for what the user wants of its replacing from now on:
    /// what was asked before and is not begun is dropped, and a step that
    /// runs begins no other file. The new one passes over the files that are
    /// as it leaves them. One that takes back what never began is done with that.
    fn enqueue(&mut self, request: Request) {
        let number = request.number;
        let mut records = self.records.iter_mut();
        let Some(record) = records.find(|record| record.number == number) else {
            return;
        };
        let waited = self.waiting.iter().position(|other| other.number == number);
        let dropped = waited.and_then(|place| self.waiting.remove(place));
        let running = self.running.as_mut();
        let own = running.filter(|running| running.request.number == number);
        if own.is_none()
            && !record.is_mixed
            && dropped.is_some_and(|dropped| dropped.action != request.action)
        {
            // What was asked for since would stand in its way, which it has no need of.
            return;
        }
        if let Some(running) = own {
            if running.request.action == request.action && !running.is_stopped {
                return;
            }
            running.is_stopped = true;
            running.job.stop();
            // Its last files can be done already, which shows at its end.
            record.is_partial |= running.request.action == Action::Replace;
        }
        self.waiting.push_back(request);
    }

    /// Notes what came of `request`, as `report` has it; `was_cut` tells
    /// whether it was stopped before its last file.
    fn settled(&mut self, request: &Request, report: &Report, was_cut: bool) {
        let mut records = self.records.iter();
        let place = records.position(|record| record.number == request.number);
        let Some(place) = place.filter(|_| !request.is_alone) else {
            return;
        };
        let record = &mut self.records[place];
        match request.action {
            // A replacing that changed no text is none.
            Action::Replace if report.changes.is_empty() => drop(self.records.remove(place)),
            Action::Replace => {
                record.files.clone_from(&report.changes);
                record.is_partial = was_cut;
                self.make_room(place);
            }
            // After a file that failed in between, the same action can be
            // tried again; the files that are done already are passed over.
            _ if was_cut || !report.left_out.is_empty() => record.is_mixed = true,
            Action::Undo if record.is_partial => drop(self.records.remove(place)),
            Action::Undo => {
                self.undone += 1;
                record.undone = self.undone;
                record.is_mixed = false;
            }
            Action::Redo => {
                record.undone = 0;
                record.is_mixed = false;
            }
        }
    }

    /// After the new record at `place`, what was taken back in its folder
    /// cannot be brought back any more, and the oldest ones beyond the limits
    /// go, but for those that wait to be taken back.
    fn make_room(&mut self, place: usize) {
        let several = |record: &Record| record.files.len() > 1;
        let (kind, key) = {
            let record = &self.records[place];
            (several(record), record.key.clone())
        };
        self.records
            .retain(|record| record.undone == 0 || record.key != key);
        let alike = self.records.iter().filter(|it| several(it) == kind);
        let limit = if kind { SEVERAL } else { SINGLE };
        let mut surplus = alike.count().saturating_sub(limit);
        self.records.retain(|record| {
            let is_surplus = surplus > 0 && several(record) == kind;
            surplus -= usize::from(is_surplus);
            let mut waiting = self.waiting.iter();
            !is_surplus || waiting.any(|request| request.number == record.number)
        });
    }

    /// The file at `path` leaves the replacing `number`.
    fn leave(&mut self, number: u64, path: &str) {
        let mut records = self.records.iter_mut();
        if let Some(record) = records.find(|record| record.number == number) {
            record.files.retain(|(known, _)| known != path);
        }
    }

    /// When `record` was taken back, as [`Record::undone`] has it, once
    /// everything that was asked for is done.
    fn undone_after_all(&self, record: &Record) -> u64 {
        let requests = self.requests().enumerate();
        let last = requests
            .filter(|(_, request)| request.number == record.number)
            .last();
        match last {
            None => record.undone,
            Some((place, request)) if request.action == Action::Undo => {
                self.undone + 1 + place as u64
            }
            Some(_) => 0,
        }
    }

    /// The records that `action`, Undo or Redo, can be done with once
    /// everything that was asked for is done, the next one first.
    fn candidates(&self, action: Action) -> impl Iterator<Item = &Record> {
        let redo = action == Action::Redo;
        // The one whose files are being written ends what was taken back in
        // its folder.
        let running = self.running.iter().map(|running| running.request);
        let written = running
            .filter(|request| request.action == Action::Replace)
            .find_map(|request| self.record(request.number));
        let is_over = |record: &Record| {
            written.is_some_and(|written| {
                record.undone > 0 && record.number != written.number && record.key == written.key
            })
        };
        let mut records: Vec<(u64, &Record)> = self
            .records
            .iter()
            .map(|record| (self.undone_after_all(record), record))
            .filter(|(undone, record)| (*undone > 0) == redo && !is_over(record))
            .filter(|(_, record)| !(redo && record.is_partial))
            .collect();
        // No two of them have the same number.
        records.sort_unstable_by_key(|(undone, record)| {
            std::cmp::Reverse(if redo { *undone } else { record.number })
        });
        records.into_iter().map(|(_, record)| record)
    }

    /// What the replacing `record` did to the file whose key is `file`, also
    /// while its files are being written; `None` when it is none of them.
    fn change_of(&self, record: &Record, file: &str) -> Option<Arc<TextChange>> {
        let place = place_below(&record.key, file)?;
        let running = self.running.as_ref().filter(|running| {
            let request = &running.request;
            request.number == record.number && request.action == Action::Replace
        });
        if let Some(running) = running {
            return running.change_of(&place);
        }
        let mut files = record.files.iter();
        files
            .find(|(path, _)| name_key(path) == place)
            .map(|(_, change)| Arc::clone(change))
    }

    /// The entry at `from` has the name of `to` now: the records follow it. The
    /// final paths count, because the windows can spell the same folder in
    /// several ways.
    pub(super) fn moved(&mut self, from: &Path, to: &Path) {
        let (Some(key), Some(name)) = (file_key(from), to.file_name()) else {
            return;
        };
        let name = name.to_string_lossy();
        for record in &mut self.records {
            if let Some(place) = place_below(&record.key, &key) {
                // An entry of the folder: its name changes in the paths.
                rename_in(record.files.iter_mut().map(|(path, _)| path), &place, &name);
                let running = self.running.iter_mut();
                let files = running
                    .filter(|running| running.request.number == record.number)
                    .flat_map(|running| &mut running.files);
                rename_in(files.map(|file| &mut file.path), &place, &name);
            } else if record.key == key || place_below(&key, &record.key).is_some() {
                // The folder itself or one that it lies in.
                let rest = place_below(&key, &record.key).unwrap_or_default();
                record.root =
                    tree::moved_path(&record.root, from, to).unwrap_or_else(|| below(to, &rest));
                record.key = file_key(&record.root).unwrap_or_default();
            }
        }
    }

    /// What came of a step of the window `id` that another window ended.
    fn report_of(&mut self, id: u64) -> Option<Report> {
        let own = self.reports.iter().position(|(window, _)| *window == id);
        own.map(|index| self.reports.remove(index).1)
    }

    /// The window `id` is gone: nothing begins any more that it asked for.
    /// The files that are being written for it go to their end.
    fn let_go(&mut self, id: u64) {
        self.waiting.retain(|request| request.window != id);
        self.reports.retain(|(window, _)| *window != id);
        let running = self.running.as_mut();
        let own = running.filter(|running| running.request.window == id);
        if let Some(look) = own.filter(|running| running.is_look) {
            look.is_stopped = true;
            look.job.stop();
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod late_tests;

#[cfg(test)]
mod window_tests;
