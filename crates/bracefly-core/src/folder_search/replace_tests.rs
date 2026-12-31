//! Replacing in the files of a folder, on folders of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{Failure, Order, Outcome, Step, Task, TextChange, Way};
use crate::chronicle::Chronicle;
use crate::encoding::{Encoding, Lacking};
use crate::file::{LineEnding, RenameReplace, ReplaceFile, WriteOut};
use crate::folder_search::job::Job;
use crate::folder_search::tests::query;
use crate::folder_search::{FileMatches, LIMIT, Query, Run, matches};
use crate::near::Followed;
use crate::regex::{Options, Regex};
use crate::save::Writer;
use crate::testing::{Place, Random};
use crate::ui::Language;

/// A search that ended, with the files it lists.
pub(in crate::folder_search) struct Searched {
    run: Arc<Run>,
    files: Vec<Arc<FileMatches>>,
}

pub(in crate::folder_search) fn searched(query: Query) -> Searched {
    let run = Run::new(query);
    run.work();
    let portion = run.next();
    assert!(portion.ended);
    Searched {
        run,
        files: portion.files,
    }
}

fn place(test: &str, files: &[(&str, &str)]) -> Place {
    let place = Place::new(&format!("folder-replace-{test}"));
    for (path, text) in files {
        place.write(path, text);
    }
    place
}

/// Does `tasks` as write `number` with `replace`.
fn write(
    number: u64,
    tasks: Vec<Task>,
    replace: impl ReplaceFile + Send + Sync + 'static,
) -> Vec<Outcome> {
    ended(&Job::write(
        Writer::new(Arc::new(replace)),
        number,
        Chronicle::default(),
        tasks,
    ))
}

/// What came of each file of `job`, which this thread ends.
pub(in crate::folder_search) fn ended(job: &Job) -> Vec<Outcome> {
    assert!(job.wait(None), "it works along to the end");
    let outcomes = job.outcomes().into_iter();
    outcomes
        .map(|outcome| outcome.expect("every file"))
        .collect()
}

/// The files of `tasks` that a look finds in the way, by index.
fn in_the_way(tasks: Vec<Task>) -> Vec<(usize, Failure)> {
    let outcomes = ended(&Job::look(tasks)).into_iter().enumerate();
    outcomes
        .filter_map(|(index, outcome)| Some((index, outcome.err()?)))
        .collect()
}

impl Searched {
    /// The tasks that replace every listed match by `text`, with groups, but
    /// those on the line `line` of a file for each `(path, line)` of
    /// `excluded`.
    pub(in crate::folder_search) fn tasks(
        &self,
        text: &str,
        excluded: &[(&str, usize)],
    ) -> Vec<Task> {
        let order = Order::new(Arc::clone(&self.run), text, true, false).expect("valid");
        let order = Arc::new(order);
        let root = &self.run.query().root;
        let tasks = self.files.iter().map(|file| Task {
            path: root.join(&file.path),
            followed: Followed::default(),
            step: Step::Replace {
                order: Arc::clone(&order),
                listed: Arc::clone(file),
                excluded: excluded
                    .iter()
                    .filter(|(path, _)| *path == file.path)
                    .map(|(_, line)| *line)
                    .collect(),
                from: 0,
            },
        });
        tasks.collect()
    }

    /// Replaces every listed match by `text`.
    fn replace(&self, text: &str) -> Vec<Outcome> {
        write(1, self.tasks(text, &[]), RenameReplace)
    }
}

/// The tasks that lead the files of `searched` `way` along `changes`.
fn put(searched: &Searched, changes: &[Arc<TextChange>], way: Way) -> Vec<Task> {
    let tasks = searched
        .files
        .iter()
        .zip(changes)
        .map(|(file, change)| Task {
            path: searched.run.query().root.join(&file.path),
            followed: Followed::default(),
            step: Step::Put(Arc::clone(change), way),
        });
    tasks.collect()
}

fn read(place: &Place, path: &str) -> String {
    String::from_utf8(std::fs::read(place.join(path)).expect("a file")).expect("UTF-8")
}

fn changes(outcomes: Vec<Outcome>) -> Vec<Arc<TextChange>> {
    outcomes
        .into_iter()
        .map(|outcome| outcome.expect("no failure").expect("a change"))
        .collect()
}

#[test]
fn the_files_keep_their_marks_their_line_endings_and_everything_else() {
    let place = place(
        "bytes",
        &[
            ("lf.txt", "one two\nthree one\n"),
            ("crlf.txt", "one\r\ntwo one\r\n"),
            ("mark.txt", "\u{FEFF}one\n\u{E4}one"),
            ("mixed.txt", "one\r\none\none\n"),
            ("other.txt", "two\n"),
        ],
    );
    let found = searched(query(&place, "one"));
    let outcomes = found.replace("1\n2");
    assert_eq!(outcomes.len(), 4);
    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, Ok(Some(_))))
    );
    // A line break in the replacement gets the ending of the file.
    assert_eq!(read(&place, "lf.txt"), "1\n2 two\nthree 1\n2\n");
    assert_eq!(read(&place, "crlf.txt"), "1\r\n2\r\ntwo 1\r\n2\r\n");
    assert_eq!(read(&place, "mark.txt"), "\u{FEFF}1\n2\n\u{E4}1\n2");
    assert_eq!(read(&place, "mixed.txt"), "1\n2\r\n1\n2\n1\n2\n");
    assert_eq!(read(&place, "other.txt"), "two\n");
    // Nothing else is left in the folder.
    assert_eq!(std::fs::read_dir(&*place).expect("the folder").count(), 5);
}

#[test]
fn groups_and_the_case_of_the_match_go_into_the_files() {
    let place = place(
        "groups",
        &[("a.txt", "a=1\nb=2\n"), ("b.txt", "One one ONE\n")],
    );
    let found = searched(query(&place, r"(\w+)=(\w+)"));
    found.replace("$2=$1");
    assert_eq!(read(&place, "a.txt"), "1=a\n2=b\n");
    let ignoring = Options {
        ignore_case: true,
        ..Options::default()
    };
    let found = searched(Query {
        regex: Regex::with_options("one", ignoring).expect("a pattern"),
        ..query(&place, "one")
    });
    let order = Order::new(Arc::clone(&found.run), "two", false, true).expect("valid");
    let step = Step::Replace {
        order: Arc::new(order),
        listed: Arc::clone(&found.files[0]),
        excluded: Vec::new(),
        from: 0,
    };
    let task = Task {
        path: place.join("b.txt"),
        step,
        followed: Followed::default(),
    };
    write(1, vec![task], RenameReplace);
    assert_eq!(read(&place, "b.txt"), "Two two TWO\n");
    // What is wrong with a replacement is told before any file is touched.
    assert!(Order::new(Arc::clone(&found.run), "$1", true, false).is_err());
    assert!(Order::new(found.run, "$1", false, false).is_ok());
}

#[test]
fn excluded_lines_and_matches_beyond_the_listed_ones_stay() {
    let many = "x\n".repeat(LIMIT + 5);
    let place = place("excluded", &[("a.txt", "x x\ny\nx\nx\n"), ("b.txt", &many)]);
    let found = searched(query(&place, "x"));
    // The list ends at the limit, in the second file.
    let listed: Vec<usize> = found.files.iter().map(|file| file.count()).collect();
    assert_eq!(listed, [4, LIMIT - 4]);
    let tasks = found.tasks("z", &[("a.txt", 1), ("b.txt", 0)]);
    let places: Vec<usize> = tasks.iter().map(|task| task.step.places()).collect();
    assert_eq!(places, [3, LIMIT - 5]);
    assert!(write(1, tasks, RenameReplace).iter().all(Result::is_ok));
    assert_eq!(read(&place, "a.txt"), "z z\ny\nx\nz\n");
    let expected = format!("x\n{}{}", "z\n".repeat(LIMIT - 5), "x\n".repeat(9));
    assert!(read(&place, "b.txt") == expected);
}

#[test]
fn a_step_can_begin_in_a_line_and_tells_where_the_next_match_is() {
    // Two matches on the first line, one on each of the others.
    let text = "one one\ntwo\none\none\n";
    let run = Run::new(query(Path::new("nowhere"), "one"));
    let listed = Arc::new(FileMatches {
        path: String::new(),
        lines: run.lines_of(text),
    });
    let order = Arc::new(Order::new(run, "1+1", false, false).expect("a text"));
    for (excluded, from, changed, next) in [
        (vec![], 0, "1+1 1+1\ntwo\n1+1\n1+1\n", None),
        (vec![1, 2], 0, "1+1 1+1\ntwo\none\none\n", Some(12)),
        // The match before stays and is not the next one.
        (vec![1, 2], 4, "one 1+1\ntwo\none\none\n", Some(12)),
        (vec![0, 2], 0, "one one\ntwo\n1+1\none\n", Some(16)),
        (vec![0, 1], 0, "one one\ntwo\none\n1+1\n", None),
    ] {
        let step = Step::Replace {
            order: Arc::clone(&order),
            listed: Arc::clone(&listed),
            excluded,
            from,
        };
        let change = step.plan(text, Encoding::Utf8, LineEnding::Lf, &mut None);
        let change = change.expect("no failure").expect("a change");
        assert_eq!(step.places(), change.places(Way::Forth).len());
        let mut made = String::new();
        change.places(Way::Forth).apply(text, &mut made);
        assert_eq!(made, changed);
        assert_eq!(change.next(), next, "{changed:?}");
        assert!(next.is_none_or(|at| made[at..].starts_with("one")));
    }
}

#[test]
fn a_file_that_changed_since_the_search_stays_as_it_is() {
    let files = [
        "above", "added", "fewer", "folder", "gone", "later", "same", "zeros",
    ];
    let files = files.map(|name| (format!("{name}.txt"), "one\nand one\n"));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    let place = place("changed", &files);
    let found = searched(query(&place, "one"));
    place.write("above.txt", "\none\nand one\n");
    place.write("added.txt", "one one\nand one\n");
    place.write("fewer.txt", "one\nand 1\n");
    std::fs::remove_file(place.join("folder.txt")).expect("removed");
    std::fs::create_dir(place.join("folder.txt")).expect("a folder");
    std::fs::remove_file(place.join("gone.txt")).expect("removed");
    // What comes after the last listed match does not matter to them.
    place.write("later.txt", "one\nand one\nnew one\n");
    // One that is not text any more has no matches.
    place.write("zeros.txt", b"one\nand one\n\xFF\x00");
    let outcomes = found.replace("1");
    let failures: Vec<Option<&Failure>> = outcomes
        .iter()
        .map(|outcome| outcome.as_ref().err())
        .collect();
    let changed = Some(&Failure::Changed);
    assert_eq!(
        failures,
        [
            changed,
            changed,
            changed,
            changed,
            Some(&Failure::Gone),
            None,
            None,
            changed
        ]
    );
    assert_eq!(read(&place, "above.txt"), "\none\nand one\n");
    assert_eq!(read(&place, "added.txt"), "one one\nand one\n");
    assert_eq!(read(&place, "fewer.txt"), "one\nand 1\n");
    assert_eq!(read(&place, "later.txt"), "1\nand 1\nnew one\n");
    assert_eq!(read(&place, "same.txt"), "1\nand 1\n");
    assert!(!place.join("gone.txt").exists());
    assert_eq!(
        Failure::Gone.message(Language::German),
        "nicht mehr vorhanden"
    );
}

#[test]
fn a_file_written_while_its_new_content_is_made_stays_as_it_is() {
    let place = place("meanwhile", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    let tasks = found.tasks("two", &[]);
    let [first, second] = &tasks[..] else {
        panic!("two files");
    };
    let prepare = |task: &Task| task.prepare(&mut None).expect("fits").expect("a change");
    let (prepared, untouched) = (prepare(first), prepare(second));
    place.write("a.txt", "one, and more from another program\n");
    let outcome = first.write(prepared, &RenameReplace);
    assert_eq!(outcome.expect_err("written meanwhile"), Failure::Changed);
    assert_eq!(
        read(&place, "a.txt"),
        "one, and more from another program\n"
    );
    second.write(untouched, &RenameReplace).expect("written");
    assert_eq!(read(&place, "b.txt"), "two\n");
}

/// Until the new content is on the disk another program can write the file as well.
#[test]
fn a_file_written_at_the_last_moment_stays_as_it_is() {
    struct Late(PathBuf);
    impl ReplaceFile for Late {
        fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
            if path == self.0 {
                std::fs::write(path, "one of another program\n")?;
            }
            RenameReplace.replace_file(path, contents)
        }
    }
    let place = place("at-last", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    let outcomes = write(1, found.tasks("two", &[]), Late(place.join("a.txt")));
    let failed: Vec<Option<&Failure>> = outcomes.iter().map(|own| own.as_ref().err()).collect();
    assert_eq!(failed, [Some(&Failure::Changed), None]);
    assert_eq!(read(&place, "a.txt"), "one of another program\n");
    assert_eq!(read(&place, "b.txt"), "two\n");
}

#[test]
fn a_read_only_file_is_left_and_named() {
    let place = place("read-only", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    let path = place.join("a.txt");
    let usual = std::fs::metadata(&path).expect("a file").permissions();
    let mut locked = usual.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).expect("locked");
    let ahead = in_the_way(found.tasks("1", &[]));
    assert_eq!(ahead, [(0, Failure::ReadOnly)]);
    let outcomes = found.replace("1");
    std::fs::set_permissions(&path, usual).expect("unlocked");
    assert!(matches!(
        outcomes[..],
        [Err(Failure::ReadOnly), Ok(Some(_))]
    ));
    assert_eq!(read(&place, "a.txt"), "one\n");
    assert_eq!(read(&place, "b.txt"), "1\n");
}

/// The reason of the system is told as it is.
#[cfg(windows)]
#[test]
fn a_file_that_another_program_uses_alone_is_left_and_named() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = place("in-use", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    let mut options = std::fs::OpenOptions::new();
    let user = options.read(true).share_mode(0).open(place.join("a.txt"));
    let outcomes = found.replace("1");
    drop(user.expect("nobody else uses it"));
    let in_use = Failure::System(crate::system_error::SystemError::InUse);
    assert!(matches!(&outcomes[..], [Err(told), Ok(Some(_))] if *told == in_use));
    assert_eq!(read(&place, "a.txt"), "one\n");
    assert_eq!(read(&place, "b.txt"), "1\n");
}

#[test]
fn a_change_is_taken_back_and_brought_back() {
    let before = [
        ("a.txt", "\u{FEFF}one\r\ntwo one\r\n"),
        ("b.txt", "no\none"),
    ];
    let after = [
        ("a.txt", "\u{FEFF}<one>\r\ntwo <one>\r\n"),
        ("b.txt", "no\n<one>"),
    ];
    let place = place("back", &before);
    let found = searched(query(&place, "one"));
    let made = changes(found.replace("<$0>"));
    let assert_texts = |texts: &[(&str, &str)]| {
        for (path, text) in texts {
            assert_eq!(read(&place, path), *text);
        }
    };
    assert_texts(&after);
    let step = |number: u64, way: Way| write(number, put(&found, &made, way), RenameReplace);
    assert!(in_the_way(put(&found, &made, Way::Back)).is_empty());
    assert_eq!(changes(step(2, Way::Back)).len(), 2);
    assert_texts(&before);
    // Once more there is nothing to do.
    let again = step(3, Way::Back);
    assert!(again.iter().all(|outcome| matches!(outcome, Ok(None))));
    assert_texts(&before);
    assert_eq!(changes(step(4, Way::Forth)).len(), 2);
    assert_texts(&after);
    // A file with another text stays, and is told beforehand.
    place.write("b.txt", "no\n<one>\n");
    let ahead = in_the_way(put(&found, &made, Way::Back));
    assert_eq!(ahead, [(1, Failure::Changed)]);
    assert!(matches!(
        step(5, Way::Back)[..],
        [Ok(Some(_)), Err(Failure::Changed)]
    ));
    assert_eq!(read(&place, "a.txt"), before[0].1);
    assert_eq!(read(&place, "b.txt"), "no\n<one>\n");
}

#[test]
fn a_file_stays_in_its_encoding_and_comes_back_byte_for_byte() {
    let place = Place::new("folder-replace-encodings");
    // The only character beyond ASCII is replaced away, so that a file with
    // one byte for each character no longer shows its encoding.
    let bytes = |encoding: Encoding, text: &str| {
        let bytes = encoding.encode([text], text.len());
        bytes.expect("the characters")
    };
    let encodings = Encoding::ALL
        .into_iter()
        .filter(|encoding| *encoding != Encoding::Iso8859_1);
    let files: Vec<(String, Encoding)> = encodings
        .enumerate()
        .map(|(index, encoding)| (format!("{index}.txt"), encoding))
        .collect();
    assert_eq!(files.len(), 5);
    let assert_texts = |text: &str| {
        for (path, encoding) in &files {
            let now = std::fs::read(place.join(path)).expect("a file");
            assert_eq!(now, bytes(*encoding, text), "{encoding:?}");
        }
    };
    let (before, after) = ("Gr\u{FC}n\r\nrot\r\n", "Gruen\r\nrot\r\n");
    for (path, encoding) in &files {
        place.write(path, bytes(*encoding, before));
    }
    let found = searched(query(&place, "\u{FC}"));
    assert_eq!(found.files.len(), 5);
    let made = changes(found.replace("ue"));
    assert_texts(after);
    let step = |number: u64, way: Way| write(number, put(&found, &made, way), RenameReplace);
    assert_eq!(changes(step(2, Way::Back)).len(), 5);
    assert_texts(before);
    assert_eq!(changes(step(3, Way::Forth)).len(), 5);
    assert_texts(after);
}

#[test]
fn a_file_whose_encoding_lacks_a_character_is_left_and_the_character_named() {
    let place = Place::new("folder-replace-lacking");
    let old = b"gr\xFCn\none\n";
    place.write("a.txt", old);
    place.write("b.txt", "one\n");
    let found = searched(query(&place, "one"));
    let lacking = Failure::Lacking(Lacking {
        encoding: Encoding::Windows1252,
        character: '\u{2192}',
        line: 2,
    });
    let ahead = in_the_way(found.tasks("\u{2192}", &[]));
    assert_eq!(ahead, [(0, lacking.clone())]);
    let outcomes = found.replace("\u{2192}");
    assert_eq!(outcomes[0].as_ref().err(), Some(&lacking));
    assert!(matches!(outcomes[1], Ok(Some(_))));
    assert_eq!(std::fs::read(place.join("a.txt")).expect("a file"), old);
    assert_eq!(read(&place, "b.txt"), "\u{2192}\n");
    assert_eq!(
        lacking.message(Language::English),
        "Windows-1252 cannot represent the character \u{201C}→\u{201D} (line 2)"
    );
}

#[test]
fn a_file_that_would_lose_bytes_is_left() {
    let place = Place::new("folder-replace-lossy");
    // UTF-16 with half a surrogate pair at the end.
    let old = b"\xFF\xFEo\0n\0e\0\x3D\xD8";
    place.write("a.txt", old);
    let found = searched(query(&place, "one"));
    let ahead = in_the_way(found.tasks("1", &[]));
    assert_eq!(ahead, [(0, Failure::ReadOnly)]);
    assert!(matches!(found.replace("1")[..], [Err(Failure::ReadOnly)]));
    assert_eq!(std::fs::read(place.join("a.txt")).expect("a file"), old);
}

/// Writes nothing: fails for `fail.txt` and panics for every other file.
pub(in crate::folder_search) struct NoWriter;

impl ReplaceFile for NoWriter {
    fn replace_file(&self, path: &Path, _contents: &dyn WriteOut) -> std::io::Result<()> {
        assert!(path.ends_with("fail.txt"), "no write");
        Err(std::io::ErrorKind::StorageFull.into())
    }
}

#[test]
fn a_file_whose_text_stays_the_same_is_not_written() {
    let place = place("same", &[("a.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    let outcomes = write(1, found.tasks("one", &[]), NoWriter);
    assert!(matches!(outcomes[..], [Ok(None)]));
}

#[test]
fn a_single_file_is_searched_again() {
    let place = place("again", &[("a.txt", "one\n"), ("b.txt", "one\n")]);
    let found = searched(query(&place, "one"));
    // A search that ended was stopped, which must not end this one.
    found.run.stop();
    place.write("a.txt", "\none one\n");
    let open = crate::Rope::from("one\none one\none");
    let again = |path: &str, open: Option<&crate::Rope>, most: usize| {
        let (lines, more) = found.run.search_again(path, open, most);
        let lines = lines.iter().map(|line| (line.number, line.matches.len()));
        (lines.collect::<Vec<_>>(), more)
    };
    assert_eq!(again("a.txt", None, LIMIT), (vec![(1, 2)], false));
    let all = vec![(0, 1), (1, 2), (2, 1)];
    assert_eq!(again("a.txt", Some(&open), 4), (all, false));
    // The limit counts matches, and cuts in the middle of a line.
    assert_eq!(again("a.txt", Some(&open), 2), (vec![(0, 1), (1, 1)], true));
    assert_eq!(again("gone.txt", None, LIMIT), (Vec::new(), false));
}

#[test]
fn random_texts_change_as_the_standard_library_changes_them() {
    const PIECES: &[&str] = &["a", "b", "ab", "\n", "\u{E4}", " ", "aa", "\r\n"];
    let mut random = Random(0x7E7E_0000_1111_2222);
    let mut some = |most: usize| -> String {
        let count = random.below(most);
        (0..count)
            .map(|_| PIECES[random.below(PIECES.len())])
            .collect()
    };
    for round in 0..2_000 {
        let text = some(40);
        let (pattern, replacement) = (some(3), some(3));
        if pattern.is_empty() || pattern.contains(['\r', '\n']) {
            continue;
        }
        let literal = Options {
            literal: true,
            ..Options::default()
        };
        let regex = Regex::with_options(&pattern, literal).expect("a text");
        let stop = AtomicBool::new(false);
        let lines = matches::lines(&text, &regex, &mut regex.cache(), LIMIT, &stop);
        let listed = Arc::new(FileMatches {
            path: String::new(),
            lines,
        });
        let run = Run::new(Query {
            regex,
            ..query(Path::new("nowhere"), "")
        });
        let order = Order::new(run, &replacement, false, false).expect("a text");
        let step = Step::Replace {
            order: Arc::new(order),
            listed: Arc::clone(&listed),
            excluded: Vec::new(),
            from: 0,
        };
        let by_hand = text.replace(&pattern, &replacement);
        let planned = step
            .plan(&text, Encoding::Utf8, LineEnding::Lf, &mut None)
            .expect("the same text");
        let Some(change) = planned else {
            assert_eq!(by_hand, text, "round {round}");
            continue;
        };
        let mut changed = String::new();
        change.places(Way::Forth).apply(&text, &mut changed);
        assert_eq!(
            changed, by_hand,
            "round {round}: {pattern:?} by {replacement:?}"
        );
        assert!(change.starts_at(Way::Back, [changed.as_str()]));
        assert!(change.starts_at(Way::Forth, [text.as_str()]));
        // In one piece or in many, a text is the same.
        assert!(change.starts_at(Way::Forth, text.split_inclusive(' ')));
        let mut back = String::new();
        change.places(Way::Back).apply(&changed, &mut back);
        assert_eq!(back, text, "round {round}");
    }
}

/// Between the search and the replacing somebody can put a link in the place of a folder.
/// This one leads back to the test, where a file with the same text lies.
#[test]
#[cfg(windows)]
fn nothing_is_replaced_behind_a_link_to_another_computer() {
    let files = [("work/sub/a.txt", "one\n"), ("home/a.txt", "one\n")];
    let place = place("far", &files);
    let found = searched(query(&place.join("work"), "one"));
    assert_eq!(found.files.len(), 1);
    std::fs::remove_dir_all(place.join("work/sub")).expect("it goes");
    if !place.link_away("work/sub", "home") {
        return;
    }
    assert_eq!(read(&place, "work/sub/a.txt"), "one\n");
    let looked = in_the_way(found.tasks("two", &[]));
    assert_eq!(looked, [(0, Failure::Changed)]);
    let outcomes = found.replace("two");
    assert!(
        matches!(&outcomes[..], [Err(Failure::Changed)]),
        "{outcomes:?}"
    );
    assert_eq!(read(&place, "home/a.txt"), "one\n");
}
