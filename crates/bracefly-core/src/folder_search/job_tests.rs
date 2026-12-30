//! A job that several threads share: which files come first, who waits for
//! which, and what is left of it when it was stopped.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::Job;
use crate::chronicle::Chronicle;
use crate::file::{RenameReplace, ReplaceFile, WriteOut};
use crate::folder_search::replace::tests::{NoWriter, ended, searched};
use crate::folder_search::replace::{Failure, Task};
use crate::folder_search::tests::query;
use crate::save::Writer;
use crate::system_error::SystemError;
use crate::testing::{LONGEST, Place, Random};

/// A folder with `count` files that each hold a "one", and the tasks that
/// make a "two" of it.
fn files(test: &str, count: usize) -> (Place, Vec<Task>) {
    let place = Place::new(&format!("folder-job-{test}"));
    for file in 0..count {
        place.write(&name(file), "one\n");
    }
    let tasks = searched(query(&place, "one")).tasks("two", &[]);
    assert_eq!(tasks.len(), count);
    (place, tasks)
}

fn name(file: usize) -> String {
    format!("{file:03}.txt")
}

/// Which of the first `count` files in `place` hold the new text.
fn changed(place: &Place, count: usize) -> Vec<usize> {
    let is_new = |file: &usize| match std::fs::read(place.join(name(*file))).as_deref() {
        Ok(b"two\n") => true,
        Ok(b"one\n") => false,
        other => panic!("{file}: {other:?}"),
    };
    (0..count).filter(is_new).collect()
}

/// The writes of a job: those that have begun, in their order, and the files
/// whose writes wait until they are let go.
#[derive(Default)]
struct Writes {
    state: Mutex<(Vec<usize>, HashSet<usize>)>,
    changed: Condvar,
}

impl Writes {
    /// The writes, of which that of each file in `held` waits.
    fn holding(held: impl IntoIterator<Item = usize>) -> Arc<Self> {
        let state = (Vec::new(), held.into_iter().collect());
        Arc::new(Self {
            state: Mutex::new(state),
            ..Self::default()
        })
    }

    fn state(&self) -> MutexGuard<'_, (Vec<usize>, HashSet<usize>)> {
        self.state.lock().expect("no panic")
    }

    fn begun(&self) -> Vec<usize> {
        self.state().0.clone()
    }

    fn release(&self, file: usize) {
        self.state().1.remove(&file);
        self.changed.notify_all();
    }

    /// Waits while `goes_on`.
    fn wait_while(&self, goes_on: impl Fn(&(Vec<usize>, HashSet<usize>)) -> bool) {
        let waited = self
            .changed
            .wait_timeout_while(self.state(), LONGEST, |state| goes_on(state));
        assert!(!waited.expect("no panic").1.timed_out(), "it never comes");
    }

    /// Waits until the write of `file` has begun.
    fn wait_for(&self, file: usize) {
        self.wait_while(|(begun, _)| !begun.contains(&file));
    }
}

/// Writes as `Writes` lets it.
struct Watched(Arc<Writes>);

impl ReplaceFile for Watched {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let file = stem.and_then(|stem| stem.parse().ok()).expect("a number");
        self.0.state().0.push(file);
        self.0.changed.notify_all();
        self.0.wait_while(|(_, held)| held.contains(&file));
        RenameReplace.replace_file(path, contents)
    }
}

/// A job for `tasks` whose writes go as `writes` lets them.
fn watched(tasks: Vec<Task>, writes: &Arc<Writes>) -> Arc<Job> {
    let writer = Writer::new(Arc::new(Watched(Arc::clone(writes))));
    Job::write(writer, 1, Chronicle::default(), tasks)
}

#[test]
fn many_files_are_changed_by_several_threads() {
    let (place, tasks) = files("many", 60);
    let writes = Arc::default();
    let job = watched(tasks, &writes);
    assert!(job.threads() >= 1 && job.threads() <= 60);
    assert!(!job.has_ended());
    let ends = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                if job.work() {
                    ends.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    // One thread, and no other, tells the end.
    assert_eq!(ends.load(Ordering::Relaxed), 1);
    assert!(job.has_ended());
    assert!(!job.work(), "nothing is left");
    let outcomes = ended(&job);
    assert_eq!(outcomes.len(), 60);
    assert!(outcomes.iter().all(|it| matches!(it, Ok(Some(_)))));
    assert_eq!(changed(&place, 60).len(), 60);
    assert_eq!(writes.begun().len(), 60);
}

#[test]
fn whoever_waits_for_a_job_works_along() {
    let (place, tasks) = files("along", 2);
    // No thread was started, and the job ends nevertheless.
    assert_eq!(ended(&watched(tasks, &Arc::default())).len(), 2);
    assert_eq!(changed(&place, 2), [0, 1]);
}

/// Tells that a write begins, and writes a little later.
struct SlowWriter(Arc<Barrier>);

impl ReplaceFile for SlowWriter {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        self.0.wait();
        std::thread::sleep(Duration::from_millis(50));
        RenameReplace.replace_file(path, contents)
    }
}

#[test]
fn whoever_waits_for_a_job_waits_for_the_file_of_another_thread() {
    let (place, tasks) = files("wait", 1);
    let begun = Arc::new(Barrier::new(2));
    let writer = Writer::new(Arc::new(SlowWriter(Arc::clone(&begun))));
    let job = Job::write(writer, 1, Chronicle::default(), tasks);
    std::thread::scope(|scope| {
        scope.spawn(|| job.work());
        begun.wait();
        assert!(matches!(ended(&job)[..], [Ok(Some(_))]));
        assert_eq!(changed(&place, 1), [0]);
    });
}

#[test]
fn a_write_that_fails_or_panics_is_the_outcome_of_its_file_only() {
    let place = Place::new("folder-job-fails");
    place.write("fail.txt", "one\n");
    place.write("panic.txt", "one\n");
    let tasks = searched(query(&place, "one")).tasks("1", &[]);
    let outcomes = ended(&Job::write(
        Writer::new(Arc::new(NoWriter)),
        1,
        Chronicle::default(),
        tasks,
    ));
    let failures: Vec<&Failure> = outcomes.iter().filter_map(|it| it.as_ref().err()).collect();
    let full = Failure::System(SystemError::Full);
    assert_eq!(failures, [&full, &Failure::Broken]);
}

#[test]
fn a_look_says_what_would_come_of_each_file_and_changes_none() {
    let (place, tasks) = files("look", 3);
    place.write(&name(1), "another\n");
    let outcomes = ended(&Job::look(tasks));
    assert!(matches!(
        outcomes[..],
        [Ok(Some(_)), Err(Failure::Changed), Ok(Some(_))]
    ));
    place.write(&name(1), "one\n");
    assert!(changed(&place, 3).is_empty());
}

#[test]
fn a_stopped_job_ends_with_the_files_that_are_begun() {
    let (place, tasks) = files("stop", 4);
    let writes = Writes::holding([1]);
    let job = watched(tasks, &writes);
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| job.work());
        writes.wait_for(1);
        assert!(job.change(0).is_some());
        assert_eq!(job.percent(), 25);
        job.stop();
        assert!(!job.has_ended(), "a write is not over");
        assert!(!job.wait(Some(Instant::now())));
        assert!(job.change(1).is_none());
        writes.release(1);
        assert!(job.wait(Some(Instant::now() + LONGEST)));
        assert!(worker.join().expect("no panic"), "it tells the end");
    });
    assert_eq!(job.percent(), 100);
    assert_eq!(changed(&place, 4), [0, 1]);
    let outcomes = job.outcomes();
    assert!(matches!(
        outcomes[..],
        [Some(Ok(Some(_))), Some(Ok(Some(_))), None, None]
    ));
    // One that is stopped before any thread came is over at once.
    let (place, tasks) = files("stop-early", 2);
    let job = watched(tasks, &Arc::default());
    job.stop();
    assert!(job.has_ended() && job.wait(Some(Instant::now())));
    assert!(!job.work(), "whoever stopped it knows");
    assert!(job.outcomes().iter().all(Option::is_none));
    assert!(changed(&place, 2).is_empty());
}

#[test]
fn the_files_that_somebody_needs_come_first() {
    let (place, tasks) = files("first", 6);
    let writes = Arc::default();
    let job = watched(tasks, &writes);
    job.finish_those(|file| file == 4 || file == 2);
    assert_eq!(changed(&place, 6), [2, 4]);
    assert!(job.change(4).is_some() && job.change(0).is_none());
    assert!(job.change(6).is_none(), "there is none");
    assert_eq!(job.percent(), 33);
    assert!(!job.has_ended());
    // The others go on in their order.
    assert!(job.work());
    assert_eq!(writes.begun(), [2, 4, 0, 1, 3, 5]);
    // Nothing is left to do for whoever comes now.
    job.finish_those(|_| true);
    assert_eq!(writes.begun().len(), 6);
}

#[test]
fn whoever_needs_a_file_waits_for_no_other_one() {
    let (place, tasks) = files("others", 3);
    let writes = Writes::holding([0, 1]);
    let job = watched(tasks, &writes);
    std::thread::scope(|scope| {
        scope.spawn(|| job.work());
        scope.spawn(|| job.work());
        writes.wait_for(0);
        writes.wait_for(1);
        // Two are being written by others, and the third one is done here.
        job.finish_those(|file| file == 2);
        assert_eq!(changed(&place, 3), [2]);
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(30));
            writes.release(1);
        });
        job.finish_those(|file| file == 1);
        assert_eq!(changed(&place, 3), [1, 2]);
        assert!(!job.has_ended());
        writes.release(0);
    });
    assert!(job.has_ended());
}

/// Whatever the threads do and whoever stops the job or needs some of its
/// files, each file is written once or not at all, and the outcomes say so.
#[test]
fn random_jobs_know_what_they_did() {
    const FILES: usize = 9;
    let mut random = Random(0x9C_0021);
    let mut cut = 0;
    for round in 0..120 {
        let (place, tasks) = files("random", FILES);
        let writes = Arc::default();
        let job = watched(tasks, &writes);
        let mut stopped = false;
        let ends = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let threads = random.below(4);
            for _ in 0..threads {
                scope.spawn(|| {
                    if job.work() {
                        ends.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            let mut percent = 0;
            for _ in 0..random.below(6) {
                match random.below(5) {
                    0 => {
                        job.stop();
                        stopped = true;
                    }
                    1 => {
                        let wanted: Vec<bool> = (0..FILES).map(|_| random.below(3) == 0).collect();
                        job.finish_those(|file| wanted[file]);
                        let done = changed(&place, FILES);
                        let is_done = |file: usize| done.contains(&file) || !wanted[file];
                        assert!(stopped || (0..FILES).all(is_done), "round {round}");
                    }
                    2 => std::thread::yield_now(),
                    3 => {
                        if job.wait(Some(Instant::now())) {
                            assert!(job.has_ended());
                        }
                    }
                    _ => {
                        let file = random.below(FILES);
                        if job.change(file).is_some() {
                            assert!(changed(&place, FILES).contains(&file));
                        }
                    }
                }
                let now = job.percent();
                assert!(now >= percent, "round {round}: {now} after {percent}");
                percent = now;
            }
            if random.below(2) == 0 {
                assert!(job.wait(None));
            }
        });
        // Without a thread, and without anybody who waited, some are left.
        job.wait(None);
        assert_eq!(job.percent(), 100);
        assert!(ends.load(Ordering::Relaxed) <= 1, "round {round}");
        let done: Vec<usize> = job
            .outcomes()
            .iter()
            .enumerate()
            .filter(|(_, outcome)| outcome.is_some())
            .map(|(file, _)| file)
            .collect();
        assert_eq!(done, changed(&place, FILES), "round {round}");
        assert!(stopped || done.len() == FILES, "round {round}");
        cut += usize::from(done.len() < FILES);
        let mut begun = writes.begun();
        begun.sort_unstable();
        assert_eq!(begun, done, "round {round}");
    }
    assert!(cut > 10, "{cut} of them were cut");
}
