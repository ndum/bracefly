//! Tests of holding a file that another program changed against the text that
//! it had.

use std::collections::HashMap;

use super::memory;
use crate::comparing::Difference;
use crate::editorconfig::Properties;
use crate::encoding::{Encoding, decode};
use crate::file::{Lock, START, TextFile};
use crate::reading::{Memory, Reader, Shortage, Unreadable, needed, needed_for};
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::system_error::SystemError;
use crate::testing::{Held, Place, Random, has_usual_numbers};
use crate::view::{Renewed, TextView};

/// The encoding of files that are neither marked nor UTF-8.
const SINGLE_BYTE: Encoding = Encoding::Windows1252;

/// What `reader` finds in `a.txt` of `place`, held against `text` in
/// `encoding`.
fn compared(
    reader: &Reader,
    place: &Place,
    text: &Rope,
    encoding: Encoding,
) -> Result<(Renewed, Option<Lock>), Unreadable> {
    let path = place.join("a.txt");
    let comparison = reader.compare(&path, text, encoding, SINGLE_BYTE);
    comparison.wait(None);
    let compared = comparison.end().expect("it has ended")?;
    assert_eq!(compared.stamp, FileStamp::of(&path).ok());
    Ok((compared.renewed, compared.lock))
}

/// The view of `a.txt` in `place` as it is.
fn view_of(place: &Place) -> TextView {
    let path = place.join("a.txt");
    let file = TextFile::read(&path).expect("a text");
    TextView::of_file(file, path, Properties::default())
}

/// `text` as a file in `encoding`, as far as that has its characters.
fn bytes_of(text: &str, encoding: Encoding) -> Vec<u8> {
    let bytes = encoding.encode([text], text.len());
    bytes.unwrap_or_else(|_| text.as_bytes().to_vec())
}

#[test]
fn a_changed_file_gives_the_text_that_reading_it_gives() {
    const PIECES: &[&str] = &[
        "line\n",
        "line\n",
        "\n",
        "a longer line of text\n",
        "x\r\n",
        "\u{E4}",
        "\u{F6}\n",
        "\u{1F600} ",
        "}\n",
    ];
    const ENCODINGS: &[Encoding] = &[
        Encoding::Utf8,
        Encoding::Utf8,
        Encoding::Utf8,
        Encoding::Utf8WithBom,
        Encoding::Windows1252,
        Encoding::Utf16Le,
    ];
    let place = Place::new("changed-same");
    let reader = Reader::default();
    let mut random = Random(0x9B05_1234_5EED_0002);
    let mut kinds: HashMap<String, usize> = HashMap::new();
    for round in 0..300 {
        let some = |random: &mut Random, most: usize| -> String {
            (0..random.below(most))
                .map(|_| random.pick(PIECES))
                .collect()
        };
        let (start, middle, end) = (
            some(&mut random, 12),
            some(&mut random, 8),
            some(&mut random, 12),
        );
        let encoding = random.pick(ENCODINGS);
        place.write(
            "a.txt",
            bytes_of(&format!("{start}{middle}{end}"), encoding),
        );
        let mut views = [view_of(&place), view_of(&place)];
        let cursor = random.below(views[0].text.len_bytes() + 1);
        for view in &mut views {
            view.cursor = view.text.floor_char_boundary(cursor);
        }
        // Another program changes the middle, and at times the encoding or
        // everything.
        let text = match random.below(8) {
            0 => some(&mut random, 30),
            1 => format!("{start}{middle}{end}"),
            _ => format!("{start}{}{end}", some(&mut random, 8)),
        };
        let now = if random.below(6) == 0 {
            random.pick(ENCODINGS)
        } else {
            encoding
        };
        let mut bytes = bytes_of(&text, now);
        if random.below(6) == 0 {
            let at = random.below(bytes.len() + 1);
            let other: &[u8] = random.pick(&[&[0xFF], &[0, 0xFF], &[0]]);
            bytes.splice(at..at, other.iter().copied()).for_each(drop);
        }
        place.write("a.txt", &bytes);
        let [one, other] = &mut views;
        let found = compared(&reader, &place, &one.text, one.encoding);
        let (renewed, lock) = found.expect("it is read");
        let kind = match TextFile::read(&place.join("a.txt")) {
            Ok(file) => {
                assert_eq!(lock, file.lossy.then_some(Lock::Lossy), "{round}");
                let kind = format!("{:?} {}", file.encoding, file.lossy);
                one.renew(renewed);
                other.reload(file);
                for (view, name) in [(&*one, "compared"), (&*other, "read")] {
                    let read = TextFile::read(&place.join("a.txt")).expect("a text");
                    assert_eq!(
                        view.text.to_string(),
                        read.text.to_string(),
                        "{name} {round}"
                    );
                }
                assert_eq!(one.encoding, other.encoding, "{round}");
                assert_eq!(one.line_ending, other.line_ending, "{round}");
                assert_eq!(one.cursor, other.cursor, "{round}");
                assert!(!one.modified && !other.modified);
                kind
            }
            Err(_) => {
                assert_eq!(lock, Some(Lock::NotText), "{round}");
                "no text".to_owned()
            }
        };
        *kinds.entry(kind).or_default() += 1;
    }
    for kind in [
        "Utf8 false",
        "Utf8WithBom false",
        "Utf8WithBom true",
        "Utf16Le false",
        "Utf16Le true",
        "Windows1252 false",
        "no text",
    ] {
        let is_there = kinds.contains_key(kind) || !has_usual_numbers();
        assert!(is_there, "{kind} is missing in {kinds:?}");
    }
}

#[test]
fn a_file_in_another_encoding_is_not_taken_for_utf_8() {
    let place = Place::new("changed-encoding");
    // In UTF-16 such characters are UTF-8, too, with zero bytes between them.
    let write = |text| place.write("a.txt", bytes_of(text, Encoding::Utf16Le));
    write("one\ntwo\n");
    let mut view = view_of(&place);
    write("one\nTWO\n");
    let found = compared(&Reader::default(), &place, &view.text, view.encoding);
    view.renew(found.expect("it is read").0);
    assert_eq!(view.text.to_string(), "one\nTWO\n");
    assert_eq!(view.encoding, Encoding::Utf16Le);
}

#[test]
fn what_differs_can_be_longer_than_a_block() {
    let place = Place::new("changed-blocks");
    let line = "a line of forty characters and its end \u{E4}\n";
    let text = line.repeat(20_000);
    place.write("a.txt", &text);
    let mut view = view_of(&place);
    let new = format!(
        "{}{}{}",
        line.repeat(9_000),
        "another line, which is not as long\n".repeat(17_000),
        line.repeat(8_000)
    );
    place.write("a.txt", &new);
    let found = compared(&Reader::default(), &place, &view.text, view.encoding);
    view.renew(found.expect("it is read").0);
    assert!(view.text.to_string() == new);
    // The same back again, which takes lines away.
    place.write("a.txt", &text);
    let found = compared(&Reader::default(), &place, &view.text, view.encoding);
    view.renew(found.expect("it is read").0);
    assert!(view.text.to_string() == text);
    // A byte that is no UTF-8 has all of the file read, from its start.
    let mut bytes = text.into_bytes();
    bytes[400_000] = 0xFF;
    place.write("a.txt", &bytes);
    let found = compared(&Reader::default(), &place, &view.text, view.encoding);
    view.renew(found.expect("it is read").0);
    let whole = decode(&bytes, || SINGLE_BYTE).expect("a text");
    assert!(view.text.to_string() == whole.text);
    assert_eq!(view.encoding, SINGLE_BYTE);
}

#[test]
fn only_what_differs_needs_memory() {
    let place = Place::new("changed-memory");
    let text = "line\n".repeat(60_000);
    let new = format!("{text}LINE\n{text}");
    place.write("a.txt", &new);
    let old = Rope::from(format!("{text}line\n{text}").as_str());
    let (memory, left) = memory(16);
    let reader = Reader::new(memory.clone());
    let set = |free: u64| *left.lock().expect("no panic") = free;
    let too_large = |needed: u64, free: u64| Unreadable::TooLarge(Shortage { needed, free });
    let with = |free: u64, encoding: Encoding| {
        set(free);
        compared(&reader, &place, &old, encoding)
    };
    // Five bytes give way to five others, which the history and the text have.
    let refused = with(16, Encoding::Utf8).expect_err("too little");
    assert_eq!(refused, too_large(17, 16));
    let (renewed, lock) = with(17, Encoding::Utf8).expect("enough");
    assert_eq!(lock, None);
    let mut view = TextView::new(old.clone());
    view.renew(renewed);
    assert!(view.text.to_string() == new);
    // One that was in another encoding is read as a whole.
    let whole = new.len() as u64 * 3 / 2;
    let refused = with(whole - 1, Encoding::Utf16Le).expect_err("too little");
    assert_eq!(refused, too_large(whole, whole - 1));
    assert!(with(whole, Encoding::Utf16Le).is_ok());
    // When no line is the same, the lines need more than the read of the file
    // did.
    let other = "OTHER\n".repeat(100_000);
    place.write("a.txt", &other);
    let lines = needed_for(&Difference {
        gone: 0..old.len_bytes(),
        came: 0..other.len(),
    });
    let whole = needed(other.len() as u64);
    let refused = with(whole, Encoding::Utf16Le).expect_err("too little");
    assert_eq!(refused, too_large(lines + whole, 2 * whole));
    assert_eq!(*memory.promised.lock().expect("no panic"), 0);
}

#[test]
fn a_window_can_stop_it_and_a_file_that_gets_shorter_is_in_use() {
    let place = Place::new("changed-held");
    let text = "line\n".repeat(200_000);
    let old = Rope::from(text.as_str());
    place.write("a.txt", format!("{text}more\n"));
    let held = Held::new();
    let reader = Reader::held(Memory::new(|_| None), &held);
    let begin = || {
        let path = place.join("a.txt");
        reader.compare(&path, &old, Encoding::Utf8, SINGLE_BYTE)
    };
    let comparison = begin();
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(held.at() >> 10);
        held.go_on(Ok(()));
    }
    // Four blocks of the text, and then what came behind it.
    assert_eq!(seen, [0, 256, 512, 768, 768]);
    comparison.wait(None);
    assert!(comparison.end().expect("it has ended").is_ok());
    // Dropped, it reads no further block than the one it is at.
    let comparison = begin();
    held.at();
    drop(comparison);
    held.go_on(Ok(()));
    held.assert_end();
    // Another program begins to write the file anew.
    let comparison = begin();
    held.at();
    held.go_on(Ok(()));
    held.at();
    place.write("a.txt", "new\n");
    held.go_on(Ok(()));
    comparison.wait(None);
    let ended = comparison.end().expect("it has ended");
    let failed = ended.expect_err("the file is written");
    assert_eq!(failed, Unreadable::Failed(SystemError::InUse));
    // One that is gone by then tells so.
    let missing = reader.compare(&place.join("b.txt"), &old, Encoding::Utf8, SINGLE_BYTE);
    missing.wait(None);
    let failed = missing.end().expect("ended").expect_err("nothing is there");
    assert_eq!(failed, Unreadable::Failed(SystemError::Missing));
    assert!(START < text.len());
}
