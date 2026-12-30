//! Tests of what keeps the places up with the edits: after any edits they say of the
//! present text what a new look at both texts says, or something that is as true.

use super::Tracked;
use crate::diff::Apart;
use crate::rope::Rope;
use crate::testing::Random;

const ENOUGH: usize = usize::MAX;

/// The places of `tracked`, each as the lines that gave way and those that came.
fn told(tracked: &Tracked) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let places = tracked.places().iter();
    places
        .map(|place| (place.old.clone(), place.new.clone()))
        .collect()
}

/// Has the text of `tracked` be `text` by an edit of the bytes `range`.
fn edited(tracked: &mut Tracked, text: &mut Rope, range: std::ops::Range<usize>, new: &str) {
    text.replace(range, new);
    assert!(tracked.follow(text, ENOUGH));
}

#[test]
fn a_place_comes_grows_and_goes_with_the_typing() {
    let old = Rope::from("a\nb\nc\nd\ne\n");
    let mut text = old.clone();
    let mut tracked = Tracked::new(old.clone(), text.clone());
    assert_eq!(told(&tracked), []);
    edited(&mut tracked, &mut text, 2..2, "x");
    assert_eq!(told(&tracked), [(1..2, 1..2)]);
    // Enter in it, and a line behind it.
    edited(&mut tracked, &mut text, 3..3, "\n");
    assert_eq!(told(&tracked), [(1..1, 1..2)]);
    edited(&mut tracked, &mut text, 6..7, "y");
    assert_eq!(told(&tracked), [(1..1, 1..2), (2..3, 3..4)]);
    // One farther below goes along with lines that come above it.
    edited(&mut tracked, &mut text, 10..11, "z");
    assert_eq!(told(&tracked), [(1..1, 1..2), (2..3, 3..4), (4..5, 5..6)]);
    edited(&mut tracked, &mut text, 0..0, "new\nnew\n");
    assert_eq!(
        told(&tracked),
        [(0..0, 0..2), (1..1, 3..4), (2..3, 5..6), (4..5, 7..8)]
    );
    // Back to the text of the start, all of them are gone.
    let whole = 0..text.len_bytes();
    edited(&mut tracked, &mut text, whole, &old.to_string());
    assert_eq!(told(&tracked), []);
}

#[test]
fn lines_that_go_are_a_place_without_lines() {
    let old = Rope::from("a\nb\nc\nd");
    let mut text = old.clone();
    let mut tracked = Tracked::new(old, text.clone());
    edited(&mut tracked, &mut text, 2..4, "");
    assert_eq!(told(&tracked), [(1..2, 1..1)]);
    // The last line with the ending before it.
    edited(&mut tracked, &mut text, 3..5, "");
    assert_eq!(told(&tracked), [(1..2, 1..1), (3..4, 2..2)]);
    assert_eq!(text.to_string(), "a\nc");
    edited(&mut tracked, &mut text, 0..3, "");
    assert_eq!(text.to_string(), "");
    assert_eq!(told(&tracked), [(0..4, 0..1)]);
}

#[test]
fn a_block_that_comes_begins_where_a_reader_expects_it() {
    let old = "fn a() {\n    1\n}\n\nfn b() {\n    2\n}\n";
    let new = "fn a() {\n    1\n}\n\nfn c() {\n    3\n}\n\nfn b() {\n    2\n}\n";
    let mut text = Rope::from(old);
    let mut tracked = Tracked::new(Rope::from(old), text.clone());
    // Typed behind the brace, it begins with the empty line for a machine.
    let at = old.find("\n\nfn b").expect("there");
    edited(&mut tracked, &mut text, at..at, "\n\nfn c() {\n    3\n}");
    assert_eq!(text.to_string(), new);
    assert_eq!(told(&tracked), [(4..4, 4..8)]);
    let anew = Tracked::new(Rope::from(old), Rope::from(new));
    assert_eq!(told(&anew), told(&tracked));
}

#[test]
fn line_endings_and_the_end_of_the_text_are_no_trap() {
    let mut text = Rope::from("a\r\nb\r\nc");
    let mut tracked = Tracked::new(Rope::from("a\nb\nc"), text.clone());
    assert_eq!(told(&tracked), []);
    // Only the ending is another one.
    edited(&mut tracked, &mut text, 1..3, "\n");
    assert_eq!(told(&tracked), []);
    let end = text.len_bytes();
    edited(&mut tracked, &mut text, end..end, "\n");
    assert_eq!(told(&tracked), [(3..3, 3..4)]);
    let end = text.len_bytes();
    edited(&mut tracked, &mut text, end - 1..end, "\r");
    assert_eq!(told(&tracked), [(2..3, 2..3)]);
}

#[test]
fn what_would_take_too_long_is_left_to_somebody_else() {
    let old = Rope::from("line\n".repeat(200).as_str());
    let mut text = old.clone();
    let mut tracked = Tracked::new(old.clone(), text.clone());
    text.insert(100, "x");
    let before = told(&tracked);
    assert!(!tracked.follow(&text, 20));
    assert_eq!(told(&tracked), before);
    assert!(tracked.follow(&text, 2_000));
    assert_eq!(told(&tracked), [(20..21, 20..21)]);
    // The same text again costs nothing.
    assert!(tracked.follow(&text.clone(), 0));
    // One that shares nothing is looked at as a whole.
    let other = Rope::from(old.to_string().as_str());
    assert!(!tracked.follow(&other, 1_000) && tracked.follow(&other, ENOUGH));
    assert_eq!(told(&tracked), []);
}

/// Whether `places` lead from the lines of `old` to those of `new`: outside of them
/// both are the same, and none is empty or touches the next one.
fn is_true(places: &[Apart], old: &Rope, new: &Rope) -> bool {
    let lines = |text: &Rope| -> Vec<String> {
        let text = text.to_string();
        super::super::lines_of(&text)
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    let (old, new) = (lines(old), lines(new));
    let mut at = (0, 0);
    for place in places {
        let is_empty = place.old.is_empty() && place.new.is_empty();
        let is_behind = place.old.start >= at.0 && place.new.start >= at.1;
        if is_empty || !is_behind || old[at.0..place.old.start] != new[at.1..place.new.start] {
            return false;
        }
        at = (place.old.end, place.new.end);
    }
    old[at.0..] == new[at.1..]
}

/// Many edits of any kind, one at a time and several at once.
#[test]
fn the_places_are_true_after_any_edits() {
    let words = [
        "a", "b", "}", "", "  c", "a\n", "\n", "\r\n", "d\ne", "\n\n", "\r",
    ];
    for seed in 1..=60 {
        let mut random = Random(seed);
        let mut any = |count: usize| -> String {
            (0..count)
                .map(|_| {
                    let word = words[random.below(words.len())];
                    let end = if random.below(3) == 0 { "" } else { "\n" };
                    format!("{word}{end}")
                })
                .collect()
        };
        let old = Rope::from(any(60).as_str());
        let mut text = Rope::from(any(50).as_str());
        let mut tracked = Tracked::new(old.clone(), text.clone());
        let mut random = Random(seed + 1_000);
        for turn in 0..80 {
            for _ in 0..=random.below(3) {
                let length = text.len_bytes();
                let start = random.below(length + 1);
                let end = (start + random.below(12)).min(length);
                let new: String = (0..random.below(4))
                    .map(|_| words[random.below(words.len())])
                    .collect();
                text.replace(start..end, &new);
            }
            assert!(tracked.follow(&text, ENOUGH));
            let places = tracked.places();
            assert!(
                is_true(places, &old, &text),
                "seed {seed}, turn {turn}: {places:?}\n{old}\n---\n{text}"
            );
        }
        // Both texts with their lines level go by the same places.
        let leveled = tracked.leveled();
        assert_eq!(leveled.count(), tracked.places().len());
        let back = leveled.taken_back(None, &old, &text, crate::file::LineEnding::Lf);
        let plain = |text: &str| text.replace('\r', "");
        assert_eq!(plain(&back), plain(&old.to_string()));
    }
}

/// How long a key takes: `cargo test --release -p bracefly-core how_long -- --ignored`.
#[test]
#[ignore = "it measures"]
fn how_long_a_key_takes() {
    for lines in [1_000_usize, 10_000, 100_000] {
        let line =
            |line: usize| format!("    let value_{line} = compute({line}, \"some text\");\n");
        let old: String = (0..lines).map(line).collect();
        let old = Rope::from(old.as_str());
        let mut text = old.clone();
        // A place every hundred lines.
        for line in (0..lines).step_by(100).rev() {
            let at = text.line_to_byte(line);
            text.insert(at, "x");
        }
        let begun = std::time::Instant::now();
        let mut tracked = Tracked::new(old.clone(), text.clone());
        let whole = begun.elapsed();
        let mut longest = std::time::Duration::ZERO;
        let begun = std::time::Instant::now();
        for turn in 0..200 {
            let at = text.line_to_byte(lines / 2) + turn;
            text.insert(at, "y");
            let begun = std::time::Instant::now();
            assert!(tracked.follow(&text, 64 << 10));
            longest = longest.max(begun.elapsed());
        }
        let each = begun.elapsed() / 200;
        println!(
            "{lines} lines, {} KB: whole {whole:?}, a key {each:?}, at most {longest:?}",
            old.len_bytes() >> 10
        );
    }
}

/// What one edit brought begins where a reader expects it, as a new look at both texts
/// would have it.
#[test]
fn what_an_edit_brings_is_settled() {
    let words = ["}\n", "\n", "    1\n", "fn a() {\n", "\n\n"];
    let mut random = Random(0x05E7_71ED);
    let mut any = |count: usize| -> String {
        let words = (0..count).map(|_| words[random.below(words.len())]);
        words.collect()
    };
    let mut places = Random(7);
    let mut moved = 0;
    for _ in 0..400 {
        let old = any(12);
        let mut text = Rope::from(old.as_str());
        let mut tracked = Tracked::new(text.clone(), text.clone());
        let at = places.below(old.lines().count() + 1);
        let at = old
            .lines()
            .take(at)
            .map(|line| line.len() + 1)
            .sum::<usize>();
        edited(&mut tracked, &mut text, at..at, &any(4));
        let mut again = tracked.places().to_vec();
        let all = 0..again.len();
        super::super::settle(&mut again, all, tracked.old(), &text);
        assert_eq!(again, tracked.places(), "{old:?} {at}");
        let start = Rope::from(old.as_str()).byte_to_line(at);
        moved += usize::from(again.iter().any(|place| place.new.start != start));
    }
    // Many of them do not begin where they were typed.
    assert!(moved > 40, "{moved}");
}
