//! A measurement of the folder search, run by hand in a release
//! build:
//!
//! ```text
//! cargo test --release -p bracefly-core --test folder_search_measure -- --ignored --nocapture
//! ```
//!
//! It searches the folder that the variable `BRACEFLY_MEASURE` names, or
//! the project itself, for a few queries and prints how many matches there
//! are, when the first portion came and when the search ended, the best of
//! a few runs. The first run after a start of the system reads the files
//! from the disk; the later ones find them in the system's memory.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bracefly_core::folder_search::{self, Patterns, Query, Run};
use bracefly_core::regex::{Options, Regex};

/// One search: the matches, the files with matches, and the times of the
/// first portion with matches and of the end.
fn search(query: Query, threads: usize) -> (usize, usize, Duration, Duration) {
    let started = Instant::now();
    let run = Run::new(query);
    let (mut matches, mut files) = (0, 0);
    let mut first = None;
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| run.work());
        }
        loop {
            let portion = run.next();
            if !portion.files.is_empty() {
                first.get_or_insert_with(|| started.elapsed());
            }
            files += portion.files.len();
            matches += portion.files.iter().map(|file| file.count()).sum::<usize>();
            if portion.ended {
                break;
            }
        }
    });
    let end = started.elapsed();
    (matches, files, first.unwrap_or(end), end)
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_folder_search() {
    let root = std::env::var_os("BRACEFLY_MEASURE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."),
        PathBuf::from,
    );
    let queries: &[(&str, bool, &str)] = &[
        ("no_such_word_anywhere_x", true, ""),
        ("Workspace", true, ""),
        ("workspace", false, "*.rs"),
        ("fn", true, "*.rs"),
        (r"\bpub\(\w+\) fn \w+_event\b", true, ""),
        ("e", true, ""),
    ];
    for &(pattern, case, patterns) in queries {
        for threads in [folder_search::workers(), 1] {
            let runs = if threads == 1 { 1 } else { 3 };
            let mut best: Option<(usize, usize, Duration, Duration)> = None;
            for _ in 0..runs {
                let options = Options {
                    literal: !pattern.contains('\\'),
                    ignore_case: !case,
                    whole_words: false,
                };
                let query = Query {
                    root: root.clone(),
                    regex: Regex::with_options(pattern, options).expect("a pattern"),
                    patterns: Patterns::parse(patterns),
                    include_ignored: false,
                    unsaved: HashMap::new(),
                };
                let run = search(query, threads);
                if best.is_none_or(|best| run.3 < best.3) {
                    best = Some(run);
                }
            }
            let (matches, files, first, end) = best.expect("a run");
            println!(
                "{pattern:<32} {patterns:<6} {threads:>2} threads: {matches:>6} in {files:>5} files, first after {:>7.1} ms, end after {:>8.1} ms",
                first.as_secs_f64() * 1e3,
                end.as_secs_f64() * 1e3,
            );
        }
    }
}
