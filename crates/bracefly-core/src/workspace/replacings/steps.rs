//! The steps of replacings in folders: carrying one out in the tabs of every
//! window and in the files on disk, taking it back and bringing it back in all
//! of them.
//!
//! The text of an open file changes in its document, at once and whichever
//! window shows it, and is saved as after typing. The other files are
//! written by a [`Job`], in the background when there are several. The
//! document of a file knows which state of its text a replacing led to, so
//! that Undo in its tab takes the replacing back when that was the last
//! thing done to the text, and Redo brings it back.
//!
//! Undo and Redo look at every file first. When one is not as the replacing
//! left it, a box names it and nothing changes; otherwise one question comes
//! before several files change. In a tab whose own file is as it was, the box
//! offers the step for this tab only: its file then leaves the replacing, which
//! stays one step for the others.
//!
//! No window stands still for many files. It waits for them as long as
//! nobody notices, and goes on with the event at the end of the job. Undo
//! while a replacing still writes lets it begin no other file, and takes back
//! what it has written by then. What opens, moves or goes to the trash waits
//! for its own files alone, which come before the others. A window that is
//! closed meanwhile stays until its files are written, and then closes by
//! itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::messages;
use super::{Action, File, MANY, Record, Report, Request, Running, Texts, ask, question};
use crate::encoding::Encoding;
use crate::file::{Lock, file_key, name_key};
use crate::folder_search::job::Job;
use crate::folder_search::replace::{Failure, Outcome, Step, Task, TextChange, Way};
use crate::frame::Viewport;
use crate::ui::{Event, Platform};
use crate::workspace::Workspace;
use crate::workspace::document::Document;
use crate::workspace::editor::place_below;
use crate::workspace::lower::Lower;
use crate::workspace::outside::Outside;
use crate::workspace::quick_open::below;

/// How often the panel looks how far the files are.
const LOOKS: Duration = Duration::from_millis(100);

/// A change of the text of an open file, and the encoding that the file has
/// after it.
type Planned = (Arc<TextChange>, Encoding);

/// What a step does in each of its files, by their paths from the folder.
type Steps = Vec<(String, Step)>;

/// What `step` makes of the text of `document`, which has caught up with its
/// file ([`Workspace::catch_up`]), and the encoding that the file then has.
fn plan(document: &Document, step: &Step) -> Result<Option<Planned>, Failure> {
    if document.outside == Some(Outside::Gone) {
        return Err(Failure::Gone);
    }
    if let Some(unread) = &document.unread {
        return Err(Failure::System(unread.error()));
    }
    match document.locked() {
        None => {}
        // It has no matches any more.
        Some(Lock::NotText) => return Err(Failure::Changed),
        Some(_) => return Err(Failure::ReadOnly),
    }
    let file = document.view.text_file();
    let text = file.text.to_string();
    let Some(change) = step.plan(&text, file.encoding, file.line_ending, &mut None)? else {
        return Ok(None);
    };
    let encoding = file
        .encoding
        .unless_still(change.encoding(), [&text].into_iter());
    if encoding.is_single_byte() {
        // What cannot be saved is left out, as a file on the disk is.
        let places = change.places(step.way());
        encoding
            .encode(places.pieces(&text), places.new_length(&text))
            .map_err(Failure::Lacking)?;
    }
    Ok(Some((change, encoding)))
}

/// Does `step` of the replacing `number` in the text of `document`, which is
/// then due to be saved as after typing.
fn change_document(document: &mut Document, step: &Step, number: u64) -> Outcome {
    let Some((change, encoding)) = plan(document, step)? else {
        return Ok(None);
    };
    let known = document
        .replaced
        .iter()
        .find(|(of, _)| *of == number)
        .map(|(_, after)| *after);
    let view = &mut document.view;
    let places = change.places(step.way());
    // The state of the text that the replacing left, while Undo or Redo of
    // the tab leads away from it or back to it.
    let now = Some(view.history_state());
    let after = match step.way() {
        Way::Forth => {
            if known.is_some() && known == view.redo_state() {
                view.step_over(false, places);
            } else {
                view.replace_ranges(places);
            }
            Some(view.history_state())
        }
        Way::Back if known == now => {
            view.step_over(true, places);
            now
        }
        // The file was opened after the replacing.
        Way::Back if !view.can_undo() => {
            view.undo_before_opening(places);
            now
        }
        Way::Back => {
            view.replace_ranges(places);
            None
        }
    };
    view.set_encoding(encoding);
    document.replaced.retain(|(of, _)| *of != number);
    document.replaced.extend(after.map(|after| (number, after)));
    document.edited();
    Ok(Some(change))
}

/// Has the threads in the background work on `job`, whose end comes as an
/// event when it `is_told`.
fn start(job: &Arc<Job>, is_told: bool, platform: &mut dyn Platform) {
    for _ in 0..job.threads() {
        let job = Arc::clone(job);
        let work = move || (job.work() && is_told).then_some(Event::Replaced);
        platform.run_in_background(Box::new(work));
    }
}

/// What a job that has ended found in `files`, by their paths.
fn looked(files: Vec<File>, job: &Job) -> HashMap<String, Outcome> {
    let outcomes = files.into_iter().zip(job.outcomes());
    outcomes
        .filter_map(|(file, outcome)| Some((file.path, outcome?)))
        .collect()
}

/// Beginning a step, and going on with it when its files are done.
impl Workspace {
    /// Replaces in files of the folder `root`: `steps` holds what to do with
    /// each, by its path from the folder with `/`. Returns what came of it
    /// when everything is done; the end of several files that are written in
    /// the background comes as an event.
    pub(in crate::workspace) fn replace_in_files(
        &mut self,
        root: PathBuf,
        texts: Texts,
        steps: Steps,
        platform: &mut dyn Platform,
    ) -> Option<Report> {
        // Another window can have begun something while the question was open.
        // The panel says so when it takes longer, and nothing begins here.
        self.advance(self.patience(), true, platform);
        let request = {
            let mut editor = self.editor.borrow_mut();
            if editor.replacings.is_busy() {
                return None;
            }
            let number = editor.next_write();
            editor.replacings.records.push(Record {
                number,
                key: file_key(&root).unwrap_or_default(),
                root,
                texts,
                files: Vec::new(),
                undone: 0,
                is_partial: false,
                is_mixed: false,
                stopped: Vec::new(),
            });
            Request {
                window: self.id,
                tab: None,
                number,
                action: Action::Replace,
                is_alone: false,
            }
        };
        self.carry_out(request, steps, platform)
    }

    /// Does `steps`, those of `request`: the texts of open files change at
    /// once, and the other files are written, a single one at once and
    /// several in the background. Returns what came of it when everything is
    /// done.
    fn carry_out(
        &self,
        request: Request,
        steps: Steps,
        platform: &mut dyn Platform,
    ) -> Option<Report> {
        let (root, writer, number, open) = {
            let mut editor = self.editor.borrow_mut();
            let mut records = editor.replacings.records.iter_mut();
            let record = records.find(|record| record.number == request.number)?;
            record.stopped.clear();
            let root = record.root.clone();
            let (writer, number) = (editor.writer(platform), editor.next_write());
            let open = editor.documents_below(&root);
            (root, writer, number, open)
        };
        let mut files = Vec::with_capacity(steps.len());
        let mut tasks = Vec::new();
        for (path, step) in steps {
            let places = step.places();
            let outcome = open.get(&name_key(&path)).map(|document| {
                self.catch_up(document);
                change_document(&mut document.borrow_mut(), &step, request.number)
            });
            if outcome.is_none() {
                let path = below(&root, &path);
                let followed = self.followed.clone();
                tasks.push(Task {
                    path,
                    step,
                    followed,
                });
            }
            files.push(File {
                path,
                places,
                outcome,
            });
        }
        let is_short = tasks.len() <= 1;
        let keeper = self.editor.borrow().keeper();
        let job = Job::write(writer, number, keeper, tasks);
        if is_short {
            job.work();
            return self
                .conclude(&request, files, &job)
                .map(|(report, _)| report);
        }
        self.run(request, false, files, job, platform);
        None
    }

    /// Has `job` done in the background for `request`, one at a time: it
    /// writes those of `files` that no tab shows, or only looks at them.
    fn run(
        &self,
        request: Request,
        is_look: bool,
        files: Vec<File>,
        job: Arc<Job>,
        platform: &mut dyn Platform,
    ) {
        start(&job, true, platform);
        if !is_look && files.len() > MANY {
            self.tell_others_what_runs(platform);
        }
        let running = &mut self.editor.borrow_mut().replacings.running;
        debug_assert!(running.is_none(), "one at a time");
        *running = Some(Running {
            request,
            is_look,
            files,
            job,
            is_stopped: false,
        });
    }

    /// Wakes the other windows, whose panels say what runs.
    fn tell_others_what_runs(&self, platform: &mut dyn Platform) {
        for window in self.editor.borrow().other_windows(self.id) {
            platform.post_to_window(window, Event::Replaced);
        }
    }

    /// Keeps what `request` did to `files`, of which `job` wrote those that
    /// no tab shows. Returns what came of it, and whether the job was stopped
    /// before its last file.
    fn conclude(&self, request: &Request, files: Vec<File>, job: &Job) -> Option<(Report, bool)> {
        let replacings = &mut self.editor.borrow_mut().replacings;
        let record = replacings.record(request.number)?;
        let mut report = Report {
            action: request.action,
            folder: record.key.clone(),
            texts: record.texts.clone(),
            files: 0,
            matches: 0,
            changes: Vec::new(),
            left_out: Vec::new(),
        };
        let mut written = job.outcomes().into_iter();
        let mut was_cut = false;
        for file in files {
            match file.outcome.or_else(|| written.next().flatten()) {
                Some(Ok(change)) => {
                    report.files += 1;
                    report.matches += file.places;
                    let change = change.map(|change| (file.path, change));
                    report.changes.extend(change);
                }
                Some(Err(failure)) => report.left_out.push((file.path, failure)),
                None => was_cut = true,
            }
        }
        replacings.settled(request, &report, was_cut);
        Some((report, was_cut))
    }

    /// Goes on with what was asked for: what runs ends, and what waits begins
    /// when nothing runs any more. This thread waits until `until` or,
    /// without that, works along to the end: for what runs before a step that
    /// waits, and with `all` also for the files that are written last. What
    /// is not done by then goes on with the event at its end. Returns whether
    /// anything did.
    fn advance(&mut self, until: Option<Instant>, all: bool, platform: &mut dyn Platform) -> bool {
        let mut went_on = false;
        while self.has_ended(until, all) {
            let running = self.editor.borrow_mut().replacings.running.take();
            if let Some(running) = running {
                self.end(running, platform);
            } else {
                let next = self.editor.borrow().replacings.waiting.front().copied();
                let Some(next) = next else {
                    return went_on;
                };
                if next.window != self.id && until.is_some() {
                    // It begins there, where its questions belong.
                    platform.post_to_window(next.window, Event::Replaced);
                    return went_on;
                }
                self.editor.borrow_mut().replacings.waiting.pop_front();
                self.begin(next, platform);
            }
            went_on = true;
        }
        went_on
    }

    /// Whether nothing runs that has not ended, for which this waits as
    /// [`Self::advance`] says.
    fn has_ended(&self, until: Option<Instant>, all: bool) -> bool {
        let job = {
            let replacings = &self.editor.borrow().replacings;
            let Some(running) = &replacings.running else {
                return true;
            };
            if running.is_look && !running.is_stopped {
                // What comes of it can be a question of its own window.
                let is_own = running.request.window == self.id || until.is_none();
                if !is_own {
                    return false;
                }
            } else if !all && replacings.waiting.is_empty() {
                return running.job.has_ended();
            }
            Arc::clone(&running.job)
        };
        job.wait(until)
    }

    /// The job of `running` has ended.
    fn end(&mut self, running: Running, platform: &mut dyn Platform) {
        let Running {
            request,
            is_look,
            files,
            job,
            is_stopped,
        } = running;
        if is_look {
            if !is_stopped {
                self.decide(request, looked(files, &job), platform);
            }
        } else if let Some((report, _)) = self.conclude(&request, files, &job) {
            if is_stopped {
                // The step that stopped it tells what came of both.
                let mut editor = self.editor.borrow_mut();
                let mut records = editor.replacings.records.iter_mut();
                if let Some(record) = records.find(|record| record.number == request.number) {
                    record.stopped.push((request.window, report));
                }
            } else {
                self.tell_window(request.window, report, platform);
            }
        }
        self.tell_others_what_runs(platform);
    }

    /// The turn of `request` has come: its files are looked at, several of
    /// them in the background.
    fn begin(&mut self, request: Request, platform: &mut dyn Platform) {
        let Some((root, steps)) = self.steps_of(&request) else {
            return;
        };
        let (files, tasks) = self.on_disk(&root, &steps);
        if tasks.len() <= 1 {
            self.decide(request, HashMap::new(), platform);
        } else {
            self.run(request, true, files, Job::look(tasks), platform);
        }
    }

    /// Does the step of `request` when all of its files let it, and otherwise
    /// names those that do not. `looked` holds what a job found in the files
    /// that no tab shows; this thread looks at the others.
    fn decide(
        &mut self,
        request: Request,
        looked: HashMap<String, Outcome>,
        platform: &mut dyn Platform,
    ) {
        let Some((root, steps)) = self.steps_of(&request) else {
            return;
        };
        let failures = self.failures_ahead(&root, &steps, looked);
        if failures.is_empty() {
            self.perform(request, steps, platform);
        } else {
            self.refuse(request, &failures, platform);
        }
    }

    /// Does `steps`, those of `request`, whose files let it.
    fn perform(&mut self, request: Request, steps: Steps, platform: &mut dyn Platform) {
        if request.is_alone {
            // What goes back and forth there from now on is a step of its
            // text.
            let replacings = &mut self.editor.borrow_mut().replacings;
            replacings.leave(request.number, &steps[0].0);
        }
        if request.window == self.id {
            self.stepped = request.tab;
        }
        if let Some(report) = self.carry_out(request, steps, platform) {
            self.tell_window(request.window, report, platform);
        }
    }

    /// Names in a box the files that stand in the way of `request`. When that
    /// of its tab is none of them, the box offers the step for this tab only.
    fn refuse(
        &mut self,
        request: Request,
        failures: &[(String, Failure)],
        platform: &mut dyn Platform,
    ) {
        let stopped = {
            let records = &mut self.editor.borrow_mut().replacings.records;
            let mut records = records.iter_mut();
            let record = records.find(|record| record.number == request.number);
            record.map(|record| std::mem::take(&mut record.stopped))
        };
        // What it stopped stays as it is.
        for (window, report) in stopped.into_iter().flatten() {
            self.tell_window(window, report, platform);
        }
        if !self.is_offered(&request, failures) {
            platform.show_error(&messages::refused(request.action, failures, self.language));
        } else if messages::ask_for_tab(request.action, failures, self.language, platform) {
            let request = Request {
                is_alone: true,
                ..request
            };
            self.decide(request, HashMap::new(), platform);
        }
    }

    /// Whether the step of `request` can be done in its tab alone, which is
    /// the active one, when `failures` stand in the way of the others.
    fn is_offered(&self, request: &Request, failures: &[(String, Failure)]) -> bool {
        let active = self.tabs.active().map(|tab| tab.id);
        let editor = self.editor.borrow();
        let record = editor.replacings.record(request.number);
        let place = record
            .zip(request.tab.filter(|tab| Some(*tab) == active))
            .and_then(|(record, tab)| self.path_of_tab(record, tab));
        place.is_some_and(|place| {
            let mut refused = failures.iter();
            !refused.any(|(path, _)| name_key(path) == place)
        })
    }

    /// What `request`, Undo or Redo, does in its files as they are called by
    /// now, below which folder; `None` when there is nothing to do any more.
    fn steps_of(&self, request: &Request) -> Option<(PathBuf, Steps)> {
        let editor = self.editor.borrow();
        let record = editor.replacings.record(request.number)?;
        let mut steps = record.steps(request.action);
        if request.is_alone {
            let place = self.path_of_tab(record, request.tab?)?;
            steps.retain(|(path, _)| name_key(path) == place);
        }
        (!steps.is_empty()).then(|| (record.root.clone(), steps))
    }

    /// The path of the file of the tab with the number `tab` from the folder
    /// of `record`, in lower case; `None` when it lies elsewhere.
    fn path_of_tab(&self, record: &Record, tab: u64) -> Option<String> {
        let tab = self.tabs.iter().find(|known| known.id == tab)?;
        let doc = tab.doc();
        place_below(&record.key, &doc.key()?)
    }

    /// Those of `steps`, below the folder `root`, whose files no tab shows,
    /// with the tasks of a job for them.
    fn on_disk(&self, root: &Path, steps: &[(String, Step)]) -> (Vec<File>, Vec<Task>) {
        let open = self.editor.borrow().documents_below(root);
        let steps = steps.iter();
        steps
            .filter(|(path, _)| !open.contains_key(&name_key(path)))
            .map(|(path, step)| {
                let file = File {
                    path: path.clone(),
                    places: step.places(),
                    outcome: None,
                };
                let (path, step) = (below(root, path), step.clone());
                let followed = self.followed.clone();
                let task = Task {
                    path,
                    step,
                    followed,
                };
                (file, task)
            })
            .unzip()
    }

    /// The files among those of `steps`, below the folder `root`, whose step
    /// cannot be done as they are now, each with the reason. `looked` is as
    /// in [`Self::decide`].
    fn failures_ahead(
        &self,
        root: &Path,
        steps: &[(String, Step)],
        mut looked: HashMap<String, Outcome>,
    ) -> Vec<(String, Failure)> {
        let open = self.editor.borrow().documents_below(root);
        let mut failures = Vec::new();
        for (path, step) in steps {
            let failure = if let Some(document) = open.get(&name_key(path)) {
                self.catch_up(document);
                plan(&document.borrow(), step).err()
            } else {
                let outcome = looked.remove(path).unwrap_or_else(|| {
                    let path = below(root, path);
                    // Another replacing can be writing it.
                    self.finish_at(&path);
                    let task = Task {
                        path,
                        step: step.clone(),
                        followed: self.followed.clone(),
                    };
                    task.look(&mut None)
                });
                outcome.err()
            };
            failures.extend(failure.map(|failure| (path.clone(), failure)));
        }
        failures
    }
}

/// What the windows see of it.
impl Workspace {
    /// Goes on with the replacings after an event, and tells what came of
    /// those that this window asked for. Returns whether the window changed.
    pub(in crate::workspace) fn follow_replacings(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.advance(Some(Instant::now()), false, platform);
        self.show_stepped(viewport);
        changed |= self.tell_own(platform);
        let progress = self.replacing_now();
        changed |= self.panel.follow_progress(progress) && self.shows(Lower::Search);
        changed
    }

    /// Shows the place that a step changed in the tab where it was asked for.
    fn show_stepped(&mut self, viewport: &Viewport) {
        let Some(stepped) = self.stepped.take() else {
            return;
        };
        for island in self.text_islands(viewport) {
            let tab = self.tab_on(island.side);
            if let Some(tab) = tab.filter(|tab| tab.id == stepped) {
                let (_, text) = self.parts_of(&island).text;
                tab.doc_mut().view_of(tab.id).reveal(&text);
            }
        }
    }

    /// Tells what came of a step in the window `window`, which asked for it.
    fn tell_window(&mut self, window: u64, report: Report, platform: &mut dyn Platform) {
        if window == self.id {
            self.tell(&report, platform);
            return;
        }
        let mut editor = self.editor.borrow_mut();
        if editor.has_window(window) {
            editor.replacings.reports.push((window, report));
            platform.post_to_window(window, Event::Replaced);
        }
    }

    /// Tells what came of the steps of this window that another one ended.
    /// Returns whether there were any.
    fn tell_own(&mut self, platform: &mut dyn Platform) -> bool {
        let mut told = false;
        loop {
            let report = self.editor.borrow_mut().replacings.report_of(self.id);
            let Some(report) = report else {
                return told;
            };
            self.tell(&report, platform);
            told = true;
        }
    }

    /// Tells what came of a replacing that this window asked for: the panel
    /// notes it and searches again, and a box names the files that it left
    /// as they were.
    pub(in crate::workspace) fn tell(&mut self, report: &Report, platform: &mut dyn Platform) {
        self.note_replaced(report, platform);
        self.tell_left_out(report, platform);
    }

    /// Names the files that a replacing left as they were in a box, if there
    /// are any.
    pub(in crate::workspace) fn tell_left_out(&self, report: &Report, platform: &mut dyn Platform) {
        if !report.left_out.is_empty() {
            platform.show_error(&messages::left_out(report, self.language));
        }
    }

    /// What is being done in the files of a folder, by whichever window:
    /// first of all what this one asked for and still waits for. With many
    /// files it comes with how much of them is done, in hundredths.
    pub(in crate::workspace) fn replacing_now(&self) -> Option<(Action, Option<u8>)> {
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let mut own = replacings.waiting.iter().rev();
        if let Some(own) = own.find(|request| request.window == self.id) {
            return Some((own.action, None));
        }
        let running = replacings.running.as_ref();
        let Some(running) = running.filter(|running| !running.is_stopped) else {
            let next = replacings.waiting.front();
            return next.map(|next| (next.action, None));
        };
        let is_long = !running.is_look && running.files.len() > MANY;
        let percent = is_long.then(|| running.job.percent());
        Some((running.request.action, percent))
    }

    /// How long until the panel looks again how far the files are.
    pub(in crate::workspace) fn replacing_wait(&self) -> Option<Duration> {
        let shows_percent = self.shows(Lower::Search) && self.panel.has_percent();
        shows_percent.then_some(LOOKS)
    }

    /// Whether something that this window asked for is not done yet.
    pub(in crate::workspace) fn has_requests(&self) -> bool {
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let running = replacings.running.iter().map(|running| &running.request);
        let mut requests = running.chain(&replacings.waiting);
        requests.any(|request| request.window == self.id)
    }

    /// Goes on with what this window asked for before it closes, waiting
    /// until `until` or, without that, to the end, and tells what came of it.
    /// Returns whether all of it is done.
    pub(in crate::workspace) fn settle_own(
        &mut self,
        until: Option<Instant>,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.has_requests() {
            self.advance(until, true, platform);
        }
        self.tell_own(platform);
        !self.has_requests()
    }

    /// The window is gone: nothing begins any more that it asked for, and
    /// whoever waits behind that goes on.
    pub(in crate::workspace) fn let_replacings_go(&self, platform: &mut dyn Platform) {
        let next = {
            let replacings = &mut self.editor.borrow_mut().replacings;
            replacings.let_go(self.id);
            replacings.waiting.front().copied()
        };
        if let Some(next) = next {
            platform.post_to_window(next.window, Event::Replaced);
        }
    }

    /// Has the files at `path`, a file or a folder, done before the others
    /// that a replacing works on, and waits for these: what opens, moves or
    /// goes to the trash is as the replacing leaves it.
    pub(in crate::workspace) fn finish_at(&self, path: &Path) {
        // No replacing goes there, and nobody asks what lies behind such a link.
        if self.leads_away(path) {
            return;
        }
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let Some(running) = &replacings.running else {
            return;
        };
        let record = replacings.record(running.request.number);
        let Some((record, entry)) = record.zip(file_key(path)) else {
            return;
        };
        // Everything lies below the folder itself and those above it.
        let has_all = entry == record.key || place_below(&entry, &record.key).is_some();
        let place = place_below(&record.key, &entry);
        if !has_all && place.is_none() {
            return;
        }
        let is_there = |file: &File| {
            has_all
                || place.as_ref().is_some_and(|place| {
                    let file = name_key(&file.path);
                    let rest = file.strip_prefix(place.as_str());
                    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
        };
        let on_disk = running.files.iter().filter(|file| file.outcome.is_none());
        let wanted: Vec<bool> = on_disk.map(is_there).collect();
        running.job.finish_those(|index| wanted[index]);
    }
}

/// Undo and Redo.
impl Workspace {
    /// Undo, or with `undo` false Redo, while the text has the keys: takes a
    /// replacing in files back or brings it back when that is what the last
    /// step of the text was; `None` when it is a step of this text alone.
    pub(in crate::workspace) fn undo_in_files(
        &mut self,
        undo: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let action = if undo { Action::Undo } else { Action::Redo };
        let number = match self.on_its_way() {
            Some(asked) => {
                // Only the opposite of a step makes sense before it came.
                let editor = self.editor.borrow();
                let mut candidates = editor.replacings.candidates(action);
                if !candidates.any(|record| record.number == asked.number) {
                    return Some(false);
                }
                asked.number
            }
            None => self.replacing_in_tab(action)?,
        };
        let tab = self.tabs.active()?.id;
        self.put(number, action, Some(tab), platform);
        self.show_stepped(viewport);
        Some(true)
    }

    /// The last step for the file of the active tab that was asked for and
    /// has not begun, while the text is still where the first one leads from.
    pub(super) fn on_its_way(&self) -> Option<Request> {
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let mut ahead = replacings.ahead().peekable();
        ahead.peek()?;
        let doc = self.tabs.active()?.doc();
        let file = doc.key()?;
        let mut own = ahead.filter_map(|request| {
            let record = replacings.record(request.number)?;
            Some((*request, replacings.change_of(record, &file)?))
        });
        let (first, change) = own.next()?;
        let text = &doc.view.text;
        let is_there = change.starts_at(first.action.way(), text.chunks(0..text.len_bytes()));
        is_there.then(|| own.next_back().map_or(first, |(last, _)| last))
    }

    /// The replacing that `action`, Undo or Redo, means in the active tab:
    /// the one that led to its text as it is, or to the one that Redo leads
    /// to. In a tab without such a step, as when the file was opened later,
    /// it is the next one of the file that fits its text.
    pub(super) fn replacing_in_tab(&self, action: Action) -> Option<u64> {
        let doc = self.tabs.active()?.doc();
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let mut candidates = replacings.candidates(action).peekable();
        candidates.peek()?;
        let view = &doc.view;
        let file = doc.key()?;
        let state = match action {
            Action::Redo => view.redo_state(),
            _ => view.can_undo().then(|| view.history_state()),
        };
        if let Some(state) = state {
            let (number, _) = doc.replaced.iter().find(|(_, after)| *after == state)?;
            return candidates
                .find(|record| record.number == *number)
                .filter(|record| replacings.change_of(record, &file).is_some())
                .map(|record| record.number);
        }
        let (number, change) = candidates
            .find_map(|record| Some((record.number, replacings.change_of(record, &file)?)))?;
        let text = view.text.chunks(0..view.text.len_bytes());
        change.starts_at(action.way(), text).then_some(number)
    }

    /// The replacing that `action`, Undo or Redo, means in the panel: the
    /// next one in the folder `root` that had `texts` in its fields.
    pub(in crate::workspace) fn replacing_with(
        &self,
        action: Action,
        root: &Path,
        texts: &Texts,
    ) -> Option<u64> {
        let folder = file_key(root)?;
        let editor = self.editor.borrow();
        let mut candidates = editor.replacings.candidates(action);
        candidates
            .find(|record| record.key == folder && record.texts == *texts)
            .map(|record| record.number)
    }

    /// Takes the replacing `number` back or brings it back, in all of its
    /// files or in none: those that are not as it left them are named and
    /// nothing changes, unless the user, who asked for it in the tab with the
    /// number `tab`, wants it there alone. Before several files change comes
    /// a question, and after it another look at them.
    pub(in crate::workspace) fn put(
        &mut self,
        number: u64,
        action: Action,
        tab: Option<u64>,
        platform: &mut dyn Platform,
    ) {
        let request = Request {
            window: self.id,
            tab,
            number,
            action,
            is_alone: false,
        };
        let failures = self.look_ahead(&request, platform);
        if let Some(failures) = failures.as_ref().filter(|it| !it.is_empty()) {
            self.refuse(request, failures, platform);
            return;
        }
        let Some((texts, files)) = self.texts_and_files(number) else {
            return;
        };
        if files > 1 {
            let question = question(action, &texts, 0, files, self.language);
            if !ask(&question, action, self.language, platform) {
                return;
            }
        } else if failures.is_some()
            && let Some((_, steps)) = self.steps_of(&request)
        {
            self.perform(request, steps, platform);
            return;
        }
        // Everything can be different since the question came.
        if self.is_short(&request) {
            self.decide(request, HashMap::new(), platform);
            return;
        }
        let until = self.patience();
        self.editor.borrow_mut().replacings.enqueue(request);
        self.advance(until, false, platform);
    }

    /// What stood in the fields for the replacing `number`, and how many
    /// files it has, also while they are being written.
    fn texts_and_files(&self, number: u64) -> Option<(Texts, usize)> {
        let editor = self.editor.borrow();
        let replacings = &editor.replacings;
        let record = replacings.record(number)?;
        let running = replacings.running.as_ref().filter(|running| {
            running.request.number == number && running.request.action == Action::Replace
        });
        let files = running.map_or(record.files.len(), |running| running.files.len());
        Some((record.texts.clone(), files))
    }

    /// Whether the step of `request` is done at once, also while the files of
    /// another replacing are being written: tabs show its files, but for one
    /// at most. In the tabs the other one is done already, and that one file
    /// comes first ([`Self::finish_at`]). What has not begun goes before it.
    fn is_short(&self, request: &Request) -> bool {
        let comes_next = {
            let replacings = &self.editor.borrow().replacings;
            let running = replacings.running.as_ref();
            let is_another = |running: &Running| running.request.number != request.number;
            replacings.ahead().next().is_none() && running.is_none_or(is_another)
        };
        let steps = self.steps_of(request).filter(|_| comes_next);
        steps.is_some_and(|(root, steps)| self.on_disk(&root, &steps).1.len() <= 1)
    }

    /// The files that stand in the way of `request` before the user is asked
    /// about it; `None` when the look at them takes too long, or when steps
    /// that were asked for before can still change them.
    fn look_ahead(
        &self,
        request: &Request,
        platform: &mut dyn Platform,
    ) -> Option<Vec<(String, Failure)>> {
        let is_busy = self.editor.borrow().replacings.is_busy();
        if is_busy && !self.is_short(request) {
            return None;
        }
        let (root, steps) = self.steps_of(request)?;
        let (files, tasks) = self.on_disk(&root, &steps);
        let mut found = HashMap::new();
        if tasks.len() > 1 {
            let look = Job::look(tasks);
            start(&look, false, platform);
            if !look.wait(self.patience()) {
                look.stop();
                return None;
            }
            found = looked(files, &look);
        }
        Some(self.failures_ahead(&root, &steps, found))
    }
}
