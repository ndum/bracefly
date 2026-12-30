//! A measurement of the search bar, run by hand in a release
//! build:
//!
//! ```text
//! cargo test --release -p bracefly-core --test search_measure -- --ignored --nocapture
//! ```
//!
//! An integration test links the library as the program does, so the rope has
//! the leaves of 1 KB that the program uses (the unit tests use 64 bytes). The
//! lexers' samples, those of all languages one after the other, are repeated to
//! just under 20 MB, written to a temporary file and opened in a window of 1920
//! by 1080 pixels, as the program opens a file. Each time is the handling of
//! one event and the frame after it, which is what a key costs: Find, every key
//! of a query typed into the field, steps with F3, a key typed into the text
//! while the bar is open, and the same key without the bar. The matches of a
//! large text are found beside the window: a second time says when they were
//! there. The box at the top is measured in the same way: Go to Line, also in a
//! text of one line, Back and Forward, and the lists with 200,000 files in the
//! folder.

mod measuring;

use std::sync::Arc;
use std::time::Instant;

use bracefly_core::ui::{App, Command, Event, Key, Listing, Modifiers, MouseAction};
use bracefly_core::workspace::Workspace;
use measuring::{Still, bytes_or, followed, key, samples, timed, timed_on, window};

/// Types `query` into the field a key at a time and reports the slowest key
/// and the mean of all, once for the window and once for the matches.
fn type_query(workspace: &mut Workspace, label: &str, query: &str) {
    followed(workspace, &Event::Command(Command::SelectAll));
    let keys = query.chars();
    let (window, found): (Vec<f64>, Vec<f64>) = keys
        .map(|character| followed(workspace, &Event::Text(character.to_string())))
        .unzip();
    let [(slowest, mean), (last, mean_there)] =
        [slowest_and_mean(&window), slowest_and_mean(&found)];
    println!(
        "| {label} | {} | {slowest:.2} | {mean:.2} | {last:.2} | {mean_there:.2} |",
        window.len(),
    );
}

fn slowest_and_mean(times: &[f64]) -> (f64, f64) {
    let slowest = times.iter().copied().fold(0.0, f64::max);
    #[expect(clippy::cast_precision_loss, reason = "a few times")]
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    (slowest, mean)
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_search_bar() {
    let text = samples(20_000_000);
    let path = std::env::temp_dir().join(format!("bracefly-search-{}.txt", std::process::id()));
    std::fs::write(&path, &text).expect("the file is written");
    let lines = text.lines().count();
    println!("Text: {} bytes, {lines} lines.", text.len());
    // What opening the file costs, part by part. The first read of a file
    // just written can take much longer on Windows, as the system looks at
    // the new file; the second read shows what the editor costs.
    let start = Instant::now();
    let file = bracefly_core::file::TextFile::read(&path).expect("the file is read");
    let read = start.elapsed().as_secs_f64() * 1000.0;
    drop(file);
    let start = Instant::now();
    let view = bracefly_core::view::TextView::open(path.clone()).expect("the file opens");
    let view_time = start.elapsed().as_secs_f64() * 1000.0;
    drop(view);
    let start = Instant::now();
    let mut workspace = Workspace::open(std::slice::from_ref(&path)).expect("the file opens");
    let open = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    workspace.frame(&window());
    let first = start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "Reading the file: {read:.1} ms; its view: {view_time:.1} ms; the window: {open:.1} ms; \
         the first frame: {first:.1} ms."
    );
    println!();
    println!(
        "Find (the bar opens, empty): {:.2} ms.",
        timed(&mut workspace, &Event::Command(Command::Find))
    );
    println!();
    println!(
        "| Query typed into the field | Keys | Slowest key ms | Mean ms | Slowest until found ms \
         | Mean ms |"
    );
    println!("|---|---|---|---|---|---|");
    type_query(&mut workspace, "function (11,932 matches)", "function");
    type_query(&mut workspace, "zqxj (none)", "zqxj");
    type_query(&mut workspace, "TODO (none)", "TODO");
    type_query(&mut workspace, "the (many)", "the");
    timed(&mut workspace, &Event::Command(Command::ToggleRegex));
    type_query(&mut workspace, "regex fn\\s+\\w+", "fn\\s+\\w+");
    type_query(&mut workspace, "regex \\w+", "\\w+");
    type_query(
        &mut workspace,
        "regex (?i)error|warning|fail (none)",
        "(?i)error|warning|fail",
    );
    timed(&mut workspace, &Event::Command(Command::ToggleRegex));
    type_query(&mut workspace, "fn main", "fn main");
    println!();
    let steps: Vec<f64> = (0..20)
        .map(|_| followed(&mut workspace, &Event::Command(Command::FindNext)).1)
        .collect();
    println!(
        "F3 with \"fn main\": slowest {:.2} ms, mean {:.2} ms over 20 steps.",
        steps.iter().copied().fold(0.0, f64::max),
        steps.iter().sum::<f64>() / 20.0
    );
    let back: Vec<f64> = (0..20)
        .map(|_| followed(&mut workspace, &Event::Command(Command::FindPrevious)).1)
        .collect();
    println!(
        "Shift+F3: slowest {:.2} ms, mean {:.2} ms over 20 steps.",
        back.iter().copied().fold(0.0, f64::max),
        back.iter().sum::<f64>() / 20.0
    );
    println!();
    // Keys in the text with the bar open: the matches are found again after
    // every change. The worst query searches the whole text without a match.
    timed(&mut workspace, &Event::Command(Command::ToggleRegex));
    type_query(
        &mut workspace,
        "regex (?i)error|warning|fail (none)",
        "(?i)error|warning|fail",
    );
    let press = Event::Mouse {
        action: MouseAction::Press { clicks: 1 },
        x: 900.0,
        y: 600.0,
        modifiers: Modifiers::default(),
    };
    timed(&mut workspace, &press);
    timed(
        &mut workspace,
        &Event::Mouse {
            action: MouseAction::Release,
            x: 900.0,
            y: 600.0,
            modifiers: Modifiers::default(),
        },
    );
    let typing = |workspace: &mut Workspace| -> (f64, f64) {
        let times: Vec<f64> = "abcdefghijklmnopqrst"
            .chars()
            .map(|character| timed(workspace, &Event::Text(character.to_string())))
            .collect();
        (
            times.iter().copied().fold(0.0, f64::max),
            times.iter().sum::<f64>() / 20.0,
        )
    };
    let (slowest, mean) = typing(&mut workspace);
    println!(
        "A key in the text, bar open with the regex above: slowest {slowest:.2} ms, mean {mean:.2} ms."
    );
    // The pause after the typing: the matches are found again once.
    std::thread::sleep(std::time::Duration::from_millis(120));
    let (window, found) = followed(&mut workspace, &Event::Tick);
    println!(
        "After the pause the matches are found again: {window:.2} ms for the window, {found:.2} ms \
         until they were there."
    );
    timed(&mut workspace, &Event::Command(Command::ToggleRegex));
    timed(&mut workspace, &Event::Command(Command::Find));
    type_query(&mut workspace, "function", "function");
    timed(&mut workspace, &press);
    let (slowest, mean) = typing(&mut workspace);
    println!(
        "A key in the text, bar open with \"function\": slowest {slowest:.2} ms, mean {mean:.2} ms."
    );
    // A selection that is no match: every frame asks whether it is one.
    for query in ["zqxj", "(?s).*x"] {
        timed(&mut workspace, &Event::Command(Command::Find));
        let regex = query != "zqxj";
        if regex {
            timed(&mut workspace, &Event::Command(Command::ToggleRegex));
        }
        fill(&mut workspace, query);
        timed(&mut workspace, &press);
        timed(&mut workspace, &key(Key::Right, true, false));
        let frame = (0..5)
            .map(|_| timed(&mut workspace, &Event::Tick))
            .fold(0.0, f64::max);
        println!("A frame with a selection that is no match of {query}: {frame:.2} ms.");
    }
    timed(&mut workspace, &key(Key::Escape, false, false));
    let (slowest, mean) = typing(&mut workspace);
    println!("A key in the text without the bar: slowest {slowest:.2} ms, mean {mean:.2} ms.");
    std::fs::remove_file(&path).expect("the file is removed");
}

/// Types `text` into the field that has the keys, as pasted at once.
fn fill(workspace: &mut Workspace, text: &str) {
    timed(workspace, &Event::Command(Command::SelectAll));
    followed(workspace, &Event::Text(text.to_owned()));
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_replace() {
    let text = samples(bytes_or(20));
    let path = std::env::temp_dir().join(format!("bracefly-replace-{}.txt", std::process::id()));
    std::fs::write(&path, &text).expect("the file is written");
    println!("Text: {} bytes.", text.len());
    println!();
    println!("Each time is that of the window at once / until all was there, in ms.");
    println!();
    println!("| Query | Replacement | Replace one | Replace All | Undo | Redo |");
    println!("|---|---|---|---|---|---|");
    for (query, replacement, regex) in [
        ("function", "fn", false),
        ("zqxj", "x", false),
        ("e", "E", false),
        (r"(\w+)\s*=\s*(\d+)", "$2 = $1", true),
        (r"\w+", r"\u$0", true),
        ("$", ";", true),
    ] {
        let mut workspace = Workspace::open(std::slice::from_ref(&path)).expect("the file opens");
        timed(&mut workspace, &Event::Command(Command::Replace));
        if regex {
            timed(&mut workspace, &Event::Command(Command::ToggleRegex));
        }
        fill(&mut workspace, query);
        timed(&mut workspace, &key(Key::Tab, false, false));
        fill(&mut workspace, replacement);
        followed(&mut workspace, &Event::Tick);
        let mut command = |command, times: usize| {
            let events = (0..times).map(|_| followed(&mut workspace, &Event::Command(command)));
            let slowest =
                |one: (f64, f64), other: (f64, f64)| (one.0.max(other.0), one.1.max(other.1));
            let (window, there) = events.fold((0.0, 0.0), slowest);
            format!("{window:.1} / {there:.1}")
        };
        println!(
            "| `{}` | `{replacement}` | {} | {} | {} | {} |",
            query.replace('|', "\\|"),
            command(Command::ReplaceMatch, 20),
            command(Command::ReplaceAll, 1),
            command(Command::Undo, 1),
            command(Command::Redo, 1),
        );
    }
    std::fs::remove_file(&path).expect("the file is removed");
}

/// The slowest and the mean of `times`, for a row of a table.
fn row(times: &[f64]) -> String {
    let slowest = times.iter().copied().fold(0.0, f64::max);
    #[expect(clippy::cast_precision_loss, reason = "a few times")]
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    format!("{} | {slowest:.2} | {mean:.2}", times.len())
}

/// Goes to `places`, each typed into the box a key at a time, then back and
/// forward again, and prints a table.
fn go_to_lines(workspace: &mut Workspace, places: &[String]) {
    let (mut opened, mut typed, mut taken) = (Vec::new(), Vec::new(), Vec::new());
    let mut frames = Vec::new();
    for place in places {
        opened.push(timed(workspace, &Event::Command(Command::GoToLine)));
        for character in place.chars() {
            typed.push(timed(workspace, &Event::Text(character.to_string())));
        }
        taken.push(timed(workspace, &key(Key::Enter, false, false)));
        frames.push(timed(workspace, &Event::Tick));
    }
    let mut travel = |command: Command| -> Vec<f64> {
        let times = places.iter();
        times
            .map(|_| timed(workspace, &Event::Command(command)))
            .collect()
    };
    let (back, forward) = (travel(Command::Back), travel(Command::Forward));
    println!("| Action | Times | Slowest ms | Mean ms |");
    println!("|---|---|---|---|");
    for (name, times) in [
        ("Go to Line opens", opened),
        ("a key in its field", typed),
        ("Enter", taken),
        ("a frame there without the box", frames),
        ("Back", back),
        ("Forward", forward),
    ] {
        println!("| {name} | {} |", row(&times));
    }
    println!();
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_go_to_line_and_the_jumps() {
    let path = std::env::temp_dir().join(format!("bracefly-lines-{}.txt", std::process::id()));
    let text = samples(20_000_000);
    let lines = text.lines().count();
    std::fs::write(&path, &text).expect("the file is written");
    println!("Text: {} bytes, {lines} lines.", text.len());
    let mut workspace = Workspace::open(std::slice::from_ref(&path)).expect("the file opens");
    timed(&mut workspace, &Event::Tick);
    // Fifty lines over the whole text, in no order.
    let places: Vec<String> = (1..=50)
        .map(|index| format!("{}:9", index * 7_919_993 % lines + 1))
        .collect();
    go_to_lines(&mut workspace, &places);
    let text = "0123456789".repeat(2_000_000);
    std::fs::write(&path, &text).expect("the file is written");
    println!("One line of {} bytes.", text.len());
    let mut workspace = Workspace::open(std::slice::from_ref(&path)).expect("the file opens");
    timed(&mut workspace, &Event::Tick);
    let columns: Vec<String> = (1..=3)
        .map(|index| format!("1:{}", index * 7_919_993 % 20_000_000 + 1))
        .collect();
    go_to_lines(&mut workspace, &columns);
    std::fs::remove_file(&path).expect("the file is removed");
}

/// The lists of the box, with the files of a large folder.
#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_the_lists() {
    const WORDS: [&str; 12] = [
        "button",
        "client",
        "config",
        "editor",
        "index",
        "layout",
        "model",
        "parser",
        "render",
        "server",
        "storage",
        "workspace",
    ];
    let files: Vec<String> = (0..200_000)
        .map(|index| {
            let word = |step: usize| WORDS[index / step % WORDS.len()];
            format!(
                "packages/{}/src/{}/{}_{}_{index}.ts",
                word(20_736),
                word(1_728),
                word(12),
                word(1)
            )
        })
        .collect();
    println!("A folder with {} files.", files.len());
    println!();
    println!(
        "| Box and query | Keys | Slowest key ms | Mean ms | Slowest until found ms | Mean ms |"
    );
    println!("|---|---|---|---|---|---|");
    let files = Arc::new(files);
    let folder = std::env::temp_dir().join(format!("bracefly-lists-{}", std::process::id()));
    std::fs::create_dir(&folder).expect("a folder");
    let mut workspace = Workspace::open(std::slice::from_ref(&folder)).expect("the folder opens");
    let mut arrivals = Vec::new();
    for (command, name) in [
        (Command::QuickOpen, "Go to File"),
        (Command::SearchEverywhere, "Search Everywhere"),
    ] {
        // The gathering finds nothing in the empty folder; its number makes
        // the files the ones that the window waits for.
        let mut platform = Still::default();
        timed_on(&mut workspace, &Event::Command(command), &mut platform);
        let gathered = platform.task.and_then(|task| task());
        let Some(Event::Listed(listing)) = gathered else {
            panic!("a gathering: {gathered:?}");
        };
        let files = Arc::clone(&files);
        let listing = Listing { files, ..listing };
        arrivals.push(timed(&mut workspace, &Event::Listed(listing)));
        for query in ["e", "button", "editor/render", "wsp", "line", "zzz"] {
            type_query(&mut workspace, &format!("{name}: {query}"), query);
        }
        timed(&mut workspace, &key(Key::Escape, false, false));
    }
    let opened = timed(&mut workspace, &Event::Command(Command::CommandPalette));
    type_query(&mut workspace, "Command Palette: line", "line");
    println!();
    println!(
        "The files arrive: {:.2} ms in Go to File, {:.2} ms in Search Everywhere. The palette \
         opens in {opened:.2} ms.",
        arrivals[0], arrivals[1]
    );
    std::fs::remove_dir(&folder).expect("the folder is removed");
}
