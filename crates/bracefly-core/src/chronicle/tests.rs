//! Tests of the local history as it lies on the disk: what is kept and what
//! not, which states stay as they get older, and that no more than the limit
//! stays of all of them.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{
    CLUSTER, Chronicle, DAY, Former, HOUR, LARGEST, MINUTE, MOST, NAME, Refusal, State, TIERS,
    millis, refusal, states_in, staying,
};
use crate::file::file_key;
use crate::rope::Rope;
use crate::testing::{Place, Random};

const SECOND: i64 = 1000;

/// A place with the history beside its session, and the file `a.txt`.
fn one_file(test: &str) -> (Place, Chronicle, PathBuf) {
    let place = Place::new(&format!("chronicle-{test}"));
    place.write("a.txt", "now\n");
    let chronicle = Chronicle::beside(&place.join("own/session.toml"));
    let path = place.join("a.txt");
    (place, chronicle, path)
}

/// The moment so many seconds ago.
fn ago(seconds: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(seconds)
}

/// The moment `at`, as a file has it.
fn moment(at: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(at).expect("after 1970"))
}

/// `text` as the editor saved it.
fn text(text: &str, since: SystemTime) -> Former {
    Former {
        text: Rope::from(text),
        since,
        is_own: true,
    }
}

/// `text` as another program wrote it.
fn found(own: &str, since: SystemTime) -> Former {
    Former {
        is_own: false,
        ..text(own, since)
    }
}

/// The texts of the file at `path`, the latest first.
fn texts(chronicle: &Chronicle, path: &Path) -> Vec<String> {
    let states = chronicle.states(path);
    let text = |state: &State| state.text().expect("a state").to_string();
    states.iter().map(text).collect()
}

/// Puts states of the file at `path` that began at `times` into the history, each
/// with as many bytes as `length` says.
fn put(chronicle: &Chronicle, path: &Path, times: &[i64], length: usize) {
    let store = chronicle.store.as_ref().expect("a store");
    let key = file_key(path).expect("a key");
    let (folder, _lock) = store.place(&key);
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join(NAME), key).expect("a name");
    for at in times {
        std::fs::write(folder.join(format!("{at}.txt")), "x".repeat(length)).expect("a state");
    }
    store.count(0, false);
}

fn times(chronicle: &Chronicle, path: &Path) -> Vec<i64> {
    let states = chronicle.states(path);
    states.iter().rev().map(|state| state.at).collect()
}

#[test]
fn states_stand_the_farther_apart_the_older_they_are() {
    let now = 1_000 * DAY + 14 * HOUR + 32 * MINUTE + 20 * SECOND;
    let left = |ages: &[i64]| -> Vec<i64> {
        let states: Vec<_> = ages.iter().map(|age| (now - age, true)).collect();
        let stays = staying(&states, now);
        let left = ages.iter().zip(stays).filter(|(_, stays)| *stays);
        left.map(|(age, _)| *age).collect()
    };
    // Of a minute the last one stays, and so does the one that shows now.
    let ages = [100, 81, 80, 30, 10, 0].map(|age| age * SECOND);
    assert_eq!(left(&ages), [81, 30, 0].map(|age| age * SECOND));
    // After an hour it is one in ten minutes, after a day one an hour, and after
    // 30 days none.
    let minutes = |count: i64| count * MINUTE;
    let ages = [minutes(100), minutes(95), minutes(93), minutes(92), 0];
    assert_eq!(left(&ages), [minutes(93), minutes(92), 0]);
    let ages = [
        3 * DAY + minutes(10),
        3 * DAY + minutes(5),
        3 * DAY,
        2 * DAY,
        0,
    ];
    assert_eq!(left(&ages), [3 * DAY, 2 * DAY, 0]);
    assert_eq!(left(&[40 * DAY, 31 * DAY]), [0; 0]);
    // At the end of such a time it still counts.
    let ages = [HOUR + 90 * SECOND, HOUR];
    assert_eq!(left(&ages), ages);
    assert_eq!(left(&[30 * DAY]), [30 * DAY]);
    assert_eq!(left(&[30 * DAY + 1]), [0; 0]);
    // What counts is until when the file had the text: the one from years ago
    // stays for 30 days after its first change.
    assert_eq!(left(&[2_000 * DAY, 20 * DAY]), [2_000 * DAY, 20 * DAY]);
    assert_eq!(left(&[2_000 * DAY, 31 * DAY, DAY]), [31 * DAY, DAY]);
    // A clock that was put back makes nothing older.
    assert_eq!(left(&[0, -500]), [-500]);
    assert_eq!(left(&[0, -MINUTE]), [0, -MINUTE]);
    // What the editor saved and what others wrote count apart.
    let states = [(70, false), (60, true), (50, false), (40, true), (30, true)];
    let states = states.map(|(age, is_own)| (now - age * SECOND, is_own));
    assert_eq!(staying(&states, now), [false, false, true, false, true]);
}

/// Whatever was written when and by whom, the text is there that the file had at
/// every full minute of the last hour, every ten minutes of the last day and every
/// hour of 30 days.
#[test]
fn the_text_of_every_full_stretch_of_time_is_there() {
    let mut random = Random(0xC0FF_EE00_1234);
    let now = 20_000 * DAY + 5_000 * SECOND;
    for _ in 0..300 {
        let span = [HOUR, DAY, 35 * DAY][random.below(3)];
        let mut states: Vec<(i64, bool)> = (0..random.below(400))
            .map(|_| {
                let age = random.below(usize::try_from(span).expect("a span"));
                let at = now - i64::try_from(age).expect("an age");
                (at, random.below(3) > 0)
            })
            .collect();
        states.sort_unstable();
        states.dedup_by_key(|(at, _)| *at);
        let thinned = |states: &[(i64, bool)]| -> Vec<(i64, bool)> {
            let stays = staying(states, now);
            let left = states.iter().zip(stays).filter(|(_, stays)| *stays);
            left.map(|(state, _)| *state).collect()
        };
        let left = thinned(&states);
        // The same again takes no more than one of each kind where the stretches get
        // longer, and what it promises holds then as well.
        let again = thinned(&left);
        assert!(left.len() - again.len() <= 2 * TIERS.len());
        for left in [&left, &again] {
            // Of a file in which nothing changed for 30 days nothing stays.
            let last = states.last().filter(|(last, _)| now - last <= 30 * DAY);
            assert_eq!(left.last(), last);
            for (oldest, stretch) in TIERS.into_iter().filter(|_| last.is_some()) {
                let first = (now - oldest).div_euclid(stretch) + 1;
                for moment in (first..=now.div_euclid(stretch)).map(|number| number * stretch) {
                    // The last one before it, when there is one.
                    let last_of = |states: &[(i64, bool)]| {
                        let last = states.partition_point(|(at, _)| *at < moment);
                        last.checked_sub(1).map(|last| states[last])
                    };
                    assert_eq!(last_of(&states), last_of(left));
                }
            }
        }
        // No more of them stay than the stretches have room for.
        let most = 2 * (61 + 6 * 24 + 1 + 24 * 30 + 1);
        assert!(left.len() <= most, "{}", left.len());
    }
}

/// However often a file is written and by whom, of every minute the last text is
/// there that the editor saved, and the last one of other programs, all with the
/// time that they had.
#[test]
fn every_minute_has_the_last_text_of_both() {
    let (_place, chronicle, path) = one_file("random");
    let mut random = Random(0x5A5A_0017_E001);
    let begun = 20_000 * DAY;
    let mut now = begun;
    let mut all: Vec<(i64, bool)> = Vec::new();
    while now < begun + 50 * MINUTE {
        now += [0, 1, 700, 5 * SECOND, 59 * SECOND, 61 * SECOND][random.below(6)];
        let mut together = Vec::new();
        for _ in 0..=random.below(3) {
            // Some files come with a time that is older or not there yet.
            let since = now + [0, 0, -3, -100 * SECOND, HOUR][random.below(5)];
            let after = all.last().map_or(i64::MIN, |(last, _)| last + 1);
            let is_true = (after..=now).contains(&since);
            let is_own = random.below(2) == 0;
            let number = all.len();
            all.push((if is_true { since } else { now.max(after) }, is_own));
            together.push(Former {
                is_own,
                ..text(&number.to_string(), moment(since))
            });
        }
        chronicle.keep_at(&path, &together, now);
        let expected = all.iter().enumerate().filter(|(index, (at, is_own))| {
            let mut later = all[index + 1..].iter();
            let is_same = |(other, own): &(i64, bool)| {
                own == is_own && other.div_euclid(MINUTE) == at.div_euclid(MINUTE)
            };
            !later.any(is_same)
        });
        let expected: Vec<_> = expected
            .map(|(number, (at, is_own))| (*at, *is_own, number.to_string()))
            .collect();
        let states = chronicle.states(&path);
        let states: Vec<_> = { states.iter().rev() }
            .map(|state| {
                let text = state.text().expect("a state").to_string();
                (state.at, state.is_own, text)
            })
            .collect();
        assert_eq!(states, expected);
    }
}

#[test]
fn a_save_keeps_the_text_before_it_and_its_own() {
    let (_place, chronicle, path) = one_file("save");
    let before = text("one\n", ago(3 * 86_400));
    chronicle.keep(&path, &[before.clone(), text("two\r\nü\r\n", ago(90))]);
    assert_eq!(texts(&chronicle, &path), ["two\r\nü\r\n", "one\n"]);
    let kept = times(&chronicle, &path);
    assert_eq!(kept[0], millis(before.since));
    // The next one begins with what is there already.
    let last = text("two\r\nü\r\n", ago(90));
    chronicle.keep(&path, &[last, text("three\n", ago(0))]);
    assert_eq!(
        texts(&chronicle, &path),
        ["three\n", "two\r\nü\r\n", "one\n"]
    );
    assert_eq!(times(&chronicle, &path)[..2], kept);
    // One may go back to an older text.
    chronicle.keep(&path, &[text("one\n", ago(0))]);
    assert_eq!(texts(&chronicle, &path)[0], "one\n");
    // Each is a file with nothing but the text. Which place it has now depends on
    // whether a minute ended just before.
    let states = chronicle.states(&path);
    let state = states.iter().find(|state| state.at == kept[1]);
    assert_eq!(
        std::fs::read(&state.expect("the state").path).expect("a file"),
        b"two\r\n\xC3\xBC\r\n"
    );
}

/// The saves of a minute are one state. What another program wrote stays beside
/// them, however soon it came, and so does a save beside what came after it. A tool
/// that changes the file after every save adds one state a minute and no more, and
/// what is older stays where it is.
#[test]
fn another_program_takes_no_state_away() {
    let (_place, chronicle, path) = one_file("apart");
    let start = 20_000 * DAY;
    let at = |second: i64| start + second * SECOND;
    let own = |name: &str, second: i64| text(name, moment(at(second)));
    let other = |name: &str, second: i64| found(name, moment(at(second)));
    let keep = |texts: &[Former], second: i64| chronicle.keep_at(&path, texts, at(second));
    keep(&[own("a", 2), own("b", 4)], 4);
    keep(&[own("c", 6)], 6);
    assert_eq!(texts(&chronicle, &path), ["c"]);
    keep(&[other("theirs", 8)], 8);
    assert_eq!(texts(&chronicle, &path), ["theirs", "c"]);
    assert_eq!(times(&chronicle, &path), [at(6), at(8)]);
    // What came before the first save of an open file is by another one, too.
    keep(&[other("before", 61), own("d", 62)], 62);
    assert_eq!(texts(&chronicle, &path), ["d", "before", "theirs", "c"]);
    for second in 63..110 {
        let (saved, formatted) = (format!("saved {second}"), format!("formatted {second}"));
        keep(&[own(&saved, second)], second);
        keep(&[other(&formatted, second)], second);
    }
    let expected = ["formatted 109", "saved 109", "theirs", "c"];
    assert_eq!(texts(&chronicle, &path), expected);
    let expected = [at(6), at(8), at(109), at(109) + 1];
    assert_eq!(times(&chronicle, &path), expected);
}

#[test]
fn a_file_with_an_older_time_than_before_counts_from_now_on() {
    let (_place, chronicle, path) = one_file("older");
    let now = 20_000 * DAY + 5 * SECOND;
    let ago = |seconds: i64| moment(now - seconds * SECOND);
    chronicle.keep_at(&path, &[text("one", ago(600))], now - 300 * SECOND);
    chronicle.keep_at(&path, &[text("out of an archive", ago(86_400))], now);
    assert_eq!(times(&chronicle, &path), [now - 600 * SECOND, now]);
    let later = now + 70 * SECOND;
    chronicle.keep_at(&path, &[text("from tomorrow", ago(-90_000))], later);
    let expected = [now - 600 * SECOND, now, later];
    assert_eq!(times(&chronicle, &path), expected);
    assert_eq!(texts(&chronicle, &path)[0], "from tomorrow");
}

#[test]
fn some_texts_and_some_files_are_not_kept() {
    let (place, chronicle, path) = one_file("not");
    let large = "x".repeat(LARGEST + 1);
    chronicle.keep(&path, &[text("", ago(0)), text(&large, ago(0))]);
    assert_eq!(texts(&chronicle, &path), [""; 0]);
    assert!(!place.join("own/history").exists());
    chronicle.keep(&path, &[text(&large[1..], ago(0))]);
    assert_eq!(chronicle.states(&path).len(), 1);
    // Files that hold secrets, and those that Git ignores, also by a folder above
    // them.
    place.write("app/.git/HEAD", "ref: refs/heads/main\n");
    place.write("app/.gitignore", "/build/\n*.log\n");
    place.write("app/sub/.gitignore", "made.txt\n!kept.log\n");
    for (name, expected) in [
        ("app/.env", Some(Refusal::Secret)),
        ("app/build/deep/b.txt", Some(Refusal::Ignored)),
        ("app/a.log", Some(Refusal::Ignored)),
        ("app/sub/made.txt", Some(Refusal::Ignored)),
        ("app/sub/kept.log", None),
        ("app/made.txt", None),
        // There is no repository around it.
        ("b.log", None),
    ] {
        place.write(name, "text\n");
        let path = place.join(name);
        assert_eq!(refusal(&path), expected, "{name}");
        chronicle.keep(&path, &[text("text\n", ago(0))]);
        assert_eq!(
            chronicle.states(&path).len(),
            usize::from(expected.is_none()),
            "{name}"
        );
    }
    // Two paths can have the same number. The folder is that of the first one.
    let store = chronicle.store.as_ref().expect("a store");
    let other = place.join("app/made.txt");
    let (folder, lock) = store.place(&file_key(&other).expect("a key"));
    drop(lock);
    std::fs::write(folder.join(NAME), "another file").expect("a name");
    let own = states_in(&folder);
    chronicle.keep(&other, &[found("later\n", ago(0))]);
    assert!(chronicle.states(&other).is_empty());
    assert_eq!((states_in(&folder), own.len()), (own, 1));
    // Without a session there is no history.
    let none = Chronicle::default();
    none.keep(&path, &[text("a", ago(0))]);
    assert!(none.states(&path).is_empty() && !none.wants_tidying());
    none.tidy();
    none.delete();
    assert!(none.take_trouble().is_none());
}

#[test]
fn the_history_goes_along_with_a_new_name() {
    let (place, chronicle, path) = one_file("moved");
    let key = |path: &Path| file_key(path).expect("a key");
    chronicle.keep(&path, &[text("a", ago(500))]);
    let from = key(&path);
    let new = place.join("b.txt");
    std::fs::rename(&path, &new).expect("another name");
    let number = chronicle.number();
    chronicle.moved(&from, &new);
    assert_ne!(chronicle.number(), number);
    assert_eq!(texts(&chronicle, &new), ["a"]);
    // That of a file that had the name before stays below it.
    chronicle.keep(&new, &[text("b", ago(0))]);
    place.write("a.txt", "another\n");
    chronicle.keep(&path, &[text("another", ago(300))]);
    let from = key(&path);
    std::fs::rename(&path, &new).expect("another name");
    chronicle.moved(&from, &new);
    assert_eq!(texts(&chronicle, &new), ["b", "another", "a"]);
    assert!(chronicle.states(&path).is_empty());
    // The same name in other letters is the same file.
    let number = chronicle.number();
    chronicle.moved(&key(&new), &new);
    assert_eq!(texts(&chronicle, &new), ["b", "another", "a"]);
    assert_eq!(chronicle.number(), number);
    // Of two states of one second that of the file with the name stays, and a
    // folder that nobody needs goes. Whoever looks at the number sees that.
    let folders = || std::fs::read_dir(place.join("own/history")).expect("a folder");
    let (one, other) = (place.join("one.txt"), place.join("other.txt"));
    let now = millis(SystemTime::now());
    for (path, length) in [(&one, 3), (&other, 5)] {
        std::fs::write(path, "x").expect("a file");
        put(&chronicle, path, &[now - 700, now - 100 * length], 1);
        put(
            &chronicle,
            path,
            &[now - 700],
            usize::try_from(length).expect("small"),
        );
    }
    let (from, count) = (key(&one), folders().count());
    std::fs::rename(&one, &other).expect("another name");
    let number = chronicle.number();
    chronicle.moved(&from, &other);
    assert_ne!(chronicle.number(), number);
    assert_eq!(times(&chronicle, &other), [now - 700, now - 500, now - 300]);
    assert_eq!(texts(&chronicle, &other)[2].len(), 5);
    assert_eq!(folders().count(), count - 1);
    // With a folder all files below it go, and none beside it.
    for name in ["src/one.rs", "src/sub/two.rs", "src-old/three.rs"] {
        place.write(name, "x");
        chronicle.keep(&place.join(name), &[text(name, ago(0))]);
    }
    let from = key(&place.join("src"));
    std::fs::rename(place.join("src"), place.join("source")).expect("another name");
    chronicle.moved(&from, &place.join("source"));
    for (name, before) in [
        ("source/one.rs", "src/one.rs"),
        ("source/sub/two.rs", "src/sub/two.rs"),
        ("src-old/three.rs", "src-old/three.rs"),
    ] {
        assert_eq!(texts(&chronicle, &place.join(name)), [before], "{name}");
    }
}

/// Windows gives a folder no other name while somebody reads in it, so its states
/// go one by one then. Into the folder of another file, whose path has the same
/// number, they do not go.
#[test]
fn states_go_along_one_by_one_where_their_folder_cannot() {
    let (place, chronicle, path) = one_file("one-by-one");
    let store = chronicle.store.as_ref().expect("a store");
    let folder = |path: &Path| store.place(&file_key(path).expect("a key")).0;
    let now = millis(SystemTime::now());
    put(&chronicle, &path, &[now - 900, now - 300], 3);
    let from = file_key(&path).expect("a key");
    let new = place.join("b.txt");
    std::fs::rename(&path, &new).expect("another name");
    let reader = std::fs::File::open(folder(&path).join(NAME)).expect("the name");
    chronicle.moved(&from, &new);
    drop(reader);
    assert_eq!(times(&chronicle, &new), [now - 900, now - 300]);
    let from = file_key(&new).expect("a key");
    let last = place.join("c.txt");
    std::fs::rename(&new, &last).expect("another name");
    let other = folder(&last);
    std::fs::create_dir_all(&other).expect("a folder");
    std::fs::write(other.join(NAME), "another file").expect("a name");
    chronicle.moved(&from, &last);
    assert!(chronicle.states(&last).is_empty() && states_in(&other).is_empty());
    assert!(!folder(&new).exists());
}

/// A clock can be an hour ahead for a while. What was kept then is of the past as
/// soon as it is put back, so that what comes after it has minutes of its own.
#[test]
fn a_clock_that_is_put_back_stops_no_history() {
    let (place, chronicle, path) = one_file("clock");
    // Twenty seconds after the start of a minute.
    let now = 20_000 * DAY + 20 * SECOND;
    let ahead = [now - 400 * SECOND, now + 50 * MINUTE, now + HOUR];
    put(&chronicle, &path, &ahead, 3);
    chronicle.keep_at(&path, &[text("b", moment(now))], now);
    let last = now - 20 * SECOND - 1;
    let expected = [last - 10 * MINUTE, now - 400 * SECOND, last, now];
    assert_eq!(times(&chronicle, &path), expected);
    assert_eq!(texts(&chronicle, &path)[0], "b");
    // A small step, as when the clock is set by the network, moves nothing. What
    // comes follows on the last one, which it takes the place of in its minute.
    let later = now - 15 * SECOND;
    chronicle.keep_at(&path, &[text("c", moment(later))], later);
    let expected = [last - 10 * MINUTE, now - 400 * SECOND, last, now + 1];
    assert_eq!(times(&chronicle, &path), expected);
    // Where one would come to stand in the place of another, both stay.
    place.write("b.txt", "b");
    let path = place.join("b.txt");
    put(&chronicle, &path, &[last, now + HOUR], 3);
    chronicle.keep_at(&path, &[found("b", moment(now))], now);
    let expected = [last, now + HOUR, now + HOUR + 1];
    assert_eq!(times(&chronicle, &path), expected);
}

/// The history of what gets the name of a file with secrets ends there. A folder
/// that Git ignores takes nothing away that was kept before.
#[test]
fn a_new_name_can_end_a_history() {
    let (place, chronicle, path) = one_file("ends");
    let key = |path: &Path| file_key(path).expect("a key");
    place.write("app/.git/HEAD", "ref: refs/heads/main\n");
    place.write("app/.gitignore", "/build/\n");
    std::fs::create_dir_all(place.join("app/build")).expect("a folder");
    for (to, is_kept) in [("app/build/a.txt", true), ("app/.env", false)] {
        place.write("a.txt", "now\n");
        chronicle.keep(&path, &[text(to, ago(500))]);
        let from = key(&path);
        std::fs::rename(&path, place.join(to)).expect("another name");
        chronicle.moved(&from, &place.join(to));
        assert_eq!(
            chronicle.states(&place.join(to)).len(),
            usize::from(is_kept),
            "{to}"
        );
        place.write("a.txt", "now\n");
        assert!(chronicle.states(&path).is_empty(), "{to}");
    }
    // A link to such a file has none either.
    place.write("home/.ssh/config", "text\n");
    place.link("app/linked", &place.join("home").join(".ssh"));
    assert_eq!(
        refusal(&place.join("app/linked/config")),
        Some(Refusal::Secret)
    );
}

#[test]
fn what_is_too_old_goes_also_of_files_that_nobody_opens() {
    let (place, chronicle, path) = one_file("tidy");
    let now = millis(SystemTime::now());
    put(&chronicle, &path, &[now - 50 * DAY, now - 40 * DAY], 9);
    place.write("b.txt", "b");
    let other = place.join("b.txt");
    put(
        &chronicle,
        &other,
        &[now - 50 * DAY, now - 45 * DAY, now - 9],
        9,
    );
    let store = chronicle.store.clone().expect("a store");
    // What a write left that was cut off goes as well.
    let left = store
        .place(&file_key(&other).expect("a key"))
        .0
        .join(".9.txt.bracefly-1.tmp");
    std::fs::write(&left, "x").expect("a file");
    assert!(chronicle.wants_tidying());
    // Whoever is told so does it, and nobody else meanwhile.
    assert!(!chronicle.wants_tidying());
    chronicle.tidy();
    assert!(!chronicle.wants_tidying() && !left.exists());
    assert_eq!(times(&chronicle, &path), [0; 0]);
    assert_eq!(times(&chronicle, &other), [now - 45 * DAY, now - 9]);
    assert_eq!(store.folders().len(), 1);
}

#[test]
fn all_of_it_takes_no_more_than_the_limit() {
    let (place, chronicle, path) = one_file("limit");
    let now = millis(SystemTime::now());
    let most = usize::try_from(MOST / CLUSTER).expect("a small number");
    // Each takes a cluster, however short it is.
    let hours = |count: usize, first: i64| -> Vec<i64> {
        let count = i64::try_from(count).expect("a small number");
        (0..count)
            .map(|hour| now - (first + 2 * hour) * HOUR)
            .rev()
            .collect()
    };
    put(&chronicle, &path, &hours(most, 30), 9);
    assert!(chronicle.wants_tidying());
    chronicle.tidy();
    assert_eq!(times(&chronicle, &path).len(), most);
    assert!(!chronicle.wants_tidying());
    // Two more of another file: the oldest ones go, a tenth of all.
    place.write("b.txt", "b");
    let other = place.join("b.txt");
    chronicle.keep(&other, &[text("b", ago(9_000)), text("c", ago(0))]);
    assert!(chronicle.wants_tidying());
    chronicle.tidy();
    assert!(!chronicle.wants_tidying());
    assert_eq!(texts(&chronicle, &other), ["c", "b"]);
    let left = times(&chronicle, &path);
    let tenth = most / 10;
    assert_eq!(left, hours(most - tenth - 2, 30));
    // The folder of a file that loses its last state goes as well.
    let folders = || std::fs::read_dir(place.join("own/history")).expect("a folder");
    place.write("c.txt", "c");
    put(&chronicle, &place.join("c.txt"), &[now - 29 * DAY], 9);
    put(&chronicle, &path, &hours(most, 30), 9);
    assert_eq!(folders().count(), 3);
    chronicle.tidy();
    assert!(chronicle.states(&place.join("c.txt")).is_empty());
    assert_eq!(folders().count(), 2);
    // A long one takes as much as it is long.
    let before = times(&chronicle, &path).len();
    put(&chronicle, &path, &[now - 20], (tenth + 1) * 4096);
    let store = chronicle.store.as_ref().expect("a store");
    store
        .size
        .store(super::UNKNOWN, std::sync::atomic::Ordering::Relaxed);
    assert!(chronicle.wants_tidying());
    chronicle.tidy();
    let gone = before + 1 - times(&chronicle, &path).len();
    assert_eq!(gone, tenth + 1);
}

/// The age of a state counts from the one after it when there is too much of all,
/// as well: what a file had for years goes last when it was changed just now. And
/// what went counts no longer.
#[test]
fn the_first_to_go_is_what_was_given_up_first() {
    let (place, chronicle, path) = one_file("first");
    let now = millis(SystemTime::now());
    let most = i64::try_from(MOST / CLUSTER).expect("a small number");
    let others: Vec<i64> = (0..most)
        .map(|hour| now - (30 + 2 * hour) * HOUR)
        .rev()
        .collect();
    put(&chronicle, &path, &others, 9);
    place.write("b.txt", "b");
    let other = place.join("b.txt");
    put(&chronicle, &other, &[now - 2_000 * DAY, now - 90], 9);
    // Of these all but the last one are of one hour.
    place.write("c.txt", "c");
    let old = place.join("c.txt");
    let start = (now - 20 * DAY).div_euclid(HOUR) * HOUR;
    put(
        &chronicle,
        &old,
        &[start, start + 9, start + 18, start + 27],
        9,
    );
    assert!(chronicle.wants_tidying());
    chronicle.tidy();
    assert_eq!(times(&chronicle, &other), [now - 2_000 * DAY, now - 90]);
    assert!(times(&chronicle, &path).len() < others.len());
    let store = chronicle.store.as_ref().expect("a store");
    let count = [&path, &other, &old].map(|path| chronicle.states(path).len());
    let size = store.size.load(std::sync::atomic::Ordering::Relaxed);
    let counted = u64::try_from(count.iter().sum::<usize>()).expect("a small number");
    assert_eq!(size, counted * CLUSTER, "{count:?}");
}

#[test]
fn a_command_deletes_all_of_it() {
    let (place, chronicle, path) = one_file("delete");
    chronicle.delete();
    chronicle.keep(&path, &[text("a", ago(0))]);
    assert!(place.join("own/history").is_dir());
    let store = chronicle.store.as_ref().expect("a store");
    let size = || store.size.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(size(), CLUSTER);
    chronicle.delete();
    assert_eq!(size(), 0);
    assert!(chronicle.take_trouble().is_none());
    assert!(!place.join("own/history").exists());
    assert!(chronicle.states(&path).is_empty());
    // What stays is told once.
    let session = place.join("other/session.toml");
    place.write("other/history", "a file in its place");
    let other = Chronicle::beside(&session);
    let number = other.number();
    other.delete();
    assert!(other.take_trouble().is_some() && other.take_trouble().is_none());
    assert_ne!(other.number(), number);
    // It goes on after that, and counts what a longer text takes.
    let long = "b".repeat(9_000);
    chronicle.keep(&path, &[text(&long, ago(0)), text(&long, ago(0))]);
    assert_eq!(texts(&chronicle, &path), [long]);
    assert_eq!(size(), 3 * CLUSTER);
}

/// Saves of several files run at once, and so do those of one file in two
/// windows.
#[test]
fn many_threads_can_keep_at_once() {
    let place = Place::new("chronicle-threads");
    let chronicle = Chronicle::beside(&place.join("own/session.toml"));
    let files: Vec<PathBuf> = (0..40)
        .map(|file| place.join(format!("{file}.txt")))
        .collect();
    std::thread::scope(|scope| {
        for thread in 0..4_u64 {
            let (chronicle, files) = (&chronicle, &files);
            scope.spawn(move || {
                for path in files {
                    let since = ago(3_000 - 300 * thread);
                    chronicle.keep(path, &[text(&format!("{thread}"), since)]);
                }
            });
        }
    });
    let store = chronicle.store.as_ref().expect("a store");
    assert_eq!(store.folders().len(), files.len());
    for path in &files {
        let states = chronicle.states(path);
        assert!((1..=4).contains(&states.len()));
        let folder = states[0].path.parent().expect("a folder");
        // Nothing lies there but the states and the name.
        let entries = std::fs::read_dir(folder).expect("a folder").count();
        assert_eq!(
            (entries, states_in(folder).len()),
            (states.len() + 1, states.len())
        );
    }
}

#[test]
fn a_moment_before_1970_has_a_number_too() {
    assert_eq!(millis(UNIX_EPOCH - Duration::from_secs(5)), -5_000);
    assert_eq!(millis(UNIX_EPOCH + Duration::from_micros(1_999)), 1);
}
