//! Steps on many files that several threads share, for replacing in a folder. A
//! job changes its files, or it only looks whether it could. Nobody has to wait
//! for all of it: a file that somebody needs comes before the others, and a job
//! that nobody wants any more begins no other file.

use std::collections::VecDeque;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use super::replace::{Failure, Outcome, Task, TextChange};
use super::workers;
use crate::chronicle::Chronicle;
use crate::panics;
use crate::regex::Cache;
use crate::save::Writer;

/// What a job does with its files.
#[derive(Debug)]
enum Purpose {
    /// It changes them, as the write with this number of the writer, and the
    /// local history keeps what they had.
    Write(Writer, u64, Chronicle),
    /// It only finds out what it would do in each.
    Look,
}

/// How far a job is.
#[derive(Debug)]
struct State {
    /// The files that no thread has begun, by index, in the order in which
    /// their turn comes.
    waiting: VecDeque<usize>,
    /// Those that a thread has begun and not ended.
    begun: Vec<usize>,
    /// What came of each file; nothing where that is still open, and nothing
    /// for good where the job was stopped before.
    outcomes: Vec<Option<Outcome>>,
}

impl State {
    const fn has_ended(&self) -> bool {
        self.waiting.is_empty() && self.begun.is_empty()
    }
}

/// Steps on files, each on another one, which several threads share.
#[derive(Debug)]
pub(crate) struct Job {
    purpose: Purpose,
    tasks: Vec<Task>,
    state: Mutex<State>,
    /// Told whenever a file has ended.
    told: Condvar,
}

/// Runs `work`, whose panic, a defect of the editor, becomes an outcome, so
/// that nobody waits for the file for good.
fn guarded(cache: &mut Option<Cache>, work: impl FnOnce(&mut Option<Cache>) -> Outcome) -> Outcome {
    panics::contained(|| work(cache)).unwrap_or_else(|_| {
        *cache = None;
        Err(Failure::Broken)
    })
}

impl Job {
    /// A job that does `tasks`, as write `number` of `writer`, and hands what the
    /// files had before to `keeper`; no thread works on it yet.
    pub(crate) fn write(
        writer: Writer,
        number: u64,
        keeper: Chronicle,
        tasks: Vec<Task>,
    ) -> Arc<Self> {
        Self::new(Purpose::Write(writer, number, keeper), tasks)
    }

    /// A job that finds out what comes of `tasks` and changes no file.
    pub(crate) fn look(tasks: Vec<Task>) -> Arc<Self> {
        Self::new(Purpose::Look, tasks)
    }

    fn new(purpose: Purpose, tasks: Vec<Task>) -> Arc<Self> {
        Arc::new(Self {
            purpose,
            state: Mutex::new(State {
                waiting: (0..tasks.len()).collect(),
                begun: Vec::new(),
                outcomes: tasks.iter().map(|_| None).collect(),
            }),
            told: Condvar::new(),
            tasks,
        })
    }

    /// How many threads are to call [`Job::work`].
    pub(crate) fn threads(&self) -> usize {
        workers().min(self.tasks.len())
    }

    /// How many of its files are done, in hundredths.
    pub(crate) fn percent(&self) -> u8 {
        let state = self.lock();
        let open = state.waiting.len() + state.begun.len();
        let done = self.tasks.len() - open;
        let percent = (done * 100).checked_div(self.tasks.len());
        percent.map_or(100, |percent| u8::try_from(percent).unwrap_or(100))
    }

    /// Works on the files until none is left to begin. Returns whether the
    /// job ended with a file of this thread, which one thread is told.
    pub(crate) fn work(&self) -> bool {
        self.work_on(|_| true)
    }

    /// The same, as long as the next file is one that `is_wanted`.
    fn work_on(&self, is_wanted: impl Fn(usize) -> bool) -> bool {
        let mut cache = None;
        let mut has_ended = false;
        let mut state = self.lock();
        while let Some(index) = state.waiting.pop_front_if(|index| is_wanted(*index)) {
            state.begun.push(index);
            drop(state);
            let outcome = guarded(&mut cache, |cache| self.do_task(&self.tasks[index], cache));
            state = self.lock();
            state.begun.retain(|begun| *begun != index);
            state.outcomes[index] = Some(outcome);
            has_ended = state.has_ended();
            self.told.notify_all();
        }
        has_ended
    }

    fn do_task(&self, task: &Task, cache: &mut Option<Cache>) -> Outcome {
        match &self.purpose {
            Purpose::Write(writer, number, keeper) => task.run(writer, *number, keeper, cache),
            Purpose::Look => task.look(cache),
        }
    }

    /// Lets no thread begin another file; those that are begun go to their
    /// ends. When there are none, no thread tells of the end of the job.
    pub(crate) fn stop(&self) {
        self.lock().waiting.clear();
    }

    /// Whether no file is left to do.
    pub(crate) fn has_ended(&self) -> bool {
        self.lock().has_ended()
    }

    /// Waits for the end of the job, at most up to `until`; returns whether
    /// it has ended. Without `until` this thread works along.
    pub(crate) fn wait(&self, until: Option<Instant>) -> bool {
        let Some(until) = until else {
            self.finish_those(|_| true);
            return true;
        };
        let left = until.saturating_duration_since(Instant::now());
        let goes_on = |state: &mut State| !state.has_ended();
        let waited = self.told.wait_timeout_while(self.lock(), left, goes_on);
        let (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        state.has_ended()
    }

    /// Has the files of the tasks that `is_wanted` picks done before the
    /// others, works along on them and waits for them. When the job ends
    /// with them, nobody is told.
    pub(crate) fn finish_those(&self, is_wanted: impl Fn(usize) -> bool) {
        {
            let mut state = self.lock();
            let waiting = mem::take(&mut state.waiting);
            let (first, others): (Vec<_>, Vec<_>) =
                waiting.into_iter().partition(|index| is_wanted(*index));
            state.waiting = first.into_iter().chain(others).collect();
        }
        self.work_on(&is_wanted);
        let is_open = |state: &mut State| state.begun.iter().any(|index| is_wanted(*index));
        drop(self.told.wait_while(self.lock(), is_open));
    }

    /// What the job changed in the file of the task `index`, if it did so
    /// by now.
    pub(crate) fn change(&self, index: usize) -> Option<Arc<TextChange>> {
        match self.lock().outcomes.get(index)? {
            Some(Ok(change)) => change.clone(),
            _ => None,
        }
    }

    /// What came of each file, once the job has ended; nothing for one that
    /// it did not begin because it was stopped.
    pub(crate) fn outcomes(&self) -> Vec<Option<Outcome>> {
        mem::take(&mut self.lock().outcomes)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "job_tests.rs"]
mod tests;
