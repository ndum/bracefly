//! Work that can take longer than an event may: it runs on a thread of its own
//! beside the windows. A window asks now and then how far it is, takes what
//! comes of it, and drops it when nobody wants it any more, which stops it. A
//! thread of the platform layer would not do, because the first files are read
//! before there is a window.

use std::fmt;
use std::mem;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use crate::panics;

/// From how many bytes on a text is freed, and its digest made, beside the
/// windows.
pub(crate) const LARGE: usize = 4 << 20;

/// How far a work is, and whether anybody still wants it.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    is_stopped: AtomicBool,
    done: AtomicU64,
    /// How much there is to do; zero when that is not known.
    whole: u64,
}

impl Progress {
    /// Whether the work is to end, because nobody wants it any more.
    pub(crate) fn is_stopped(&self) -> bool {
        self.stop().load(Ordering::Relaxed)
    }

    /// What says so.
    pub(crate) const fn stop(&self) -> &AtomicBool {
        &self.is_stopped
    }

    /// Notes that `done` of it is done by now.
    pub(crate) fn reached(&self, done: u64) {
        self.done.store(done, Ordering::Relaxed);
    }

    /// How much of it is done, in hundredths.
    fn percent(&self) -> Option<u8> {
        let done = self.done.load(Ordering::Relaxed).min(self.whole);
        let percent = (u128::from(done) * 100).checked_div(u128::from(self.whole))?;
        u8::try_from(percent).ok()
    }
}

/// What the window and the thread share.
struct Shared<T> {
    progress: Progress,
    /// What came of the work once it has ended, or with what it panicked.
    outcome: Mutex<Option<thread::Result<T>>>,
    /// Told when it ends.
    ended: Condvar,
}

/// A work as the window holds it.
pub(crate) struct Work<T: Send + 'static> {
    shared: Arc<Shared<T>>,
    /// When it began.
    since: Instant,
}

impl<T: Send + 'static> Work<T> {
    /// Does `work`, which has `whole` to do, on a thread of its own.
    pub(crate) fn begin(whole: u64, work: impl FnOnce(&Progress) -> T + Send + 'static) -> Self {
        let (begun, task) = Self::prepared(whole, work);
        on_thread(Box::new(task));
        begun
    }

    /// `work`, which has `whole` to do, as the window holds it, and what the
    /// caller has to run on a thread for it.
    pub(crate) fn prepared(
        whole: u64,
        work: impl FnOnce(&Progress) -> T + Send + 'static,
    ) -> (Self, impl FnOnce() + Send + 'static) {
        let prepared = Self::with(whole, None);
        let shared = Arc::clone(&prepared.shared);
        let task = move || {
            // Nothing that the work changes outlives a panic of it.
            let outcome = panics::contained(|| work(&shared.progress));
            *lock(&shared.outcome) = Some(outcome);
            shared.ended.notify_all();
        };
        (prepared, task)
    }

    /// A work that was done at once, with `outcome`.
    pub(crate) fn done(outcome: T) -> Self {
        Self::with(0, Some(Ok(outcome)))
    }

    fn with(whole: u64, outcome: Option<thread::Result<T>>) -> Self {
        let progress = Progress {
            whole,
            ..Progress::default()
        };
        Self {
            shared: Arc::new(Shared {
                progress,
                outcome: Mutex::new(outcome),
                ended: Condvar::new(),
            }),
            since: Instant::now(),
        }
    }

    /// When the work began.
    pub(crate) const fn since(&self) -> Instant {
        self.since
    }

    /// How much of it is done, in hundredths, where that is known.
    pub(crate) fn percent(&self) -> Option<u8> {
        self.shared.progress.percent()
    }

    /// Whether the work has ended.
    pub(crate) fn has_ended(&self) -> bool {
        lock(&self.shared.outcome).is_some()
    }

    /// Waits for the end of the work, at most up to `until`; returns whether
    /// it has ended.
    pub(crate) fn wait(&self, until: Option<Instant>) -> bool {
        let goes_on = |outcome: &mut Option<_>| outcome.is_none();
        let ended = &self.shared.ended;
        let Some(until) = until else {
            // A test says so when the end never comes, or when nobody is told
            // of it.
            #[cfg(test)]
            {
                crate::testing::let_all_end();
                let limit = Instant::now() + crate::testing::LONGEST;
                let has_ended = self.wait(Some(limit));
                assert!(has_ended && Instant::now() < limit, "it never ends");
            }
            drop(ended.wait_while(lock(&self.shared.outcome), goes_on));
            return true;
        };
        let left = until.saturating_duration_since(Instant::now());
        let waited = ended.wait_timeout_while(lock(&self.shared.outcome), left, goes_on);
        let (outcome, _) = waited.unwrap_or_else(PoisonError::into_inner);
        outcome.is_some()
    }

    /// What came of the work, or the work itself while it goes on. A panic of
    /// it goes on here, as if the window had done the work.
    pub(crate) fn end(self) -> Result<T, Self> {
        let outcome = lock(&self.shared.outcome).take();
        match outcome {
            None => Err(self),
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(reason)) => panics::go_on(reason),
        }
    }
}

impl<T: Send + 'static> Drop for Work<T> {
    fn drop(&mut self) {
        self.shared
            .progress
            .is_stopped
            .store(true, Ordering::Relaxed);
        // The thread frees what it leaves behind, unless it had ended before.
        // That can be a large text, which takes its time.
        if mem::needs_drop::<T>()
            && let Some(outcome) = lock(&self.shared.outcome).take()
        {
            free(outcome);
        }
    }
}

impl<T: Send + 'static> fmt::Debug for Work<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.shared.progress.fmt(formatter)
    }
}

/// What `mutex` guards; no thread leaves it half changed.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `task` on a thread of its own, or here where the system has none left: then somebody
/// waits, and nothing is lost. In a box, so that the program holds the start of a thread once
/// and not for every kind of work.
pub fn on_thread(task: Box<dyn FnOnce() + Send>) {
    let task = Arc::new(Mutex::new(Some(task)));
    let run = |task: &Mutex<Option<Box<dyn FnOnce() + Send>>>| {
        let task = lock(task).take();
        if let Some(task) = task {
            task();
        }
    };
    let own = Arc::clone(&task);
    if thread::Builder::new().spawn(move || run(&own)).is_err() {
        run(&task);
    }
}

/// Frees `value` on a thread of its own, because giving back the memory of a
/// large text takes longer than a window should wait.
pub(crate) fn free(value: impl Send + 'static) {
    on_thread(Box::new(move || drop(value)));
}

/// Frees `value`, which holds about `bytes` bytes of text, beside the windows
/// when that is a large one, and at once when it is not worth a thread.
pub(crate) fn free_when_large(value: impl Send + 'static, bytes: usize) {
    if bytes > LARGE {
        free(value);
    }
}

#[cfg(test)]
mod tests {
    use super::{LARGE, Work, free_when_large};
    use crate::testing::LONGEST;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread::ThreadId;
    use std::time::Instant;

    #[test]
    fn a_work_tells_how_far_it_is_and_what_came_of_it() {
        let (go, wait) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        let work = Work::begin(300, move |progress| {
            for step in 1..=4 {
                wait.recv().expect("told to go on");
                progress.reached(100 * step);
                tell.send(()).expect("somebody listens");
            }
            wait.recv().expect("told to end");
            "done"
        });
        assert_eq!(work.percent(), Some(0));
        // A file that has grown since gives more than there was to read.
        for percent in [33, 66, 100, 100] {
            go.send(()).expect("it runs");
            told.recv().expect("a step is done");
            assert_eq!(work.percent(), Some(percent));
        }
        // It goes on: a wait that is over at once, and no outcome.
        assert!(!work.wait(Some(Instant::now())));
        let work = work.end().expect_err("not ended yet");
        go.send(()).expect("it runs");
        assert!(work.wait(None));
        assert_eq!(work.end().expect("ended"), "done");
        // One that is done at once has its outcome from the start.
        let work = Work::done(7);
        assert!(work.wait(Some(Instant::now())));
        assert_eq!(work.percent(), None);
        assert_eq!(work.end().expect("ended"), 7);
    }

    #[test]
    fn a_work_for_a_thread_of_somebody_else_begins_when_that_runs_it() {
        let (work, task) = Work::prepared(0, |_| "done");
        assert!(!work.wait(Some(Instant::now())));
        std::thread::spawn(task);
        assert!(work.wait(None));
        assert_eq!(work.end().expect("ended"), "done");
        // A window that waits hears of a panic, too.
        let (work, task) = Work::<()>::prepared(0, |_| std::panic::panic_any(9_u8));
        std::thread::spawn(task);
        assert!(work.wait(None));
    }

    #[test]
    fn a_work_that_nobody_wants_any_more_is_told_so() {
        let (tell, told) = mpsc::channel();
        let work = Work::begin(0, move |progress| {
            while !progress.is_stopped() {
                std::thread::yield_now();
            }
            tell.send(()).expect("somebody listens");
        });
        drop(work);
        told.recv_timeout(LONGEST).expect("it ended");
    }

    #[test]
    fn a_panic_of_the_work_goes_on_where_its_outcome_is_taken() {
        let work: Work<()> = Work::begin(0, |_| std::panic::panic_any(9_u8));
        work.wait(None);
        let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.end()));
        let reason = taken.expect_err("it goes on");
        assert_eq!(reason.downcast_ref::<u8>(), Some(&9));
    }

    #[test]
    fn only_a_large_value_is_freed_beside_the_windows() {
        struct Told(mpsc::Sender<ThreadId>);
        impl Drop for Told {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let (tell, told) = mpsc::channel();
        let here = std::thread::current().id();
        let is_freed_here = |bytes| {
            free_when_large(Told(tell.clone()), bytes);
            told.recv().expect("freed") == here
        };
        assert!(is_freed_here(LARGE));
        assert!(!is_freed_here(LARGE + 1));
    }

    #[test]
    fn what_a_work_left_behind_is_freed() {
        struct Told(Arc<AtomicBool>, mpsc::Sender<()>);
        impl Drop for Told {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
                let _ = self.1.send(());
            }
        }
        let (tell, told) = mpsc::channel();
        let is_free = Arc::new(AtomicBool::new(false));
        let value = Told(Arc::clone(&is_free), tell);
        let work = Work::begin(0, move |_| value);
        work.wait(None);
        assert!(!is_free.load(Ordering::SeqCst));
        drop(work);
        told.recv().expect("freed");
        assert!(is_free.load(Ordering::SeqCst));
    }
}
