//! Tests of the page with the earlier states of a file and of what the windows
//! bring into the local history: saves, changes of other programs, Save As, a
//! replacing in files, and another name.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use super::layout::Layout;
use super::{Chosen, LONGEST, Page, Version};
use crate::chronicle::{Former, Refusal, millis};
use crate::file::Lock;
use crate::frame::{Color, Frame, Glyph, Quad, Rect, Viewport};
use crate::leveled::Columns;
use crate::rope::Rope;
use crate::testing::{Place, glyphs_of, quads_of, turn};
use crate::ui::{App, Command, Event, Key, Language, MouseAction};
use crate::view::{Choices, Reformed};
use crate::workspace::Keys;
use crate::workspace::describing_tests::described;
use crate::workspace::driven::{
    Driven, FILE, close_at_once, crash, folder, hold, numbered, rows_of, started, whole_window,
    window,
};
use crate::workspace::sides::Side;

/// A program in its present state, and as it was before.
const NOW: &str = "use std::fs;\n\nfn one() {\n    a();\n}\n\nfn two() {\n    b();\n}\n";
const BEFORE: &str =
    "use std::fs;\n\nfn one() {\n    c();\n}\n\nfn zero() {}\n\nfn two() {\n    b();\n}\n";
const FIRST: &str = "use std::fs;\n";

/// A window with a session, so that it has a history, the folder `app` and its
/// file `a.rs` in a tab. `settings` is the settings file.
fn window_with(test: &str, settings: &str) -> (Place, Driven) {
    let files = [("app/a.rs", NOW), ("app/b.txt", "b\n"), (FILE, settings)];
    let place = folder(&format!("earlier-{test}"), &files);
    was_written_before(&place, "app/a.rs");
    was_written_before(&place, "app/b.txt");
    let driven = start(&place, &["app", "app/a.rs"]);
    (place, driven)
}

/// Gives the file `name` a time two hours ago, as if nobody had written it since.
fn was_written_before(place: &Place, name: &str) {
    let file = std::fs::File::options().write(true).open(place.join(name));
    let changed = file.and_then(|file| file.set_modified(ago(7_200)));
    changed.expect("another time");
}

/// The only window of an editor that starts with these paths.
fn start(place: &Place, paths: &[&str]) -> Driven {
    let paths: Vec<_> = paths.iter().map(|path| place.join(path)).collect();
    let session = Some(place.join("own/session.toml"));
    let mut windows = started(place, session, &paths, Language::English);
    let mut driven = windows.remove(0);
    driven.workspace.follow_readings();
    driven
}

/// The moment so many seconds ago.
fn ago(seconds: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(seconds)
}

/// Puts `text` into the history of the file `name` as what it had from so many
/// seconds ago on.
fn had(driven: &Driven, place: &Place, name: &str, texts: &[(&str, u64)]) {
    let chronicle = driven.workspace.editor.borrow().chronicle.clone();
    let texts: Vec<_> = { texts.iter() }
        .map(|(text, age)| Former {
            text: Rope::from(*text),
            since: ago(*age),
            is_own: true,
        })
        .collect();
    chronicle.keep(&place.join(name), &texts);
}

/// The texts in the history of the file `name`, the latest first.
fn kept(driven: &Driven, place: &Place, name: &str) -> Vec<String> {
    let states = driven
        .workspace
        .editor
        .borrow()
        .chronicle
        .states(&place.join(name));
    let text = |state: &crate::chronicle::State| state.text().expect("a state").to_string();
    states.iter().map(text).collect()
}

/// Since when the file had the text of `chosen`, a state of the local history.
fn since(chosen: &Chosen) -> i64 {
    match chosen.version_before {
        Version::State(at) => at,
        _ => panic!("no state"),
    }
}

/// The page on the active side.
fn page(driven: &Driven) -> &Page {
    let side = driven.workspace.tabs.side();
    driven.workspace.earlier_on(side).expect("the page")
}

/// Where its parts lie.
fn layout(driven: &Driven) -> Layout {
    let islands = driven.workspace.islands(&driven.window.expect("a window"));
    let island = driven.workspace.active_island(&islands);
    let (_, view) = driven.workspace.area_below_bars(&island);
    page(driven).layout(&view, Language::English)
}

fn frame(driven: &mut Driven) -> Frame {
    driven
        .workspace
        .frame(&driven.window.unwrap_or_else(whole_window))
}

/// The rows of text in the part of the window from `left` to `right`, below the
/// tabs.
fn shown(driven: &mut Driven, left: f32, right: f32) -> Vec<String> {
    let glyphs = glyphs_of(&frame(driven));
    let own = glyphs.iter().filter(|glyph| {
        (left..right).contains(&glyph.x) && (28.0..780.0).contains(&glyph.baseline)
    });
    rows_of(own)
}

/// A window wide enough for two columns beside the tree of 256 pixels.
fn wide() -> Viewport {
    Viewport {
        width: 256 + 1000,
        ..whole_window()
    }
}

/// The page of `a.rs` with two states, in a wide window.
fn two_states(test: &str) -> (Place, Driven) {
    let (place, mut driven) = window_with(test, "");
    had(
        &driven,
        &place,
        "app/a.rs",
        &[(FIRST, 3 * 86_400), (BEFORE, 4_000)],
    );
    driven.window = Some(wide());
    assert!(driven.run(Command::FileHistory));
    (place, driven)
}

/// The point of the window with the button or the arrow that shows `sign`, the
/// one with the number `index` from the top.
fn on_sign(driven: &mut Driven, sign: char, index: usize) -> (f32, f32) {
    let mut own: Vec<Glyph> = glyphs_of(&frame(driven))
        .into_iter()
        .filter(|glyph| glyph.character == sign && glyph.x > 256.0 && glyph.baseline > 28.0)
        .collect();
    own.sort_by(|one, other| one.baseline.total_cmp(&other.baseline));
    (own[index].x + 3.0, own[index].baseline - 3.0)
}

#[test]
fn the_page_shows_the_times_and_both_texts_level() {
    let (_place, mut driven) = two_states("page");
    assert_eq!(driven.row(), ["a.rs", "[Local History: a.rs]"]);
    // The status bar names the file.
    let below = glyphs_of(&frame(&mut driven)).into_iter();
    let below: Vec<Glyph> = below.filter(|glyph| glyph.baseline > 785.0).collect();
    assert_eq!(rows_of(below.iter()), ["a.rs"]);
    // The latest state is chosen, and its places are counted.
    let times = shown(&mut driven, 256.0, 256.0 + 188.0);
    assert_eq!(times.len(), 4, "{times:?}");
    assert!(times[1].ends_with("+10"), "{times:?}");
    let head = shown(&mut driven, 256.0 + 188.0, 256.0 + 1000.0);
    assert_eq!(head[0], "↑ ↓ 2 differences Restore This Version");
    assert!(
        head[1].contains(':') && head[1].ends_with("Current"),
        "{head:?}"
    );
    // Both texts have their lines level, the old one with one more function.
    let half = 256.0 + 189.0 + ((811.0 - 30.0f32) / 2.0).floor();
    let old = shown(&mut driven, 256.0 + 189.0, half);
    let new = shown(&mut driven, half + 30.0, 256.0 + 1000.0);
    let old: Vec<&str> = old[2..].iter().map(String::as_str).collect();
    let new: Vec<&str> = new[2..].iter().map(String::as_str).collect();
    assert_eq!(
        old[..5],
        ["1 use std::fs;", "2", "3 fn one() {", "4 c();", "5 }"]
    );
    assert_eq!(
        new[..5],
        ["1 use std::fs;", "2", "3 fn one() {", "4 a();", "5 }"]
    );
    assert_eq!(old[6..9], ["7 fn zero() {}", "8", "9 fn two() {"]);
    // The rows without a line of the present text have no number.
    assert_eq!(new[6..8], ["7 fn two() {", "8 b();"]);
    // What went is red, what came green, and the words that differ stronger.
    let palette = window().palette();
    let quads = quads_of(&frame(&mut driven));
    let grounds = |color: Color| -> Vec<Rect> {
        let own = quads.iter().filter(|quad: &&Quad| quad.color == color);
        own.map(|quad| quad.rect).collect()
    };
    let (gone, came) = (grounds(palette.gone), grounds(palette.came));
    assert_eq!((gone.len(), came.len()), (3, 1));
    assert_eq!(grounds(palette.no_line).len(), 2);
    assert_eq!(gone[0].y, came[0].y);
    assert_eq!(
        (gone[0].x, gone[0].x + gone[0].width),
        (256.0 + 189.0, half)
    );
    assert_eq!(
        (came[0].x, came[0].x + came[0].width),
        (half + 30.0, 256.0 + 1000.0)
    );
    let words = [palette.gone_word, palette.came_word].map(|color| grounds(color)[0]);
    assert_eq!(
        words.map(|word| (word.y, word.width)),
        [(gone[0].y, 8.0); 2]
    );
    // The bar shows at which place the keys are.
    let bars = grounds(palette.rail_mark);
    assert_eq!(bars.len(), 1);
    assert_eq!((bars[0].y, bars[0].x), (gone[0].y, 256.0 + 189.0));
}

#[test]
fn a_narrow_page_has_one_column() {
    let (_place, mut driven) = two_states("narrow");
    driven.window = Some(Viewport {
        width: 256 + 700,
        ..whole_window()
    });
    driven.send(&Event::Tick);
    let rows = shown(&mut driven, 256.0 + 151.0, 256.0 + 700.0);
    assert!(rows[1].ends_with(" \u{2192} Current"), "{rows:?}");
    let expected = [
        "1 1 use std::fs;",
        "2 2",
        "3 3 fn one() {",
        "4 \u{2212} c(); \u{BB}",
        "4 + a();",
        "5 5 }",
        "6 6",
        "7 \u{2212} fn zero() {} \u{BB}",
        "8 \u{2212}",
        "9 7 fn two() {",
    ];
    assert_eq!(rows[2..12], expected);
    // From 960 pixels on there are two.
    for (width, columns) in [(959, Columns::One), (960, Columns::Two)] {
        driven.window = Some(Viewport {
            width: 256 + width,
            ..whole_window()
        });
        driven.send(&Event::Tick);
        assert_eq!(layout(&driven).columns, columns, "{width}");
    }
}

/// The name of a button is cut where it has little room. One in which nothing of it had
/// room would only be a box.
#[test]
fn the_button_for_the_whole_text_shows_its_name_or_is_not_there() {
    let (_place, mut driven) = two_states("button");
    let mut widths = Vec::new();
    for width in (420..1000).step_by(4) {
        driven.window = Some(Viewport {
            width,
            ..whole_window()
        });
        driven.send(&Event::Tick);
        // This looks at the names of all buttons as well.
        let window = driven.window.expect("a window");
        let told = described(&mut driven.workspace, &window);
        let mut nodes = told.nodes().iter();
        let button = nodes.find(|node| node.part.name == "Restore This Version");
        widths.push(button.map(|button| button.part.rect.width));
    }
    let first = widths.iter().position(Option::is_some).expect("one");
    assert!(first > 0 && widths[first..].iter().all(Option::is_some));
    let widths: Vec<f32> = widths.into_iter().flatten().collect();
    assert!(widths.is_sorted() && widths[0] < widths[widths.len() - 1]);
}

#[test]
fn a_place_comes_back_with_its_arrow_and_undo_takes_that_back() {
    let (place, mut driven) = two_states("back");
    let text = |driven: &Driven| {
        let tab = &driven.workspace.tabs[0];
        tab.doc().view.text.to_string()
    };
    // Each arrow has a name.
    described(&mut driven.workspace, &whole_window());
    // The second arrow brings back the function that is gone.
    let at = on_sign(&mut driven, '\u{BB}', 1);
    driven.click(at.0, at.1);
    let one = BEFORE.replace("c();", "a();");
    assert_eq!(text(&driven), one);
    assert_eq!(
        page(&driven).chosen.as_ref().expect("a state").both.count(),
        1
    );
    assert!(driven.workspace.tabs[0].doc().view.modified);
    // Undo and Redo work here as in the text.
    driven.run(Command::Undo);
    assert_eq!(text(&driven), NOW);
    assert_eq!(
        page(&driven).chosen.as_ref().expect("a state").both.count(),
        2
    );
    driven.run(Command::Redo);
    assert_eq!(text(&driven), one);
    // The rest comes with the button, and then nothing is left to bring back.
    let at = on_sign(&mut driven, 'V', 0);
    driven.click(at.0, at.1);
    assert_eq!(text(&driven), BEFORE);
    let head = shown(&mut driven, 256.0 + 188.0, 256.0 + 1000.0);
    assert!(head[0].contains("No differences"), "{head:?}");
    driven.click(at.0, at.1);
    assert_eq!(text(&driven), BEFORE);
    // It is saved like every change.
    driven.a_second_passes();
    let saved = std::fs::read_to_string(place.join("app/a.rs")).expect("the file");
    assert_eq!(saved, BEFORE);
}

#[test]
fn a_locked_file_gets_nothing_back() {
    let (_place, mut driven) = two_states("locked");
    driven.workspace.tabs[0].doc_mut().lock = Some(Lock::Protected);
    let at = on_sign(&mut driven, '\u{BB}', 0);
    driven.click(at.0, at.1);
    driven.key(Key::Enter);
    driven.run(Command::Undo);
    let doc = driven.workspace.tabs[0].doc();
    assert_eq!(doc.view.text.to_string(), NOW);
    // The tab of the file tells why.
    assert!(doc.refused);
}

#[test]
fn the_keys_go_through_times_and_places() {
    let (_place, mut driven) = two_states("keys");
    let at = |driven: &Driven| {
        (
            page(driven).chosen_entry().expect("a time"),
            page(driven).place,
        )
    };
    assert_eq!(at(&driven), (0, 0));
    // F7 is that of the debugger, which the page turns into its own.
    let f7 = |driven: &mut Driven, shift: bool| {
        let command = if shift {
            Command::PreviousDifference
        } else {
            Command::StepInto
        };
        let command = driven.workspace.of_shortcut(command, true);
        driven.run(command.expect("a command"))
    };
    // From the last place on it goes to the first one, and back.
    assert!(f7(&mut driven, false));
    assert_eq!(at(&driven), (0, 1));
    f7(&mut driven, false);
    assert_eq!(at(&driven), (0, 0));
    f7(&mut driven, true);
    assert_eq!(at(&driven), (0, 1));
    // The buttons do the same.
    let next = on_sign(&mut driven, '\u{2193}', 0);
    driven.click(next.0, next.1);
    assert_eq!(at(&driven), (0, 0));
    let previous = on_sign(&mut driven, '\u{2191}', 0);
    driven.click(previous.0, previous.1);
    assert_eq!(at(&driven), (0, 1));
    // Another time begins with its first place.
    driven.key(Key::Down);
    assert_eq!(at(&driven), (1, 0));
    assert!(!driven.key(Key::Down));
    driven.key(Key::Up);
    assert_eq!(at(&driven), (0, 0));
    assert!(!driven.key(Key::Up));
    // Enter brings the place back.
    f7(&mut driven, false);
    driven.key(Key::Enter);
    let text = driven.workspace.tabs[0].doc().view.text.to_string();
    assert_eq!(text, BEFORE.replace("c();", "a();"));
    // What is typed goes nowhere.
    driven.typed("x");
    assert_eq!(driven.workspace.tabs[0].doc().view.text.to_string(), text);
    // Without the keys of the page F7 stays with the debugger.
    let meant = |driven: &Driven| driven.workspace.of_shortcut(Command::StepInto, true);
    assert_eq!(meant(&driven), Some(Command::NextDifference));
    driven.workspace.keys = Keys::Tree;
    assert_eq!(meant(&driven), Some(Command::StepInto));
    driven.go_to("a.rs");
    assert_eq!(meant(&driven), Some(Command::StepInto));
    assert!(!driven.workspace.can_run(Command::NextDifference));
    driven.run(Command::NextDifference);
    assert_eq!(driven.row()[0], "[a.rs]");
}

#[test]
fn a_press_on_a_time_chooses_it() {
    let (_place, mut driven) = two_states("times");
    // A day, a time, a day and a time.
    driven.click(300.0, 28.0 + 3.5 * 26.0);
    assert_eq!(page(&driven).chosen_entry(), Some(1));
    let rows = shown(&mut driven, 256.0 + 189.0, 600.0);
    assert_eq!(rows[2..4], ["1 use std::fs;", "2"]);
    // One on a day chooses nothing.
    driven.click(300.0, 28.0 + 0.5 * 26.0);
    assert_eq!(page(&driven).chosen_entry(), Some(1));
    driven.click(300.0, 28.0 + 1.5 * 26.0);
    assert_eq!(page(&driven).chosen_entry(), Some(0));
}

#[test]
fn the_page_follows_the_text_and_the_history() {
    let (place, mut driven) = two_states("follows");
    driven.run(Command::MoveTab);
    driven.run(Command::OtherSide);
    let count = |driven: &Driven| {
        let page = driven.workspace.earlier_on(Side::Right).expect("the page");
        (
            page.entries.len(),
            page.chosen.as_ref().expect("a state").both.count(),
        )
    };
    assert_eq!(count(&driven), (2, 2));
    // A change of the text beside it is a place at once.
    driven.typed("x");
    assert_eq!(count(&driven), (2, 3));
    // With the save the state comes into the list, and before it the one that the
    // file had; the chosen one stays.
    let chosen = |driven: &Driven| {
        let page = driven.workspace.earlier_on(Side::Right).expect("the page");
        since(page.chosen.as_ref().expect("a state"))
    };
    let before = chosen(&driven);
    driven.a_second_passes();
    driven.send(&Event::Tick);
    assert_eq!(kept(&driven, &place, "app/a.rs").len(), 4);
    assert_eq!((count(&driven), chosen(&driven)), ((4, 3), before));
    // Where the chosen one is gone, the next older one takes its place.
    let chronicle = driven.workspace.editor.borrow().chronicle.clone();
    chronicle.delete();
    driven.send(&Event::Tick);
    let page = driven.workspace.earlier_on(Side::Right).expect("the page");
    assert!(page.entries.is_empty() && page.chosen.is_none());
}

#[test]
fn the_page_closes_with_the_tab_of_its_file() {
    let (place, mut driven) = two_states("closes");
    driven.open(&place, "app/b.txt");
    assert_eq!(driven.row(), ["a.rs", "Local History: a.rs", "[b.txt]"]);
    // Going there again opens no other one.
    driven.go_to("a.rs");
    driven.run(Command::FileHistory);
    assert_eq!(driven.row(), ["a.rs", "[Local History: a.rs]", "b.txt"]);
    // From the page as well, which stays where it is.
    driven.run(Command::FileHistory);
    assert_eq!(driven.workspace.tab_count(), 3);
    driven.go_to("a.rs");
    driven.run(Command::CloseTab);
    assert_eq!(driven.row(), ["[b.txt]"]);
    // The session does not know it, and it is no closed file.
    driven.run(Command::ReopenClosedTab);
    driven.run(Command::FileHistory);
    let record = driven.workspace.record(&driven.platform);
    assert_eq!(record.tabs.len(), 2);
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 2);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(driven.workspace.tab_count(), 2);
    // On the other side of the text it stays as long as one tab has the file.
    driven.go_to("a.rs");
    driven.run(Command::OpenBeside);
    driven.run(Command::FileHistory);
    driven.workspace.choose_tab(0);
    driven.go_to("a.rs");
    driven.run(Command::CloseTab);
    let names: Vec<String> = driven.row();
    assert!(
        names.contains(&"Local History: a.rs".to_owned()),
        "{names:?}"
    );
}

/// It goes with the folder of its file as well, and stays with a file from elsewhere.
#[test]
fn the_page_closes_with_the_folder_of_its_file() {
    let (place, mut driven) = two_states("folder");
    driven.run(Command::CloseFolder);
    assert_eq!(driven.workspace.tab_count(), 0);
    driven.run(Command::ReopenClosedTab);
    driven.run(Command::FileHistory);
    let all = ["a.rs", "[Local History: a.rs]"];
    assert_eq!(driven.row(), all);
    place.write("other/c.txt", "c\n");
    driven.workspace.open_folder(&place.join("other"));
    assert!(driven.run(Command::CloseFolder));
    assert_eq!(driven.row(), all);
}

/// The page is about the file and does not hold it: its undo is kept as without the
/// page, and a save that is still running when the tab closes is seen to.
#[test]
fn a_file_closes_with_its_page_as_it_does_without() {
    let (place, mut driven) = window_with("holds", "");
    driven.typed("x");
    driven.a_second_passes();
    driven.run(Command::FileHistory);
    driven.go_to("a.rs");
    driven.run(Command::CloseTab);
    assert!(driven.row().is_empty() && driven.workspace.closing.is_empty());
    driven.run(Command::ReopenClosedTab);
    driven.run(Command::Undo);
    assert_eq!(driven.whole_text(), NOW);
    // A write that takes its time.
    driven.run(Command::FileHistory);
    driven.go_to("a.rs");
    driven.typed("y");
    close_at_once(&driven.workspace);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.closing.len(), 1);
    driven.platform.disk.set_full(true);
    let tasks = driven.platform.held.take().expect("held tasks");
    for event in tasks.into_iter().filter_map(|task| task()) {
        driven.send(&event);
    }
    // It failed, so that the tab is back and says so.
    assert!(driven.workspace.tabs[0].doc().failure.is_some());
    assert_eq!(driven.whole_text(), format!("y{NOW}"));
    drop(place);
}

#[test]
fn the_history_of_a_file_opens_from_the_tree() {
    let (place, mut driven) = window_with("tree", "");
    had(&driven, &place, "app/b.txt", &[("older\n", 500)]);
    driven.choose_in_tree("b.txt");
    assert!(driven.workspace.can_run(Command::FileHistory));
    driven.run(Command::FileHistory);
    assert_eq!(driven.row(), ["a.rs", "b.txt", "[Local History: b.txt]"]);
    assert_eq!(page(&driven).entries.len(), 1);
    // A folder has none, and neither has a text without a file.
    let root = driven.workspace.tree.as_ref().expect("a tree").rows[0]
        .name
        .clone();
    driven.choose_in_tree(&root);
    assert!(!driven.workspace.can_run(Command::FileHistory));
    driven.run(Command::FileHistory);
    assert_eq!(driven.workspace.tab_count(), 3);
}

#[test]
fn a_page_without_states_says_why() {
    let (place, mut driven) = window_with("why", "");
    place.repository("app/.git");
    place.write("app/.gitignore", "*.log\n");
    for (name, refusal, words) in [
        ("app/b.txt", None, "No earlier versions yet"),
        ("app/.env", Some(Refusal::Secret), "often contain secrets"),
        ("app/a.log", Some(Refusal::Ignored), "is ignored by Git"),
    ] {
        place.write(name, "text\n");
        driven.open_path(place.join(name));
        driven.run(Command::FileHistory);
        assert_eq!(page(&driven).refusal, refusal);
        let said = shown(&mut driven, 256.0, 1000.0).join(" ");
        assert!(said.contains(words), "{said}");
        // Nothing answers there.
        driven.click(400.0, 300.0);
        driven.key(Key::Enter);
        driven.run(Command::NextDifference);
    }
    let (_place, mut driven) = window_with("off", "local_history = false\n");
    driven.run(Command::FileHistory);
    let said = shown(&mut driven, 256.0, 1000.0).join(" ");
    assert!(said.contains("turned off in the settings"), "{said}");
}

#[test]
fn a_save_keeps_what_the_file_had_and_has() {
    let (place, mut driven) = window_with("saves", "");
    // What is only read is not kept.
    driven.open(&place, "app/b.txt");
    assert_eq!(kept(&driven, &place, "app/b.txt"), [""; 0]);
    driven.typed("x");
    driven.a_second_passes();
    assert_eq!(kept(&driven, &place, "app/b.txt"), ["xb\n", "b\n"]);
    // The next save knows the one before.
    driven.typed("y");
    driven.a_second_passes();
    let texts = kept(&driven, &place, "app/b.txt");
    let first = texts.iter().filter(|text| *text == "b\n").count();
    assert_eq!((texts[0].as_str(), first), ("xyb\n", 1));
    assert_eq!(texts.last().map(String::as_str), Some("b\n"));
    // With the setting switched off nothing more comes.
    driven.others_write(&place, "local_history = false\n");
    driven.typed("z");
    driven.a_second_passes();
    assert_eq!(kept(&driven, &place, "app/b.txt"), texts);
}

#[test]
fn what_another_program_wrote_is_kept() {
    let (place, mut driven) = window_with("others", "");
    place.write("app/a.rs", "theirs\n");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    assert_eq!(driven.whole_text(), "theirs\n");
    assert_eq!(kept(&driven, &place, "app/a.rs"), ["theirs\n", NOW]);
    // A file that nobody has open is not looked at.
    place.write("app/b.txt", "theirs\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(kept(&driven, &place, "app/b.txt"), [""; 0]);
}

/// The list says which of the versions the editor did not write.
#[test]
fn what_another_program_wrote_is_marked() {
    let (place, mut driven) = window_with("marked", "");
    place.write("app/a.rs", "theirs\n");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    driven.typed("x");
    driven.a_second_passes();
    driven.window = Some(wide());
    driven.run(Command::FileHistory);
    // What the editor saved stands first, below its day. Theirs comes next, and last what
    // the file had before, which nobody wrote here either.
    let told = described(&mut driven.workspace, &wide());
    let rows = told.nodes().iter().map(|node| &*node.part.about);
    let marked: Vec<&str> = rows.filter(|about| about.contains("external")).collect();
    let expected = ["external change, +1, \u{2212}9 lines", "external change"];
    assert_eq!(marked, expected);
    // The word shows where there is room, which between a time of five characters and the
    // sizes there is not.
    let times = shown(&mut driven, 256.0, 256.0 + 188.0);
    assert!(!times[1].contains("external"), "{times:?}");
    let last = times.last().expect("a version");
    assert!(last.ends_with("external"), "{times:?}");
}

/// What another program wrote stays beside the save that comes after it, also
/// within the same minute.
#[test]
fn what_another_program_wrote_stays_when_one_goes_on() {
    let (place, mut driven) = window_with("goes-on", "");
    place.write("app/a.rs", "theirs\n");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    driven.typed("x");
    driven.a_second_passes();
    let texts = kept(&driven, &place, "app/a.rs");
    assert_eq!(texts, ["xtheirs\n", "theirs\n", NOW]);
    // The saves after that are steps of one minute.
    driven.typed("y");
    driven.a_second_passes();
    let texts = kept(&driven, &place, "app/a.rs");
    let theirs = texts.iter().filter(|text| *text == "theirs\n").count();
    assert_eq!((texts[0].as_str(), theirs), ("xytheirs\n", 1));
}

/// A text whose bytes would not come back is none that a file had.
#[test]
fn a_text_that_lost_something_is_not_kept() {
    let half = b"\xFF\xFEa\x00b";
    let (place, mut driven) = window_with("lossy", "");
    place.write("app/a.rs", half);
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    assert_eq!(driven.workspace.tabs[0].doc().lock, Some(Lock::Lossy));
    assert_eq!(kept(&driven, &place, "app/a.rs"), [NOW]);
    // One that is so from the start leaves nothing when it is written anew.
    place.write("app/half.txt", half);
    was_written_before(&place, "app/half.txt");
    driven.open(&place, "app/half.txt");
    place.write("app/half.txt", "whole\n");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    assert_eq!(kept(&driven, &place, "app/half.txt"), ["whole\n"]);
    // Save As over such a file does not keep it either.
    place.write("app/other.txt", half);
    driven.platform.save_as = Some(place.join("app/other.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(kept(&driven, &place, "app/other.txt"), ["whole\n"]);
}

/// What is too old goes after a save as well, once in a run of the editor.
#[test]
fn what_is_too_old_goes_after_a_save() {
    let (place, mut driven) = window_with("after-save", "");
    let folder = place.join("own/history/0000000000000001");
    let old = |name: &str| {
        let at = millis(ago(40 * 86_400));
        place.write(&format!("own/history/{name}/file"), "x");
        place.write(&format!("own/history/{name}/{at}.txt"), "x");
    };
    old("0000000000000001");
    driven.typed("x");
    driven.a_second_passes();
    assert!(!folder.exists());
    old("0000000000000001");
    driven.typed("y");
    driven.a_second_passes();
    driven.send(&Event::Focus(false));
    assert!(folder.exists());
}

/// Keep Mine writes over a text that the editor has never read.
#[test]
fn keep_mine_keeps_the_other_text_in_the_history() {
    let (place, mut driven) = window_with("mine", "auto_save = false\n");
    driven.typed("x");
    place.write("app/a.rs", "theirs\n");
    driven.send(&Event::FilesChanged);
    driven.press_notice("Keep My Version");
    driven.send(&Event::Tick);
    let mine = format!("x{NOW}");
    let saved = std::fs::read_to_string(place.join("app/a.rs")).expect("the file");
    assert_eq!(saved, mine);
    assert_eq!(
        kept(&driven, &place, "app/a.rs"),
        [mine.as_str(), "theirs\n", NOW]
    );
}

/// A file that has no text any more leaves the last one that it had.
#[test]
fn a_file_that_is_no_text_any_more_leaves_its_last_one() {
    let (place, mut driven) = window_with("no-text", "");
    place.write("app/a.rs", b"\x00\xFF\x00");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    assert!(!driven.workspace.tabs[0].doc().is_text());
    assert_eq!(kept(&driven, &place, "app/a.rs"), [NOW]);
}

/// One that shows as text because the user wants to see it so is none for the history.
#[test]
fn a_file_that_only_shows_as_text_is_none_for_the_history() {
    let (place, mut driven) = two_states("made-text");
    let before = kept(&driven, &place, "app/a.rs").len();
    driven.workspace.tabs[0].doc_mut().view.choose(Choices {
        as_text: true,
        ..Choices::default()
    });
    for bytes in [&b"\x00\xFF\x00"[..], b"\x00\xFFanother\x00"] {
        place.write("app/a.rs", bytes);
        driven.workspace.tabs[0].doc_mut().rests = None;
        driven.send(&Event::FilesChanged);
        let document = Rc::clone(&driven.workspace.tabs[0].doc);
        driven.workspace.settle_text(&document);
        driven.send(&Event::Tick);
        assert!(document.borrow().is_made_text());
        let said = shown(&mut driven, 256.0, 1200.0).join(" ");
        assert!(said.contains("contains no text to compare"), "{said}");
    }
    // The text that it had is kept, and nothing of what came for it.
    let texts = kept(&driven, &place, "app/a.rs");
    assert_eq!(texts.len(), before + 1);
    assert!(texts.iter().all(|text| !text.contains('\0')));
}

/// The text of the file before stays out of the history of the new one, and so do
/// its secrets.
#[test]
fn save_as_takes_nothing_of_the_old_file_along() {
    let (place, mut driven) = window_with("leaves", "auto_save = false\n");
    place.write("app/.env", "TOKEN=1\n");
    driven.open(&place, "app/.env");
    driven.run(Command::SelectAll);
    driven.typed("TOKEN=\n");
    driven.platform.save_as = Some(place.join("app/.env.example"));
    driven.run(Command::SaveAs);
    driven.typed("x");
    driven.run(Command::Save);
    driven.send(&Event::Tick);
    let texts = kept(&driven, &place, "app/.env.example");
    assert!(
        !texts.is_empty() && texts.iter().all(|text| !text.contains('1')),
        "{texts:?}"
    );
    assert_eq!(kept(&driven, &place, "app/.env"), [""; 0]);
}

/// A write that fails takes nothing away from the next one.
#[test]
fn a_failed_save_leaves_the_former_text_to_the_next_one() {
    let (place, mut driven) = window_with("fails", "auto_save = false\n");
    driven.platform.disk.set_full(true);
    driven.typed("x");
    driven.run(Command::Save);
    assert!(driven.workspace.tabs[0].doc().failure.is_some());
    assert_eq!(kept(&driven, &place, "app/a.rs"), [NOW]);
    let chronicle = driven.workspace.editor.borrow().chronicle.clone();
    chronicle.delete();
    driven.platform.disk.set_full(false);
    driven.run(Command::Save);
    driven.send(&Event::Tick);
    assert_eq!(
        kept(&driven, &place, "app/a.rs"),
        [format!("x{NOW}"), NOW.to_owned()]
    );
}

/// The text of a copy goes over that of the file, which the editor has not
/// read.
#[test]
fn a_text_that_comes_back_after_a_crash_keeps_that_of_the_file() {
    let (place, mut driven) = window_with("crash", "auto_save = false\n");
    driven.typed("x");
    driven.a_second_passes();
    crash(vec![driven]);
    let mut driven = start(&place, &[]);
    assert_eq!(driven.whole_text(), format!("x{NOW}"));
    driven.run(Command::Save);
    driven.send(&Event::Tick);
    assert_eq!(
        kept(&driven, &place, "app/a.rs"),
        [format!("x{NOW}"), NOW.to_owned()]
    );
}

/// Without a save and with the setting off what is too old goes as well, once the
/// user goes elsewhere.
#[test]
fn what_is_too_old_goes_when_the_user_goes_elsewhere() {
    let (place, mut driven) = window_with("elsewhere", "local_history = false\n");
    had(
        &driven,
        &place,
        "app/b.txt",
        &[("older\n", 40 * 86_400), ("newer\n", 35 * 86_400)],
    );
    // The keeping thins the states of this file by itself.
    let folder = std::fs::read_dir(place.join("own/history"))
        .expect("a folder")
        .next();
    let folder = folder.expect("one of a file").expect("an entry").path();
    let old = millis(ago(40 * 86_400));
    std::fs::write(folder.join(format!("{old}.txt")), "older\n").expect("a state");
    driven.send(&Event::Tick);
    assert_eq!(kept(&driven, &place, "app/b.txt").len(), 1);
    driven.send(&Event::Focus(false));
    assert!(!folder.exists());
}

#[test]
fn save_as_keeps_what_it_writes_over() {
    let (place, mut driven) = window_with("save-as", "");
    driven.platform.save_as = Some(place.join("app/b.txt"));
    driven.run(Command::SaveAs);
    driven.send(&Event::Tick);
    assert_eq!(kept(&driven, &place, "app/b.txt"), [NOW, "b\n"]);
    // A new file has nothing before.
    driven.platform.save_as = Some(place.join("app/new.txt"));
    driven.run(Command::SaveAs);
    assert_eq!(kept(&driven, &place, "app/new.txt"), [NOW]);
}

#[test]
fn a_replacing_in_files_keeps_what_they_had() {
    let (place, mut driven) = window_with("replacing", "");
    for name in ["app/one.txt", "app/two.txt"] {
        place.write(name, "word and word\n");
    }
    driven.send(&Event::FilesChanged);
    driven.replace_all("word", "sign");
    driven.send(&Event::Tick);
    for name in ["app/one.txt", "app/two.txt"] {
        assert_eq!(
            kept(&driven, &place, name),
            ["sign and sign\n", "word and word\n"],
            "{name}"
        );
    }
}

#[test]
fn the_history_goes_along_with_a_new_name_in_the_tree() {
    let (place, mut driven) = window_with("rename", "");
    had(&driven, &place, "app/b.txt", &[("older\n", 500)]);
    driven.rename("b.txt", "c");
    assert_eq!(kept(&driven, &place, "app/c.txt"), ["older\n"]);
    assert_eq!(kept(&driven, &place, "app/b.txt"), [""; 0]);
}

#[test]
fn the_history_is_deleted_after_a_question() {
    let (place, mut driven) = two_states("delete");
    driven.platform.cancels = true;
    driven.run(Command::DeleteHistory);
    assert_eq!(kept(&driven, &place, "app/a.rs").len(), 2);
    driven.platform.cancels = false;
    driven.run(Command::DeleteHistory);
    assert_eq!(driven.platform.questions.len(), 2);
    assert_eq!(driven.platform.cares, 2);
    assert!(!place.join("own/history").exists());
    assert!(page(&driven).entries.is_empty());
    assert_eq!(driven.platform.errors, [""; 0]);
    // What stays is told.
    place.write("own/history", "no folder");
    driven.run(Command::DeleteHistory);
    let errors = &driven.platform.errors;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("The local history could not be deleted completely"));
}

#[test]
fn long_texts_and_many_times_scroll() {
    let (place, mut driven) = window_with("scroll", "");
    // One of its lines is wider than the page.
    let line = |line: usize| {
        format!(
            "line {line}{}\n",
            " x".repeat(if line == 150 { 200 } else { 0 })
        )
    };
    let long: String = (1..=300).map(line).collect();
    place.write("app/long.txt", &long);
    driven.open(&place, "app/long.txt");
    if driven.is_reading() {
        driven.arrives();
    }
    let older = long.replace("line 200\n", "row 200\n");
    // The last one is of noon, whatever time it is now, so that the days begin at the
    // same places of the list.
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed().expect("a time");
    let of_day = (since.as_secs() + 3_600) % 86_400;
    let last = 86_400 * 2 + of_day - 43_200;
    let states: Vec<(String, u64)> = (0..60)
        .map(|hour| (format!("{older}{hour}"), last + 3_600 * (59 - hour)))
        .collect();
    let states: Vec<(&str, u64)> = states
        .iter()
        .map(|(text, age)| (text.as_str(), *age))
        .collect();
    had(&driven, &place, "app/long.txt", &states);
    driven.window = Some(wide());
    driven.run(Command::FileHistory);
    // The first place comes into sight, and the ends hold.
    let first = |driven: &Driven| page(driven).down.whole;
    assert!((150..200).contains(&first(&driven)), "{}", first(&driven));
    driven.key(Key::Home);
    assert_eq!(first(&driven), 0);
    driven.key(Key::PageDown);
    let step = first(&driven);
    assert!(step > 20);
    driven.key(Key::End);
    let last = first(&driven);
    let room = page(&driven)
        .chosen
        .as_ref()
        .expect("a state")
        .both
        .rows(Columns::Two)
        - last;
    assert_eq!(room, step + 1);
    driven.key(Key::PageDown);
    assert_eq!(first(&driven), last);
    // The wheel scrolls what it is over: the texts, up and down and sideways, or
    // the list.
    driven.send(&turn(-3.0, 800.0, 400.0));
    assert_eq!(first(&driven), last - 3);
    driven.key(Key::Right);
    assert_eq!(page(&driven).across.whole, 4);
    let top = page(&driven).list.first;
    driven.send(&turn(5.0, 300.0, 400.0));
    assert_eq!(
        (first(&driven), page(&driven).list.first),
        (last - 3, top + 5)
    );
    // The one that the keys choose comes into sight again.
    driven.key(Key::Down);
    assert_eq!(
        (page(&driven).list.first, page(&driven).list.chosen),
        (2, 2)
    );
    // With the first time of a day the day does as well.
    driven.key(Key::Up);
    assert_eq!(
        (page(&driven).list.first, page(&driven).list.chosen),
        (0, 1)
    );
    // Each part has its scroll bar.
    for (x, y) in [(256.0 + 183.0, 400.0), (1250.0, 400.0), (900.0, 795.0)] {
        driven.send(&Event::Pointer(Some((x, y))));
        let palette = window().palette();
        let quads = frame(&mut driven).overlay.quads;
        assert!(
            quads.iter().any(|quad| quad.color == palette.thumb_held),
            "{x} {y}"
        );
    }
    // The list shows its bar for a while when it is scrolled, on both sides.
    for _ in 0..2 {
        driven.send(&Event::Pointer(None));
        driven.workspace.bars.run_out();
        driven.send(&Event::Tick);
        let thumbs = |driven: &mut Driven| -> Vec<Rect> {
            let color = window().palette().thumb;
            let quads = frame(driven).overlay.quads.into_iter();
            quads
                .filter(|quad| quad.color == color)
                .map(|quad| quad.rect)
                .collect()
        };
        assert_eq!(thumbs(&mut driven), []);
        let islands = driven.workspace.islands(&wide());
        let left = driven.workspace.active_island(&islands).left;
        driven.send(&turn(5.0, left + 40.0, 400.0));
        let shown = thumbs(&mut driven);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].x < left + 188.0 && shown[0].x > left + 100.0);
        driven.run(Command::MoveTab);
    }
    driven.run(Command::MoveTab);
    // A thumb that is dragged takes its part along.
    driven.key(Key::Home);
    driven.mouse(crate::workspace::driven::PRESS, 1250.0, 700.0);
    driven.mouse(MouseAction::Release, 1250.0, 700.0);
    assert!(first(&driven) > 100);
}

/// A file of 400 lines, of which the older state has others at 10, 100, 104 and
/// 250, and the one before that at 10 and 100. One line is wider than the page.
fn four_places(test: &str) -> (Place, Driven) {
    let (place, mut driven) = window_with(test, "");
    let text = |others: &[usize]| -> String {
        let line = |line: usize| match line {
            150 => format!("line 150{}\n", " x".repeat(200)),
            _ if others.contains(&line) => format!("row {line}\n"),
            _ => format!("line {line}\n"),
        };
        (1..=400).map(line).collect()
    };
    place.write("app/long.txt", text(&[]));
    driven.open(&place, "app/long.txt");
    if driven.is_reading() {
        driven.arrives();
    }
    let states = [
        (&*text(&[10, 100]), 9_000),
        (&*text(&[10, 100, 104, 250]), 7_000),
    ];
    had(&driven, &place, "app/long.txt", &states);
    driven.window = Some(wide());
    driven.run(Command::FileHistory);
    (place, driven)
}

#[test]
fn a_place_out_of_sight_comes_into_the_upper_third() {
    let (_place, mut driven) = four_places("third");
    let shown = |driven: &Driven| {
        let (page, layout) = (page(driven), layout(driven));
        (page.place, page.down.whole_in(layout.room()), layout)
    };
    let (place, rows, _) = shown(&driven);
    assert_eq!((place, rows.start), (0, 0));
    // The second one is far down. A third of what shows stands above it.
    driven.run(Command::NextDifference);
    let (place, rows, layout) = shown(&driven);
    assert_eq!((place, 99 - rows.start), (1, rows.len() / 3));
    assert!(rows.len() >= 20);
    // The third one shows already, so nothing moves.
    driven.run(Command::NextDifference);
    let (place, same, _) = shown(&driven);
    assert_eq!((place, same), (2, rows));
    // Sideways it goes until one cell stands free behind the longest line.
    for _ in 0..200 {
        driven.key(Key::Right);
    }
    let cells = (layout.texts[0].width.min(layout.texts[1].width) / 8.0).floor();
    let cells = cells as usize;
    let across = page(&driven).across.whole;
    assert_eq!(across + cells, "line 150".len() + 400 + 1);
    // Another state begins at its first place and at the left.
    driven.key(Key::Down);
    let page = page(&driven);
    assert_eq!((page.place, page.down.whole, page.across.whole), (0, 0, 0));
    assert_eq!(
        page.chosen.as_ref().map(|chosen| chosen.both.count()),
        Some(2)
    );
}

/// The place that the keys are at goes along when places before it or it itself
/// are gone, so that one press after the other brings all of them back.
#[test]
fn enter_brings_one_place_after_the_other_back() {
    let (place, mut driven) = four_places("enter");
    driven.run(Command::PreviousDifference);
    assert_eq!(page(&driven).place, 3);
    for left in (0..4).rev() {
        driven.key(Key::Enter);
        let count = page(&driven)
            .chosen
            .as_ref()
            .map(|chosen| chosen.both.count());
        assert_eq!(count, Some(left));
    }
    // Each was a change that is due to be saved.
    let old = |line: usize| driven.workspace.tabs[1].doc().view.line_text(line - 1);
    assert_eq!(
        [10, 100, 104, 250].map(old),
        [10, 100, 104, 250].map(|line| format!("row {line}"))
    );
    driven.a_second_passes();
    let saved = std::fs::read_to_string(place.join("app/long.txt")).expect("the file");
    assert!(saved.contains("row 250\n") && saved.contains("row 10\n"));
}

/// Each of these alone is a change that is saved after the pause.
#[test]
fn what_the_page_changes_is_saved() {
    let saved = |place: &Place| std::fs::read_to_string(place.join("app/a.rs")).expect("the file");
    let (place, mut driven) = two_states("pause");
    driven.key(Key::Enter);
    driven.a_second_passes();
    assert_eq!(saved(&place), NOW.replace("a();", "c();"));
    driven.run(Command::Undo);
    driven.a_second_passes();
    assert_eq!(saved(&place), NOW);
    // Undo takes back what was typed before only with the next step.
    driven.go_to("a.rs");
    driven.typed("x");
    driven.run(Command::FileHistory);
    driven.key(Key::Enter);
    driven.run(Command::Undo);
    let text = driven.workspace.tabs[0].doc().view.text.to_string();
    assert_eq!(text, format!("x{NOW}"));
}

/// The arrow alone answers, and only beside the first row of its place.
#[test]
fn what_lies_beside_an_arrow_does_nothing() {
    let (_place, mut driven) = two_states("arrow");
    let (x, y) = on_sign(&mut driven, '\u{BB}', 1);
    for (x, y) in [(x, y + 21.0), (x - 60.0, y), (x + 60.0, y)] {
        driven.click(x, y);
        let text = driven.workspace.tabs[0].doc().view.text.to_string();
        assert_eq!(text, NOW, "{x} {y}");
    }
    driven.click(x, y);
    let text = driven.workspace.tabs[0].doc().view.text.to_string();
    assert_eq!(text, BEFORE.replace("c();", "a();"));
}

/// The button of all of it has nothing to do afterwards, also while the pointer is
/// still over it.
#[test]
fn a_button_without_a_use_does_not_answer() {
    let (_place, mut driven) = two_states("idle");
    let whole = layout(&driven).whole;
    let at = (256.0 + whole.x + 5.0, 28.0 + whole.y + 5.0);
    let grounds = |driven: &mut Driven| -> Vec<Color> {
        let quads = quads_of(&frame(driven)).into_iter();
        let own =
            quads.filter(|quad| quad.rect.width == whole.width && quad.rect.y == 28.0 + whole.y);
        own.map(|quad| quad.color).collect()
    };
    let palette = window().palette();
    assert_eq!(grounds(&mut driven), [palette.button]);
    driven.send(&Event::Pointer(Some(at)));
    assert_eq!(grounds(&mut driven), [palette.chosen]);
    driven.click(at.0, at.1);
    assert_eq!(grounds(&mut driven), []);
}

/// Every line of a place has its own words that differ.
#[test]
fn each_line_of_a_place_has_its_own_marks() {
    let (place, mut driven) = window_with("marks", "");
    place.write("app/c.txt", "one two three four\nfive six seven eight\n");
    let older = "one 2 three four\nfive six seven 88\n";
    had(&driven, &place, "app/c.txt", &[(older, 500)]);
    driven.window = Some(wide());
    driven.open(&place, "app/c.txt");
    driven.run(Command::FileHistory);
    let left = 256.0 + layout(&driven).texts[0].x;
    let color = window().palette().gone_word;
    let quads = quads_of(&frame(&mut driven)).into_iter();
    let marks = quads.filter(|quad| quad.color == color);
    let cells: Vec<_> = marks
        .map(|quad| ((quad.rect.x - left) / 8.0, quad.rect.width / 8.0))
        .collect();
    assert_eq!(cells, [(4.0, 1.0), (15.0, 2.0)]);
}

/// A step that a replacing in several files made is undone in the tab of the file,
/// which asks about all of them.
#[test]
fn a_replacing_in_files_is_not_undone_here() {
    let (_place, mut driven) = two_states("of-files");
    driven.go_to("a.rs");
    driven.typed("x");
    driven.run(Command::FileHistory);
    let text = |driven: &Driven| driven.workspace.tabs[0].doc().view.text.to_string();
    {
        let mut doc = driven.workspace.tabs[0].doc_mut();
        let state = doc.view.history_state();
        doc.replaced.push((1, state));
    }
    assert!(!driven.run(Command::Undo));
    assert_eq!(text(&driven), format!("x{NOW}"));
    driven.workspace.tabs[0].doc_mut().replaced.clear();
    // What cannot be written says so, which shows.
    driven.workspace.tabs[0]
        .doc_mut()
        .relock(Some(Lock::Protected));
    assert!(driven.run(Command::Undo));
    assert_eq!(text(&driven), format!("x{NOW}"));
    driven.workspace.tabs[0].doc_mut().relock(None);
    driven.run(Command::Undo);
    assert_eq!(text(&driven), NOW);
}

/// What the user chose for the file holds for its older states as well, and the
/// page has the keys wherever they were.
#[test]
fn the_older_text_shows_as_the_present_one() {
    let (place, mut driven) = window_with("choices", "");
    had(&driven, &place, "app/b.txt", &[("{\"a\": 1}\n", 500)]);
    driven.open(&place, "app/b.txt");
    let json = crate::lang::Language::Json;
    driven.workspace.tabs[1]
        .doc_mut()
        .view
        .choose_language(json);
    driven.workspace.keys = Keys::Lower;
    driven.run(Command::FileHistory);
    assert_eq!(driven.workspace.keys, Keys::Text);
    let chosen = page(&driven).chosen.as_ref().expect("a state");
    assert_eq!(chosen.view.language(), json);
}

/// At midnight "Today" is another day.
#[test]
fn the_days_are_named_anew_when_one_ends() {
    let (_place, mut driven) = two_states("midnight");
    let today = page(&driven).now.expect("a look").0.days;
    let index = driven.workspace.tabs.active_index();
    let page_of = |driven: &mut Driven| {
        let page = driven.workspace.tabs[index]
            .earlier_mut()
            .expect("the page");
        page.now.as_mut().expect("a look").0.days
    };
    let page = driven.workspace.tabs[index]
        .earlier_mut()
        .expect("the page");
    page.now.as_mut().expect("a look").0.days -= 1;
    driven.send(&Event::Tick);
    assert_eq!(page_of(&mut driven), today);
}

/// The numbers beside a time say what it has otherwise than the one before it,
/// also when that is another one by now.
#[test]
fn the_sizes_follow_the_state_before() {
    let (place, mut driven) = window_with("before", "");
    let texts = [
        ("a\n", 9_000),
        ("a\nb\nc\n", 7_000),
        ("c\n", 5_000),
        ("c\nd\n", 3_000),
    ];
    had(&driven, &place, "app/b.txt", &texts);
    driven.open(&place, "app/b.txt");
    driven.run(Command::FileHistory);
    let sizes = |driven: &Driven| -> Vec<_> {
        let entries = page(driven).entries.iter();
        entries
            .map(|entry| entry.sizes.and_then(|(_, sizes)| sizes))
            .collect()
    };
    let before = [Some((1, 0)), Some((0, 2)), Some((2, 0)), None];
    assert_eq!(sizes(&driven), before);
    let path = place.join("app/b.txt");
    let states = driven.workspace.editor.borrow().chronicle.states(&path);
    // Of two pairs that do not touch, each has its own texts.
    let pair = |at: usize| (states[at].clone(), states[at + 1].clone());
    let both = super::counted(vec![pair(0), pair(2)]);
    let both: Vec<_> = both.into_iter().map(|(_, _, sizes)| sizes).collect();
    assert_eq!(both, [Some((1, 0)), Some((2, 0))]);
    let folder = std::fs::read_dir(place.join("own/history"))
        .expect("a folder")
        .next();
    let folder = folder.expect("one of a file").expect("an entry").path();
    std::fs::remove_file(folder.join(format!("{}.txt", states[2].at))).expect("it goes");
    had(&driven, &place, "app/b.txt", &[("e\n", 100)]);
    driven.send(&Event::Tick);
    let after = [Some((1, 2)), Some((1, 0)), Some((1, 1)), None];
    assert_eq!(sizes(&driven), after);
}

#[test]
fn the_sizes_beside_the_times_are_counted_beside_the_window() {
    let (place, mut driven) = window_with("sizes", "");
    let states = [("a\n", 9_000), ("a\nb\nc\n", 7_000), ("c\n", 5_000)];
    had(&driven, &place, "app/b.txt", &states);
    driven.open(&place, "app/b.txt");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::FileHistory);
    let sizes = |driven: &Driven| -> Vec<_> {
        let entries = page(driven).entries.iter();
        entries
            .map(|entry| entry.sizes.map(|(_, sizes)| sizes))
            .collect()
    };
    assert_eq!(sizes(&driven), [None; 3]);
    let tasks = driven.platform.held.take().expect("held tasks");
    for event in tasks.into_iter().filter_map(|task| task()) {
        driven.send(&event);
    }
    // Nothing says what the oldest one had before it.
    assert_eq!(
        sizes(&driven),
        [Some(Some((0, 2))), Some(Some((2, 0))), None]
    );
    let times = shown(&mut driven, 256.0, 256.0 + 150.0);
    assert!(
        times.iter().any(|row| row.ends_with("\u{2212}2")),
        "{times:?}"
    );
    assert!(times.iter().any(|row| row.ends_with("+2")), "{times:?}");
}

/// Every state is a file that anybody can remove. One that is gone is no empty
/// text that could be brought back.
#[test]
fn a_state_that_is_gone_gives_way_to_the_next_one() {
    let (place, mut driven) = two_states("gone");
    let states = driven
        .workspace
        .editor
        .borrow()
        .chronicle
        .states(&place.join("app/a.rs"));
    let folder = std::fs::read_dir(place.join("own/history"))
        .expect("a folder")
        .next();
    let folder = folder.expect("one of a file").expect("an entry").path();
    std::fs::remove_file(folder.join(format!("{}.txt", states[1].at))).expect("it goes");
    driven.key(Key::Down);
    assert_eq!(
        (page(&driven).entries.len(), page(&driven).chosen_entry()),
        (1, Some(0))
    );
    let at = |driven: &Driven| page(driven).chosen.as_ref().map(since);
    assert_eq!(at(&driven), Some(states[0].at));
    // Without any there is nothing to bring back.
    std::fs::remove_file(folder.join(format!("{}.txt", states[0].at))).expect("it goes");
    driven.workspace.tabs[0].doc_mut().view.set_wrapping(true);
    driven.go_to("a.rs");
    driven.run(Command::CloseTab);
    driven.open(&place, "app/a.rs");
    driven.run(Command::FileHistory);
    assert!(page(&driven).entries.is_empty() && at(&driven).is_none());
    driven.key(Key::Enter);
    assert_eq!(driven.workspace.tabs[0].doc().view.text.to_string(), NOW);
}

/// What cannot be read is looked at once and not again and again.
#[test]
fn sizes_that_nobody_can_find_are_not_looked_for_again() {
    let (place, mut driven) = window_with("unknown", "");
    had(
        &driven,
        &place,
        "app/b.txt",
        &[("a\n", 9_000), ("b\n", 7_000), ("c\n", 5_000)],
    );
    let states = driven
        .workspace
        .editor
        .borrow()
        .chronicle
        .states(&place.join("app/b.txt"));
    driven.open(&place, "app/b.txt");
    driven.platform.held = Some(Vec::new());
    driven.run(Command::FileHistory);
    let folder = std::fs::read_dir(place.join("own/history"))
        .expect("a folder")
        .next();
    let folder = folder.expect("one of a file").expect("an entry").path();
    std::fs::remove_file(folder.join(format!("{}.txt", states[1].at))).expect("it goes");
    let tasks = driven
        .platform
        .held
        .replace(Vec::new())
        .expect("held tasks");
    for event in tasks.into_iter().filter_map(|task| task()) {
        driven.send(&event);
    }
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(0));
    let sizes = page(&driven)
        .entries
        .iter()
        .map(|entry| entry.sizes.map(|(_, sizes)| sizes));
    assert_eq!(sizes.collect::<Vec<_>>(), [Some(None), Some(None), None]);
}

/// The text can change in another window between the last event of this one and a
/// frame or a press.
#[test]
fn an_older_comparison_is_never_used() {
    let (_place, mut driven) = two_states("stale");
    let shorter = |driven: &Driven, text: &str| {
        let mut doc = driven.workspace.tabs[0].doc_mut();
        let reformed = Reformed::of(&doc.view.text, text).expect("another text");
        doc.view.reform(reformed);
    };
    shorter(&driven, "a\n");
    frame(&mut driven);
    let count = page(&driven).chosen.as_ref().expect("a state").both.count();
    assert!(count > 0);
    shorter(&driven, "b");
    let viewport = driven.workspace.islands(&wide());
    let (_, view) = driven
        .workspace
        .area_below_bars(&driven.workspace.active_island(&viewport));
    // The press was for another comparison, and does nothing.
    assert!(
        driven
            .workspace
            .take_back(Some(0), &view, &mut driven.platform)
    );
    assert_eq!(driven.workspace.tabs[0].doc().view.text.to_string(), "b");
}

#[test]
fn a_text_that_grew_too_long_is_not_compared() {
    let (_place, mut driven) = two_states("long");
    let long = "x\n".repeat(LONGEST / 2 + 1);
    {
        let mut doc = driven.workspace.tabs[0].doc_mut();
        let reformed = Reformed::of(&doc.view.text, &long).expect("another text");
        doc.view.reform(reformed);
    }
    driven.send(&Event::Tick);
    assert!(page(&driven).chosen.is_none());
    let said = shown(&mut driven, 256.0, 1200.0).join(" ");
    assert!(said.contains("too large to compare"), "{said}");
}

/// A file that has no text any more, or that cannot be read, has its times, and the
/// page says why it shows no more.
#[test]
fn a_file_without_a_text_has_nothing_to_compare() {
    let (place, mut driven) = two_states("binary");
    place.write("app/a.rs", b"\x00\xFF\x00");
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    let said = shown(&mut driven, 256.0, 1200.0).join(" ");
    assert!(said.contains("contains no text to compare"), "{said}");
    driven.key(Key::Enter);
    driven.run(Command::NextDifference);
    assert!(!driven.workspace.tabs[0].doc().is_text());
    // With a text again the states are back.
    place.write("app/a.rs", NOW);
    driven.send(&Event::FilesChanged);
    driven.send(&Event::Tick);
    assert!(page(&driven).chosen.is_some());
}

/// The page waits for the text of a file that is still being read, before it says
/// which state is another one.
#[test]
fn the_page_waits_for_the_text_of_its_file() {
    let (place, mut driven) = window_with("waits", "");
    let long = numbered(8_000);
    place.write("app/long.txt", &long);
    had(
        &driven,
        &place,
        "app/long.txt",
        &[("older\n", 9_000), (&long, 5_000)],
    );
    driven.send(&Event::FilesChanged);
    let mut held = hold(&driven.workspace);
    driven.choose_in_tree("long.txt");
    driven.run(Command::FileHistory);
    held.at();
    driven.send(&Event::Tick);
    let said = shown(&mut driven, 256.0, 1200.0).concat();
    assert_eq!((page(&driven).entries.len(), said.trim()), (0, ""));
    held.open();
    driven.wait_for(1);
    driven.send(&Event::Tick);
    assert_eq!(page(&driven).entries.len(), 2);
    // The latest state is that of the file.
    assert_eq!(page(&driven).chosen_entry(), Some(1));
}

#[test]
fn the_time_of_a_state_is_that_of_the_user() {
    let (_place, driven) = two_states("clock");
    let entry = &page(&driven).entries[0];
    let local = entry.since() / 1000 + 3_600;
    let minutes = local.rem_euclid(86_400) / 60;
    let shown = i64::from(entry.moment.hour) * 60 + i64::from(entry.moment.minute);
    assert_eq!(shown, minutes);
    assert!(millis(SystemTime::now()) - entry.since() < 4_100_000);
}
