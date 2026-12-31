//! The search in the files of a folder, on folders of its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::{Guard, LARGEST, LIMIT, Patterns, Portion, Query, Reason, Run, Skipped, order};
use crate::Rope;
use crate::encoding::Encoding;
use crate::near::Followed;
use crate::regex::{Options, Regex};
use crate::testing::Place;

/// A folder of its own for one test.
fn place(test: &str) -> Place {
    Place::new(&format!("folder-search-{test}"))
}

pub(super) fn query(root: &Path, pattern: &str) -> Query {
    Query {
        root: root.to_path_buf(),
        followed: Followed::default(),
        regex: Regex::with_options(pattern, Options::default()).expect("a pattern"),
        patterns: Patterns::default(),
        include_ignored: false,
        unsaved: HashMap::new(),
    }
}

/// Runs the search for `query` on `threads` threads and puts its portions
/// together.
fn search(query: Query, threads: usize) -> Portion {
    let run = Run::new(query);
    let mut all = Portion::default();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| run.work());
        }
        loop {
            let mut portion = run.next();
            all.files.append(&mut portion.files);
            all.skipped.append(&mut portion.skipped);
            if portion.ended {
                all.ended = true;
                all.more = portion.more;
                break;
            }
        }
    });
    all
}

/// The files with matches, each with their count.
fn counts(portion: &Portion) -> Vec<(&str, usize)> {
    portion
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.count()))
        .collect()
}

#[test]
fn the_files_come_in_the_order_of_the_tree_whatever_the_threads_do() {
    let place = place("order");
    place.write("zeta.txt", "x");
    place.write("Alpha.txt", "x x");
    place.write("beta/z.txt", "x");
    place.write("beta/inner/a.txt", "x");
    place.write("beta/inner/none.txt", "y");
    place.write("Beta2/b.txt", "x\nx\nx");
    place.write("empty/none.txt", "");
    let expected = [
        ("beta/inner/a.txt", 1),
        ("beta/z.txt", 1),
        ("Beta2/b.txt", 3),
        ("Alpha.txt", 2),
        ("zeta.txt", 1),
    ];
    for threads in [1, 2, 7] {
        for _ in 0..20 {
            let found = search(query(&place.0, "x"), threads);
            assert_eq!(counts(&found), expected, "{threads} threads");
            assert!(found.ended && !found.more && found.skipped.is_empty());
        }
    }
    // Two paths alone tell it as well.
    for (index, (path, _)) in expected.iter().enumerate() {
        for (other, (right, _)) in expected.iter().enumerate() {
            assert_eq!(order(path, right), index.cmp(&other), "{path} {right}");
        }
    }
    assert!(order("a/b", "a/B").is_gt() && order("a/b", "A/c").is_gt());
}

#[test]
fn many_folders_are_searched_the_same_on_one_thread_and_on_many() {
    let place = place("many");
    for outer in 0..12 {
        for inner in 0..12 {
            for file in 0..3 {
                let text = "needle\n".repeat((outer + inner + file) % 4);
                place.write(&format!("f{outer}/g{inner}/h/{file}.txt"), text);
            }
        }
    }
    let one = search(query(&place.0, "needle"), 1);
    assert_eq!(one.files.len(), 12 * 12 * 3 * 3 / 4);
    for _ in 0..10 {
        assert_eq!(search(query(&place.0, "needle"), 8), one);
    }
}

#[test]
fn ignored_files_links_and_files_that_are_not_text_are_left_out() {
    let place = place("skips");
    place.write(".gitignore", "*.log\nout/\n");
    place.write("a.txt", "needle");
    place.write(".hidden/b.txt", "needle");
    place.write("a.log", "needle");
    place.write("out/c.txt", "needle");
    place.write("node_modules/m/index.js", "needle");
    place.write(".git/HEAD", "needle");
    // The rules hold further down too, where others join them.
    place.write("src/.gitignore", "d.txt\n");
    place.write("src/d.txt", "needle");
    place.write("src/deep/d.txt", "needle");
    place.write("src/deep/e.log", "needle");
    place.write("src/deep/e.txt", "needle");
    place.link("src/link", &place);
    place.write("program.exe", b"MZ\x90\x00 needle");
    // A program whose first zero comes late, and one whose first part does
    // not show what it is.
    place.write(
        "late.bin",
        [b"\x90 needle ".repeat(9_000), vec![0]].concat(),
    );
    // Valid UTF-8 with a zero byte is text.
    place.write("zero.txt", b"needle\x00");
    place.write("mark.txt", b"\xEF\xBB\xBFneedle");
    let found = search(query(&place.0, "needle"), 3);
    assert_eq!(
        counts(&found),
        [
            (".hidden/b.txt", 1),
            ("src/deep/e.txt", 1),
            ("a.txt", 1),
            ("mark.txt", 1),
            ("zero.txt", 1),
        ]
    );
    assert!(found.skipped.is_empty(), "{:?}", found.skipped);
    // The places in a file with a byte order mark are those of its text.
    let whole = 0..6;
    assert_eq!(found.files[3].lines[0].matches, [whole]);
    // On request the ignored files are searched too.
    let all = search(
        Query {
            include_ignored: true,
            ..query(&place.0, "needle")
        },
        3,
    );
    assert_eq!(
        counts(&all)
            .iter()
            .map(|(path, _)| *path)
            .collect::<Vec<_>>(),
        [
            ".hidden/b.txt",
            "node_modules/m/index.js",
            "out/c.txt",
            "src/deep/d.txt",
            "src/deep/e.log",
            "src/deep/e.txt",
            "src/d.txt",
            "a.log",
            "a.txt",
            "mark.txt",
            "zero.txt",
        ]
    );
}

#[test]
fn files_that_cannot_be_searched_come_back_by_name() {
    let place = place("skipped");
    let largest = usize::try_from(LARGEST).expect("a size");
    let mut text = b"needle\n".repeat(largest / 7 + 1);
    text.truncate(largest);
    place.write("largest.txt", &text);
    text.push(b'\n');
    place.write("larger.txt", &text);
    // One that is not text needs no name, however large it is.
    text[..2].copy_from_slice(b"\x90\x00");
    place.write("large.bin", &text);
    let found = search(query(&place.0, "needle"), 2);
    let skipped: Vec<(&str, Reason)> = found
        .skipped
        .iter()
        .map(|skipped| (skipped.path.as_str(), skipped.reason))
        .collect();
    // The file at the limit alone reaches the limit of the matches, so the
    // names after it do not come.
    assert_eq!(skipped, [("larger.txt", Reason::TooLarge)]);
    assert_eq!(counts(&found), [("largest.txt", LIMIT)]);
    assert!(found.more);
    let found = search(query(&place.0, "nothing"), 2);
    let skipped: Vec<(&str, Reason)> = found
        .skipped
        .iter()
        .map(|skipped| (skipped.path.as_str(), skipped.reason))
        .collect();
    assert_eq!(skipped, [("larger.txt", Reason::TooLarge)]);
}

/// A file that OneDrive keeps online only would be loaded by reading it. The
/// mark of an offline file is the one of such a file that anybody may set.
#[cfg(windows)]
#[test]
fn files_that_are_online_only_are_left_out_and_named() {
    let place = place("online");
    for name in ["here.txt", "there.txt", "sub/there.txt", "sub/there.md"] {
        place.write(name, "needle");
    }
    let mark = |sign: &str| {
        for name in ["there.txt", "sub/there.txt", "sub/there.md"] {
            let mut attrib = std::process::Command::new("attrib");
            let path = place.join(name).to_string_lossy().replace('/', "\\");
            let done = attrib.arg(format!("{sign}O")).arg(path).output();
            assert!(done.is_ok_and(|done| done.status.success() && done.stdout.is_empty()));
        }
    };
    mark("+");
    let found = search(query(&place.0, "needle"), 2);
    assert_eq!(counts(&found), [("here.txt", 1)]);
    let skipped = |path: &str| Skipped {
        path: path.to_owned(),
        reason: Reason::Online,
    };
    let all = ["sub/there.md", "sub/there.txt", "there.txt"].map(skipped);
    assert_eq!(found.skipped, all);
    // Those that the patterns leave out are not wanted anyway.
    let texts = Query {
        patterns: Patterns::parse("*.txt"),
        ..query(&place.0, "needle")
    };
    assert_eq!(search(texts, 2).skipped, all[1..]);
    mark("-");
    assert_eq!(counts(&search(query(&place.0, "needle"), 2)).len(), 4);
}

#[test]
fn files_in_every_encoding_are_searched() {
    let place = place("encodings");
    let text = "Gr\u{F6}sse\r\nkeine Gr\u{F6}sse";
    for encoding in Encoding::ALL {
        let bytes = encoding
            .encode([text], text.len())
            .expect("no other characters");
        place.write(&format!("{encoding:?}.txt"), &bytes);
    }
    // What is not text has no matches and no name, whatever it holds.
    place.write("zero.bin", b"Gr\xF6sse\x00");
    let found = search(query(&place.0, "\u{F6}sse"), 2);
    let expected = [
        ("Iso8859_1.txt", 2),
        ("Utf16Be.txt", 2),
        ("Utf16Le.txt", 2),
        ("Utf8.txt", 2),
        ("Utf8WithBom.txt", 2),
        ("Windows1252.txt", 2),
    ];
    assert_eq!(counts(&found), expected);
    assert!(found.skipped.is_empty() && !found.more);
}

#[test]
fn a_folder_that_cannot_be_read_comes_back_by_name() {
    let place = place("unreadable");
    place.write("a.txt", "x");
    // What is no folder cannot be read as one.
    let found = search(query(&place.0.join("a.txt"), "x"), 2);
    let skipped = Skipped {
        path: "./".to_owned(),
        reason: Reason::Unreadable,
    };
    assert_eq!(found.skipped, [skipped]);
    assert!(found.ended && found.files.is_empty());
}

/// Windows lets a name hold half a surrogate pair, which is not Unicode.
#[cfg(windows)]
#[test]
fn names_that_are_not_unicode_come_back_as_they_can_be_shown() {
    use std::os::windows::ffi::OsStringExt;
    let place = place("surrogates");
    let name = std::ffi::OsString::from_wide(&[0x61, 0xD800]);
    std::fs::write(place.0.join(&name), "x").expect("writable");
    std::fs::create_dir(place.0.join("inner")).expect("writable");
    std::fs::create_dir(place.0.join("inner").join(&name)).expect("writable");
    let found = search(query(&place.0, "x"), 2);
    let skipped: Vec<(&str, Reason)> = found
        .skipped
        .iter()
        .map(|skipped| (skipped.path.as_str(), skipped.reason))
        .collect();
    assert_eq!(
        skipped,
        [
            ("inner/a\u{FFFD}/", Reason::Unreadable),
            ("a\u{FFFD}", Reason::Unreadable),
        ]
    );
}

/// Reading a pipe waits for someone who writes into it.
#[cfg(unix)]
#[test]
fn a_pipe_is_not_read() {
    let place = place("pipe");
    place.write("a.txt", "x");
    let made = std::process::Command::new("mkfifo")
        .arg(place.0.join("pipe"))
        .status();
    assert!(made.expect("mkfifo runs").success());
    let found = search(query(&place.0, "x"), 2);
    assert_eq!(counts(&found), [("a.txt", 1)]);
    assert!(found.skipped.is_empty());
}

#[test]
fn the_search_stops_at_the_same_matches_every_time() {
    let place = place("limit");
    for folder in 0..6 {
        for file in 0..10 {
            place.write(&format!("{folder}/{file}.txt"), "x x\n".repeat(100));
        }
    }
    // 60 files of 200 matches; the limit lies at the end of the fiftieth.
    let first = search(query(&place.0, "x"), 1);
    assert!(first.more);
    assert_eq!(first.files.len(), 50);
    assert_eq!(
        first.files.iter().map(|file| file.count()).sum::<usize>(),
        LIMIT
    );
    for _ in 0..10 {
        assert_eq!(search(query(&place.0, "x"), 6), first);
    }
    // Exactly as many matches as the limit are not too many.
    for file in 0..10 {
        std::fs::remove_file(place.0.join(format!("5/{file}.txt"))).expect("removable");
    }
    let whole = search(query(&place.0, "x"), 6);
    assert!(!whole.more);
    assert_eq!(whole.files, first.files);
    // Inside a file the limit cuts between two matches of a line.
    place.write("0/0.txt", "x\n");
    place.write("5/0.txt", "x x\n".repeat(200));
    let cut = search(query(&place.0, "x"), 6);
    assert!(cut.more);
    assert_eq!(search(query(&place.0, "x"), 1), cut);
    let last = cut.files.last().expect("a file");
    assert_eq!((last.path.as_str(), last.count()), ("5/0.txt", 199));
    let line = last.lines.last().expect("a line");
    assert_eq!((line.matches.len(), line.marked().len()), (1, 1));
}

#[test]
fn the_unsaved_text_of_a_tab_is_searched_instead_of_its_file() {
    let place = place("unsaved");
    place.write("src/Open.rs", "on disk");
    place.write("src/other.rs", "on disk");
    let unsaved = |text: &str| HashMap::from([("src/open.rs".to_owned(), Rope::from(text))]);
    let found = search(
        Query {
            unsaved: unsaved("in the tab"),
            ..query(&place.0, "disk|tab")
        },
        2,
    );
    assert_eq!(counts(&found), [("src/Open.rs", 1), ("src/other.rs", 1)]);
    assert_eq!(found.files[0].lines[0].shown, "in the tab");
}

#[test]
fn patterns_choose_files_and_folders_to_start_in() {
    let place = place("patterns");
    place.write(".gitignore", "target\n*.log\ngen/\n");
    for file in [
        "a.rs",
        "a.toml",
        "src/b.rs",
        "src/b.log",
        "src/b.test.rs",
        "src/deep/c.rs",
        "src/gen/h.rs",
        "src/gen/h.log",
        "src-old/i.rs",
        "target/debug/d.rs",
        "node_modules/e/f.rs",
    ] {
        place.write(file, "x");
    }
    let with = |field: &str| {
        let found = search(
            Query {
                patterns: Patterns::parse(field),
                ..query(&place.0, "x")
            },
            2,
        );
        counts(&found)
            .iter()
            .map(|(path, _)| (*path).to_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        with("*.rs, !*.test.rs, !src-old"),
        "src/deep/c.rs src/b.rs a.rs"
    );
    // The rules of the folders above hold in a folder that is named.
    let src = "src/deep/c.rs src/b.rs src/b.test.rs";
    assert_eq!(with("/src/"), src);
    // The folders come in the order of the tree, and one inside another
    // once, unless the search through that one skips it.
    assert_eq!(
        with("/src-old/, /src/deep/, /src/"),
        format!("{src} src-old/i.rs")
    );
    assert_eq!(
        with("/src/gen/, /src/"),
        format!("{src} src/gen/h.log src/gen/h.rs")
    );
    assert_eq!(with("/src/deep/, *.toml"), "");
    // A folder that the search leaves out by itself is searched when it is
    // named by its path, and so is one inside it.
    assert_eq!(with("/target/"), "target/debug/d.rs");
    assert_eq!(
        with("/node_modules/e/, /src/deep/"),
        "node_modules/e/f.rs src/deep/c.rs"
    );
    assert_eq!(with("/src/, !src"), "");
    assert_eq!(with("/src/deep/, !src"), "");
    assert_eq!(with("/missing/"), "");
    // No path leads out of the window's folder.
    let outside = Place::new("folder-search-outside");
    outside.write("g.rs", "x");
    let name = outside.file_name().expect("a name").to_string_lossy();
    let whole = outside.to_string_lossy();
    assert_eq!(with(&format!("/../{name}/")), "");
    assert_eq!(with(&format!("/src/../../{name}/")), "");
    assert_eq!(with(&format!("{whole}/")), "");
    // A link is followed when it is named, as when it is chosen in the tree.
    place.link("link", &outside);
    assert_eq!(with("/link/"), "link/g.rs");
    place.link("src/out", &outside);
    assert_eq!(with("/src/"), src);
    assert_eq!(with("/src/, /src/out/"), format!("{src} src/out/g.rs"));
    assert_eq!(with("*.rs, !src"), "src-old/i.rs a.rs");
}

#[test]
fn a_stopped_search_ends_for_its_workers_and_its_reader() {
    let place = place("stop");
    for file in 0..50 {
        place.write(&format!("{file}.txt"), "x");
    }
    let run = Run::new(query(&place.0, "x"));
    run.stop();
    run.work();
    assert_eq!(run.lock().passed, 0);
    let portion = run.next();
    assert!(portion.ended && portion.files.is_empty());
    // Stopped while a thread waits for results, which it does without an end
    // once the first portion came back empty.
    let run = Run::new(query(&place.0, "nothing"));
    assert!(!run.next().ended);
    let waiting = Arc::clone(&run);
    let reader = std::thread::spawn(move || waiting.next());
    std::thread::sleep(std::time::Duration::from_millis(20));
    run.stop();
    assert!(reader.join().expect("the reader returns").ended);
}

#[test]
fn a_worker_that_fails_ends_the_search() {
    let place = place("fails");
    place.write("a.txt", "x");
    let run = Run::new(query(&place.0, "x"));
    let failing = Arc::clone(&run);
    let worker = std::thread::spawn(move || {
        let _guard = Guard(&failing);
        panic!("a worker of this test fails on purpose");
    });
    assert!(worker.join().is_err());
    assert!(run.next().ended);
}

#[test]
fn a_search_that_ended_keeps_no_folders() {
    let place = place("ended");
    for folder in 0..20 {
        place.write(&format!("{folder}/inner/a.txt"), "x");
    }
    let run = Run::new(query(&place.0, "x"));
    run.work();
    assert!(!run.lock().unread.is_empty());
    while !run.next().ended {}
    let state = run.lock();
    assert!(state.walk.is_empty() && state.unread.is_empty());
}

#[test]
fn a_folder_that_is_gone_has_no_results() {
    let place = place("gone");
    let missing = place.0.join("missing");
    let found = search(query(&missing, "x"), 2);
    assert_eq!(
        found,
        Portion {
            ended: true,
            ..Portion::default()
        }
    );
}

/// The first thing that arrives can be a file that is skipped, which comes
/// without a job. Whoever waits for results hears of it then, and not only at
/// the end.
#[cfg(windows)]
#[test]
fn a_file_that_is_skipped_wakes_whoever_waits() {
    use super::{Job, Next};
    let place = place("wakes");
    place.write("a.txt", "needle");
    place.write("b.txt", "nothing");
    let path = place.join("a.txt").to_string_lossy().replace('/', "\\");
    let mark = |sign: &str| {
        let mut attrib = std::process::Command::new("attrib");
        let done = attrib.arg(format!("{sign}O")).arg(&path).output();
        assert!(done.is_ok_and(|done| done.status.success()));
    };
    mark("+");
    let run = Run::new(query(&place.0, "needle"));
    // The first portion is empty, and the wait for the second has no end.
    assert!(!run.next().ended);
    let (tell, told) = std::sync::mpsc::channel();
    let (begin, begun) = std::sync::mpsc::channel();
    let waiting = Arc::clone(&run);
    let reader = std::thread::spawn(move || {
        begin.send(()).expect("somebody listens");
        let _ = tell.send(waiting.next());
    });
    // It waits a moment after it said that it begins.
    begun.recv().expect("the reader");
    std::thread::sleep(std::time::Duration::from_millis(100));
    let next = run.next_step(&mut run.lock());
    let Next::Job(Job::Read(folder)) = next else {
        panic!("the folder is read first");
    };
    let items = run.read_folder(&folder);
    assert!(folder.items.set(items).is_ok());
    // The worker is with the second file from now on.
    let next = run.next_step(&mut run.lock());
    assert!(matches!(next, Next::Job(Job::Search { .. })));
    let portion = told
        .recv_timeout(crate::testing::LONGEST)
        .expect("a portion");
    assert_eq!(portion.skipped.len(), 1);
    assert!(!portion.ended);
    run.stop();
    reader.join().expect("the reader returns");
    mark("-");
}

/// Windows signs in at another computer as soon as somebody asks for a file there, and a
/// folder that the patterns name can be a link to one. This one leads back to the test.
#[test]
#[cfg(windows)]
fn a_named_folder_that_leads_to_another_computer_is_not_searched() {
    use crate::near::{far_end, word_for};
    let place = place("far");
    place.write("work/sub/a.txt", "one\n");
    place.write("home/deep/b.txt", "one\n");
    if !place.link_away("work/away", "home") {
        return;
    }
    std::os::windows::fs::symlink_dir("away\\deep", place.join("work/over")).expect("a link");
    let work = place.join("work");
    let found = |patterns: &str, followed: &Followed| {
        let named = Query {
            patterns: Patterns::parse(patterns),
            followed: followed.clone(),
            ..query(&work, "one")
        };
        let found = search(named, 2);
        let found = found.files.iter().map(|file| file.path.clone());
        found.collect::<Vec<_>>()
    };
    let nothing = Followed::default();
    assert_eq!(found("sub/", &nothing), ["sub/a.txt"]);
    for named in ["away/", "away/deep/", "over/", "sub/, away/deep/"] {
        let found = found(named, &nothing);
        assert!(
            found.iter().all(|path| path == "sub/a.txt"),
            "{named}: {found:?}"
        );
    }
    // The user has agreed to one of the links.
    let link = work.join("away");
    let end = far_end(&link).expect("a link to another computer");
    let agreed = Followed::default();
    agreed.learn(&[word_for(&link, &end)]);
    assert_eq!(found("away/deep/", &agreed), ["away/deep/b.txt"]);
    assert_eq!(found("over/", &agreed), [""; 0]);
}
