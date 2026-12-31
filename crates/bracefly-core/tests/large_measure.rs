//! A measurement of large texts, very long lines and many cursors, run by hand
//! in a release build:
//!
//! ```text
//! cargo test --release -p bracefly-core --test large_measure -- --ignored --nocapture
//! ```
//!
//! The variable `BRACEFLY_MEGABYTES` says how large the texts are, 100 unless
//! it is set. Each row gives the longest time that the window took at once
//! for an event with the frame after it, and the time until all was there
//! that the event asked for, which can come from a search beside the window.

mod measuring;

use std::time::Instant;

use bracefly_core::file::TextFile;
use bracefly_core::ui::{Command, Event, Key};
use bracefly_core::workspace::Workspace;
use measuring::{bytes_or, followed, key, samples};

/// How large the texts are, in bytes.
fn size() -> usize {
    bytes_or(100)
}

/// Runs `action` with a window that shows `text`, a file `name`, and removes
/// the file.
fn with_text(name: &str, text: &str, action: impl FnOnce(&mut Workspace)) {
    let folder = std::env::temp_dir().join(format!("bracefly-large-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(name);
    std::fs::write(&path, text).expect("the file is written");
    let mut workspace = Workspace::open(std::slice::from_ref(&path)).expect("the file opens");
    let (_, opened) = followed(&mut workspace, &Event::Tick);
    println!();
    println!(
        "{name}: {} bytes, {} lines, there after {opened:.0} ms.",
        text.len(),
        text.lines().count()
    );
    println!();
    println!("| Event | The window at once, ms | Until all was there, ms |");
    println!("|---|---|---|");
    action(&mut workspace);
    drop(workspace);
    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// Prints the times of `events`, the longest ones over all of them.
fn report(workspace: &mut Workspace, label: &str, events: &[Event]) {
    let (mut longest, mut all) = (0.0_f64, 0.0_f64);
    for event in events {
        let times = followed(workspace, event);
        longest = longest.max(times.0);
        all = all.max(times.1);
    }
    println!("| {label} | {longest:.2} | {all:.2} |");
}

const fn command(command: Command) -> [Event; 1] {
    [Event::Command(command)]
}

/// `text` as typed a character at a time.
fn typed(text: &str) -> Vec<Event> {
    let characters = text.chars();
    characters
        .map(|character| Event::Text(character.to_string()))
        .collect()
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_find_in_a_large_text() {
    with_text("samples.txt", &samples(size()), |workspace| {
        for place in ["the start", "the end"] {
            let at_start = place == "the start";
            let to = if at_start { Key::Home } else { Key::End };
            followed(workspace, &key(to, false, true));
            for (query, regex) in [
                ("zqxj", false),
                ("return nothing", false),
                ("function", false),
                ("(?i)errol|warmth|faille", true),
                (r"\w+_\d{9}", true),
            ] {
                followed(workspace, &Event::Command(Command::Find));
                if regex {
                    followed(workspace, &Event::Command(Command::ToggleRegex));
                }
                followed(workspace, &Event::Command(Command::SelectAll));
                followed(workspace, &key(Key::Delete, false, false));
                let label = format!("Find `{}` from {place}, a key", query.replace('|', "\\|"));
                report(workspace, &label, &typed(query));
                if regex {
                    followed(workspace, &Event::Command(Command::ToggleRegex));
                }
                report(workspace, "F3", &command(Command::FindNext));
                report(workspace, "Shift+F3", &command(Command::FindPrevious));
                followed(workspace, &key(Key::Escape, false, false));
                followed(workspace, &key(to, false, true));
            }
        }
    });
}

/// The events of a person at the end and at the start of a very long line.
fn go_along_a_line(workspace: &mut Workspace) {
    for (place, to) in [("the start", Key::Home), ("the end", Key::End)] {
        report(
            workspace,
            &format!("Ctrl to {place}"),
            &[key(to, false, true)],
        );
        report(workspace, "a frame there", &[Event::Tick]);
        report(workspace, "a character typed", &typed("xyz"));
        report(workspace, "Undo", &command(Command::Undo));
        report(workspace, "Left", &[key(Key::Left, false, false)]);
        report(workspace, "Left by a word", &[key(Key::Left, false, true)]);
        report(workspace, "Up", &[key(Key::Up, false, false)]);
        report(workspace, "Home", &[key(Key::Home, false, false)]);
        report(workspace, "End", &[key(Key::End, false, false)]);
    }
    for column in ["1", "999999999999"] {
        followed(workspace, &Event::Command(Command::GoToLine));
        let label = format!("Go to Line 1:{column}");
        report(
            workspace,
            &format!("{label}, a key"),
            &typed(&format!("1:{column}")),
        );
        report(workspace, &label, &[key(Key::Enter, false, false)]);
    }
}

/// A line of JSON whose keys begin with `name`.
fn entries(name: &str) -> String {
    (0..size() / 52)
        .map(|n| format!("{{\"{name}{n:08}\":\"value {n:08}\",\"on\":[true,null]}},"))
        .collect()
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_a_very_long_line() {
    let plain = entries("key");
    with_text("plain.json", &plain, go_along_a_line);
    with_text("umlauts.json", &entries("schl\u{FC}"), go_along_a_line);
    with_text("wrapped.txt", &plain, go_along_a_line);
    // Characters of two cells, which are gone over one by one.
    with_text("wide.json", &entries("\u{503C}"), go_along_a_line);
}

/// Every chunk of a file is counted when it is read.
#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_reading() {
    let path = std::env::temp_dir().join(format!("bracefly-reading-{}.txt", std::process::id()));
    println!("| Text | Bytes | Shortest of 15, ms | Middle one, ms |");
    println!("|---|---|---|---|");
    for (name, text) in [
        ("samples", samples(size())),
        ("one plain line", entries("key")),
        ("one line with umlauts", entries("schl\u{FC}")),
        ("one line with wide characters", entries("\u{503C}")),
        ("one line of umlauts", "\u{FC}".repeat(size() / 2)),
    ] {
        std::fs::write(&path, &text).expect("the file is written");
        let mut times: Vec<f64> = (0..16)
            .map(|_| {
                let start = Instant::now();
                let file = TextFile::read(&path).expect("the file is read");
                let time = start.elapsed().as_secs_f64() * 1000.0;
                drop(file);
                time
            })
            .collect();
        // The system looks at a new file when it is read first.
        times.remove(0);
        times.sort_unstable_by(f64::total_cmp);
        println!(
            "| {name} | {} | {:.1} | {:.1} |",
            text.len(),
            times[0],
            times[7]
        );
    }
    std::fs::remove_file(&path).expect("the file is removed");
}

/// What a person does with a cursor in every second line.
fn work_at_many_cursors(workspace: &mut Workspace) {
    followed(workspace, &key(Key::Right, true, false));
    let all = command(Command::SelectAllOccurrences);
    report(workspace, "Select All Occurrences", &all);
    report(workspace, "a frame", &[Event::Tick]);
    report(workspace, "a character typed", &typed("a"));
    report(workspace, "two more", &typed("bc"));
    report(workspace, "a bracket typed", &typed("("));
    report(workspace, "Backspace", &[key(Key::Backspace, false, false)]);
    report(workspace, "Right", &[key(Key::Right, false, false)]);
    let word = [key(Key::Right, true, true)];
    report(workspace, "Shift+Right by a word", &word);
    report(workspace, "Enter", &[key(Key::Enter, false, false)]);
    for (name, change) in [
        ("Duplicate Line", Command::DuplicateLine),
        ("Toggle Line Comment", Command::CommentLine),
        ("Move Line Down", Command::MoveLineDown),
    ] {
        report(workspace, name, &command(change));
    }
    report(workspace, "Indent", &[key(Key::Tab, false, false)]);
    report(workspace, "Unindent", &[key(Key::Tab, true, false)]);
    for (name, change) in [
        ("Delete Line", Command::DeleteLine),
        ("Undo", Command::Undo),
        ("Undo again", Command::Undo),
        ("Redo", Command::Redo),
        ("Add Cursor Below", Command::AddCursorBelow),
        ("Add Cursor Above", Command::AddCursorAbove),
    ] {
        report(workspace, name, &command(change));
    }
    report(workspace, "Escape", &[key(Key::Escape, false, false)]);
}

/// The numbers of cursors: 1,000, 10,000 and 100,000, or the one that the
/// variable `BRACEFLY_CURSORS` names.
#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_many_cursors() {
    let wanted = std::env::var("BRACEFLY_CURSORS").ok();
    let wanted = wanted.and_then(|text| text.parse().ok());
    let counts = wanted.map_or(vec![1_000, 10_000, 100_000], |count: usize| vec![count]);
    for count in counts {
        for (extension, lines) in [
            ("txt", "x and more\nanother line\n"),
            ("rs", "x(\"and\", 1); // more\nlet y = 'a';\n"),
        ] {
            let name = format!("cursors-{count}.{extension}");
            with_text(&name, &lines.repeat(count), work_at_many_cursors);
        }
    }
}
