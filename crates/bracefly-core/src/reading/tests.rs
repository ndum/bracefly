//! Tests of reading files beside the windows, and of the memory that they ask
//! for.

mod changed;

use super::{Memory, RESERVE, Reader, STRETCH, Shortage, Unreadable, needed};
use crate::comparing::BLOCK;
use crate::encoding::{Encoding, decode};
use crate::file::{LineEnding, Lock, Opened, ReadError, START, TextFile};
use crate::rope::Rope;
use crate::save::FileStamp;
use crate::system_error::SystemError;
use crate::testing::{Held, Place, Random};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What `reader` finds in the file `name` of `place`.
fn found(reader: &Reader, place: &Place, name: &str) -> Result<super::Found, Unreadable> {
    let path = place.join(name);
    let read = reader.read(&path, Encoding::Windows1252, false);
    let (reading, stamp) = read.expect("a file is there");
    assert_eq!(stamp, FileStamp::of(&path).ok());
    reading.wait(None);
    let found = reading.end().expect("it has ended");
    if let Ok(found) = &found {
        assert_eq!(found.stamp, stamp);
    }
    found
}

/// How most lines of `text` end.
fn most_endings(text: &str) -> LineEnding {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count() - crlf;
    if crlf > lf {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

#[test]
fn a_file_read_block_by_block_is_what_the_rule_makes_of_all_its_bytes() {
    let place = Place::new("reading-same");
    let reader = Reader::default();
    let mut random = Random(0x1234_9B02_5EED_0001);
    let mut kinds = std::collections::HashSet::new();
    for round in 0..120 {
        // Around the lengths where something changes.
        let length = random.pick(&[0, 1, 8, 9, 500, START - 1, START, START + 1, 700_000]);
        let mut bytes: Vec<u8> = Vec::with_capacity(length + 8);
        while bytes.len() < length {
            bytes.extend_from_slice(
                random
                    .pick(&["line\n", "\u{E4}", "\u{1F600} ", "x\r\n"])
                    .as_bytes(),
            );
        }
        // Some have a byte in them that no text has, or one of another
        // encoding.
        if length > 8 {
            let at = random.below(bytes.len());
            match random.below(5) {
                0 => bytes[at] = 0xFF,
                1 => bytes.splice(at..at, [0, 0xFF]).for_each(drop),
                2 => bytes.splice(0..0, *b"\xFF\xFE").for_each(drop),
                _ => {}
            }
        }
        place.write("a.txt", &bytes);
        let found = found(&reader, &place, "a.txt").expect("it is read");
        // A read that the caller waits for goes through the same blocks.
        let at_once = TextFile::read(&place.join("a.txt"));
        if let Some(whole) = decode(&bytes, || Encoding::Windows1252) {
            let at_once = at_once.expect("a text");
            for file in [&found.file, &at_once] {
                assert!(file.text.to_string() == whole.text, "{round}");
                assert_eq!((file.encoding, file.lossy), (whole.encoding, whole.lossy));
                assert_eq!(file.line_ending, most_endings(&whole.text));
            }
            assert_eq!(found.lock, whole.lossy.then_some(Lock::Lossy));
            kinds.insert(format!("{:?} {}", whole.encoding, whole.lossy));
        } else {
            assert!(at_once.is_err(), "{round}");
            assert_eq!(found.lock, Some(Lock::NotText));
            assert!(found.file.text.is_empty());
            kinds.insert("no text".to_owned());
        }
        assert_eq!(found.digest, None);
    }
    assert!(kinds.len() >= 4, "{kinds:?}");
    // Where no file is, that shows at once.
    let read = |name: &str| reader.read(&place.join(name), Encoding::Windows1252, false);
    let is_a = |kind| move |error: io::Error| error.kind() == kind;
    assert!(read("b.txt").is_err_and(is_a(io::ErrorKind::NotFound)));
    std::fs::create_dir(place.join("c.txt")).expect("a folder");
    assert!(read("c.txt").is_err_and(is_a(io::ErrorKind::IsADirectory)));
}

#[test]
fn a_read_tells_how_much_text_it_has() {
    // In UTF-16 the text of such a file has half its bytes.
    let place = Place::new("reading-text");
    let text = "line\n".repeat(80_000);
    let bytes = Encoding::Utf16Le.encode([&*text], text.len());
    place.write("a.txt", bytes.expect("it has them all"));
    let opened = Opened::of(&place.join("a.txt")).expect("it opens");
    let length = opened.length;
    let mut told = Vec::new();
    let file = opened.read(Encoding::Windows1252, |read, text| {
        told.push((read, text as u64));
        Ok::<_, ReadError>(())
    });
    assert!(file.expect("it is read").text.to_string() == text);
    let reads: Vec<u64> = told.iter().map(|told| told.0).collect();
    let (start, block) = (START as u64, BLOCK as u64);
    assert_eq!(reads, [start, start + block, start + 2 * block, length]);
    // Two bytes are the mark.
    assert!(told.iter().all(|&(read, text)| text == (read - 2) / 2));
}

#[test]
fn a_file_is_opened_beside_the_window() {
    let place = Place::new("reading-opened");
    let path = place.join("a.txt");
    let mut held = Held::early();
    let reader = Reader::held(Memory::new(|_| None), &held);
    let begin = |held: &Held, text: &str| {
        place.write("a.txt", text);
        let read = reader.read(&path, Encoding::Windows1252, false);
        let (reading, stamp) = read.expect("a file is there");
        assert_eq!((held.at(), reading.percent()), (0, Some(0)));
        (reading, stamp)
    };
    // Another program writes the file until it can be opened: the stamp is that
    // of what is read, and not that of the moment before.
    let (reading, before) = begin(&held, "old");
    place.write("a.txt", "new and longer");
    held.go_on(Ok(()));
    reading.wait(None);
    let found = reading.end().expect("ended").expect("read");
    assert_eq!(found.file.text.to_string(), "new and longer");
    assert_eq!(found.stamp, FileStamp::of(&path).ok());
    assert_ne!(found.stamp, before);
    // One that the system does not let anybody open says why.
    let (reading, _) = begin(&held, "old");
    held.go_on(Err(io::ErrorKind::PermissionDenied.into()));
    reading.wait(None);
    let failed = reading.end().expect("ended").expect_err("no text");
    assert_eq!(failed, Unreadable::Failed(SystemError::Denied));
    // The same for one that is held against the text that it had.
    let old = Rope::from("old");
    let comparison = reader.compare(&path, &old, Encoding::Utf8, Encoding::Windows1252);
    held.at();
    place.write("a.txt", "newer and longer");
    held.go_on(Ok(()));
    // It is open now, and stands before its first block.
    held.at();
    held.go_on(Ok(()));
    held.open();
    comparison.wait(None);
    let compared = comparison.end().expect("ended").expect("read");
    assert_eq!(compared.stamp, FileStamp::of(&path).ok());
    let held = Held::early();
    let reader = Reader::held(Memory::new(|_| None), &held);
    let comparison = reader.compare(&path, &old, Encoding::Utf8, Encoding::Windows1252);
    held.at();
    held.go_on(Err(io::ErrorKind::ResourceBusy.into()));
    comparison.wait(None);
    let failed = comparison.end().expect("ended").expect_err("no text");
    assert_eq!(failed, Unreadable::Failed(SystemError::InUse));
}

#[test]
fn the_digest_is_that_of_the_text_when_it_is_asked_for() {
    let place = Place::new("reading-digest");
    place.write("a.txt", "a text of some length\n".repeat(20_000));
    let read = Reader::default().read(&place.join("a.txt"), Encoding::Windows1252, true);
    let (reading, _) = read.expect("the file opens");
    reading.wait(None);
    let found = reading.end().expect("ended").expect("read");
    assert_eq!(found.digest, Some(found.file.text.digest()));
}

#[test]
fn a_window_sees_how_far_a_read_is_and_can_stop_it() {
    let place = Place::new("reading-held");
    place.write("a.txt", vec![b'a'; 1 << 20]);
    let held = Held::new();
    let reader = Reader::held(Memory::new(|_| None), &held);
    let read = || {
        let read = reader.read(&place.join("a.txt"), Encoding::Windows1252, false);
        read.expect("the file opens").0
    };
    let reading = read();
    // The first bytes, and then block by block.
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push((held.at() >> 10, reading.percent()));
        held.go_on(Ok(()));
    }
    // How far it is shows once the block is let through.
    let at: Vec<u64> = seen.iter().map(|(at, _)| *at).collect();
    assert_eq!(at, [64, 320, 576, 832, 1024]);
    let percent: Vec<_> = seen.iter().map(|(_, percent)| *percent).collect();
    assert_eq!(percent, [0, 6, 31, 56, 81].map(Some));
    reading.wait(None);
    assert_eq!(reading.percent(), Some(100));
    let found = reading.end().expect("ended").expect("read");
    assert_eq!(found.file.text.len_bytes(), 1 << 20);

    // Dropped, it reads no further block than the one it is at.
    let reading = read();
    held.at();
    drop(reading);
    held.go_on(Ok(()));
    held.assert_end();

    // What goes wrong on the way ends it with the reason.
    let reading = read();
    held.at();
    held.go_on(Err(io::ErrorKind::TimedOut.into()));
    reading.wait(None);
    let failed = reading.end().expect("ended").expect_err("no text");
    assert_eq!(failed, Unreadable::Failed(SystemError::Unreachable));
}

#[test]
fn a_window_waits_a_moment_for_what_it_shows() {
    let since = Instant::now();
    let reader = Reader::default();
    assert_eq!(reader.deadline(since, true), None);
    assert_eq!(reader.deadline(since, false), None);
    let reader = Reader {
        patience: Some(Duration::from_millis(100)),
        ..reader
    };
    let moment = since + Duration::from_millis(100);
    assert_eq!(reader.deadline(since, true), Some(moment));
    assert_eq!(reader.deadline(since, false), Some(since));
    // A file is left alone as long as it took to hold it against its text.
    let now = since + Duration::from_millis(1500);
    let until = since + Duration::from_millis(3000);
    assert_eq!(reader.rest(since, now), Some(until));
    assert_eq!(Reader::default().rest(since, now), None);
}

/// Memory of which `free` bytes are left for texts, and what changes that.
fn memory(free: u64) -> (Memory, Arc<Mutex<u64>>) {
    let left = Arc::new(Mutex::new(free));
    let shown = Arc::clone(&left);
    let memory = Memory::new(move |_| {
        let free = *shown.lock().expect("no panic");
        Some(free + free.min(RESERVE))
    });
    (memory, left)
}

#[test]
fn a_file_that_needs_more_memory_than_there_is_is_not_read() {
    let place = Place::new("reading-memory");
    place.write("a.txt", vec![b'a'; 300_000]);
    let (memory, left) = memory(449_999);
    let reader = Reader::new(memory.clone());
    let shortage = Shortage {
        needed: 450_000,
        free: 449_999,
    };
    let refused = found(&reader, &place, "a.txt").expect_err("too little");
    assert_eq!(refused, Unreadable::TooLarge(shortage));
    *left.lock().expect("no panic") = 450_000;
    assert!(found(&reader, &place, "a.txt").is_ok());
    // A short one gets its memory without the question.
    *left.lock().expect("no panic") = 0;
    place.write("b.txt", vec![b'a'; START - 1]);
    assert!(found(&reader, &place, "b.txt").is_ok());
    place.write("b.txt", vec![b'a'; START]);
    assert!(found(&reader, &place, "b.txt").is_err());
    // Nothing stays promised to reads that are over.
    assert_eq!(*memory.promised.lock().expect("no panic"), 0);
}

#[test]
fn reads_leave_each_other_the_memory_that_they_still_need() {
    let (memory, left) = memory(1000);
    let mut first = memory.promise(600).expect("enough");
    let shortage = Shortage {
        needed: 500,
        free: 400,
    };
    assert_eq!(memory.promise(500).err(), Some(shortage));
    let second = memory.promise(400).expect("just enough");
    // The first one has taken 200 and needs 400 more.
    *left.lock().expect("no panic") = 800;
    assert_eq!(first.renew(400, 200), Ok(()));
    // Another program takes a part of the rest: the numbers are those of the
    // whole text.
    *left.lock().expect("no panic") = 700;
    let shortage = Shortage {
        needed: 600,
        free: 500,
    };
    assert_eq!(first.renew(400, 200), Err(shortage));
    // Once the second one has ended, there is enough again.
    drop(second);
    assert_eq!(first.renew(400, 200), Ok(()));
    drop(first);
    assert!(memory.promise(700).is_ok());
    // The system hears how much is wanted in all, with what others were
    // promised and the reserve: some give more when they are asked.
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&asked);
    let willing = Memory::new(move |wanted| {
        heard.lock().expect("no panic").push(wanted);
        Some(wanted)
    });
    let first = willing.promise(600).expect("given");
    let second = willing.promise(700).expect("given");
    let asked = asked.lock().expect("no panic").clone();
    assert_eq!(asked, [RESERVE + 600, RESERVE + 1300]);
    drop((first, second));
    // The rest of the editor keeps its reserve, or half where there is little.
    for (free, texts) in [
        (2000, 1000),
        (2 * RESERVE, RESERVE),
        (2 * RESERVE + 100, RESERVE + 100),
        (0, 0),
    ] {
        let memory = Memory::new(move |_| Some(free));
        let shortage = Shortage {
            needed: texts + 1,
            free: texts,
        };
        assert!(memory.promise(texts).is_ok(), "{free}");
        assert_eq!(memory.promise(texts + 1).err(), Some(shortage));
    }
    // A system that does not say how much is left stops no read.
    let unknown = Memory::new(|_| None);
    assert!(unknown.promise(u64::MAX).is_ok());
}

#[test]
fn a_read_asks_for_the_memory_of_its_rest_as_it_goes_on() {
    use super::{End, Watched};
    use crate::work::Progress;
    let progress = Progress::default();
    let (memory, left) = memory(needed(4 * STRETCH));
    let promise = memory.promise(needed(4 * STRETCH)).expect("enough");
    let mut watch = Watched::new(4 * STRETCH, promise, &progress);
    let promised = || *memory.promised.lock().expect("no panic");
    let text = |bytes: u64| usize::try_from(bytes).expect("small");
    let mut reached = |read: u64, text: usize| match watch.reached(read, text) {
        Ok(()) => None,
        Err(End::TooLarge(shortage)) => Some(shortage),
        Err(End::NotText | End::Failed(_) | End::Stopped) => panic!("only the memory ends it"),
    };
    assert_eq!(reached(STRETCH - 1, text(STRETCH - 1)), None);
    assert_eq!(promised(), needed(4 * STRETCH));
    // A quarter is read, and the memory for the rest is asked for.
    *left.lock().expect("no panic") = needed(3 * STRETCH);
    assert_eq!(reached(STRETCH, text(STRETCH)), None);
    assert_eq!(promised(), needed(3 * STRETCH));
    // The text turns out to be one and a half times as long as its bytes:
    // what is left does not do for the other half.
    let free = needed(2 * STRETCH);
    *left.lock().expect("no panic") = free;
    let shortage = Shortage {
        needed: needed(3 * STRETCH) + needed(3 * STRETCH),
        free: free + needed(3 * STRETCH),
    };
    assert_eq!(reached(2 * STRETCH, text(3 * STRETCH)), Some(shortage));
    // A file that has grown past its length goes on by a stretch at a time.
    *left.lock().expect("no panic") = needed(STRETCH);
    assert_eq!(reached(5 * STRETCH, text(5 * STRETCH)), None);
    assert_eq!(promised(), needed(STRETCH));
}
