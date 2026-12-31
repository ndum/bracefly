use std::sync::Arc;

use super::*;
use crate::access::Span;
use crate::composition::Composition;
use crate::file::Lock;
use crate::testing::Place;
use crate::ui::{App as _, Wheel, WheelUnit};
use crate::workspace::describing_tests::described;
use crate::workspace::driven::{Driven, PRESS, folder, started, whole_window, window};

const TIDE: &str = "fn tide_at(hour: u32) -> u32 {\n    let height = hour * 2;\n    height\n}\n";

/// A window with these files, the first one in front with its cursor at the
/// end.
fn typing(test: &str, files: &[(&str, &str)]) -> (Place, Driven) {
    let place = folder(&format!("completion-{test}"), files);
    let mut driven = Driven::new(&place);
    for (name, _) in files.iter().rev() {
        driven.open(&place, name);
    }
    driven.at_end();
    (place, driven)
}

impl Driven {
    fn at_end(&mut self) {
        self.send(&Event::Key {
            key: Key::End,
            modifiers: Modifiers {
                control: true,
                ..Modifiers::default()
            },
        });
    }

    /// The words of the list, the chosen one in brackets; none without a list.
    fn words(&self) -> Vec<String> {
        let shown = self.workspace.completing.shown();
        shown.map_or_else(Vec::new, |shown| {
            let words = shown.words.iter().enumerate();
            let word = |(index, word): (usize, &Suggestion)| {
                if index == shown.choice.chosen {
                    format!("[{}]", word.text)
                } else {
                    word.text.clone()
                }
            };
            words.map(word).collect()
        })
    }

    /// The text behind that of the file.
    fn added(&self) -> String {
        self.whole_text().split_off(TIDE.len())
    }
}

/// A turn of the wheel by so many notches.
fn turn(down: f32) -> Wheel {
    Wheel {
        down,
        right: 0.0,
        unit: WheelUnit::Notches(3.0),
    }
}

#[test]
fn a_word_of_two_letters_brings_the_list_and_a_key_takes_a_word() {
    let (_place, mut driven) = typing("tab", &[("tide.rs", TIDE)]);
    driven.typed("h");
    assert_eq!(driven.words(), [""; 0]);
    driven.typed("e");
    assert_eq!(driven.words(), ["[height]"]);
    assert!(driven.key(Key::Tab));
    assert_eq!(
        (driven.added().as_str(), driven.words()),
        ("height", vec![])
    );
    // It is one step of undo, before which the letters stand.
    driven.typed(" hou");
    assert_eq!(driven.words(), ["[hour]"]);
    assert!(driven.key(Key::Enter));
    assert_eq!(driven.added(), "height hour");
    driven.run(Command::Undo);
    assert_eq!(driven.added(), "height hou");
    // The keywords are there too, the library behind them, and the arrows choose.
    driven.typed(" re");
    let library = ["Result", "RefCell", "Ref"];
    assert_eq!(
        driven.words(),
        [&["[ref]", "return"][..], &library].concat()
    );
    driven.key(Key::Down);
    assert_eq!(
        driven.words(),
        [&["ref", "[return]"][..], &library].concat()
    );
    driven.key(Key::Tab);
    assert_eq!(driven.added(), "height hou return");
}

#[test]
fn enter_ends_the_line_behind_a_whole_word() {
    let text = "let tide = 1;\nlet tides = 2;\nlet tidal = 3;\nlet fortune = 4;\n";
    let (_place, mut driven) = typing("enter", &[("tide.rs", text)]);
    driven.typed("tide");
    assert_eq!(driven.words(), ["[tides]"]);
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\ntide\n"));
    // Whoever chooses one in the list wants it.
    driven.typed("tid");
    assert_eq!(driven.words(), ["[tide]", "tidal", "tides"]);
    driven.typed("e");
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\ntide\ntides"));
    // A keyword is whole, and what nobody knows is not.
    driven.key(Key::Enter);
    driven.typed("fo");
    assert_eq!(driven.words(), ["[fortune]", "for", "format!"]);
    driven.typed("r");
    assert_eq!(driven.words(), ["[fortune]", "format!"]);
    driven.key(Key::Enter);
    driven.typed("whe");
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\nfor\nwhere"));
    // Two letters can be a name that is too short to be known.
    driven.typed(" re");
    assert_eq!(driven.words()[..2], ["[ref]", "return"]);
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\nwhere re\n"));
    driven.typed("re");
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\nwhere re\nreturn"));
    driven.typed(" re");
    driven.run(Command::CompleteWord);
    assert_eq!(driven.words()[..2], ["[return]", "ref"]);
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("\nreturn return"));
}

#[test]
fn what_is_typed_on_narrows_the_list_and_everything_else_closes_it() {
    let (_place, mut driven) = typing("narrow", &[("tide.rs", TIDE)]);
    driven.typed("t");
    assert_eq!(driven.words(), [""; 0]);
    driven.typed("i");
    assert_eq!(driven.words(), ["[tide_at]"]);
    driven.typed("x");
    assert_eq!(driven.words(), [""; 0]);
    // A step back brings it again.
    driven.key(Key::Backspace);
    assert_eq!(driven.words(), ["[tide_at]"]);
    driven.key(Key::Backspace);
    assert_eq!(driven.words(), [""; 0]);
    driven.typed("i");
    assert_eq!(driven.words(), ["[tide_at]"]);
    // The end of the word ends the list, and so does a move.
    driven.typed(";");
    assert_eq!(driven.words(), [""; 0]);
    driven.typed(" ti");
    driven.key(Key::Left);
    assert_eq!(driven.words(), [""; 0]);
    driven.key(Key::Right);
    assert_eq!(driven.words(), [""; 0]);
    // Escape closes it for the word and nothing else.
    driven.typed("d");
    driven.key(Key::Backspace);
    driven.typed(" ti");
    assert_eq!(driven.words(), ["[tide_at]"]);
    assert!(driven.key(Key::Escape));
    driven.typed("d");
    assert_eq!(driven.words(), [""; 0]);
    driven.typed(" ti");
    // A name that is defined comes before a word that is nearer.
    assert_eq!(driven.words(), ["[tide_at]", "tid"]);
    // The keys can go elsewhere by themselves, as when a program stops.
    driven.workspace.keys = Keys::Lower;
    driven.send(&Event::Gathered);
    assert_eq!(driven.words(), [""; 0]);
    driven.workspace.keys = Keys::Text;
    // A press in the text, another window, a menu.
    driven.click(500.0, 60.0);
    assert_eq!(driven.words(), [""; 0]);
    for event in [
        Event::Focus(false),
        Event::MenuOpen(Some(0)),
        Event::Command(Command::QuickOpen),
        Event::Command(Command::SelectAll),
    ] {
        driven.at_end();
        driven.typed(" ti");
        assert_eq!(driven.words(), ["[tide_at]", "tid"], "{event:?}");
        driven.send(&event);
        assert_eq!(driven.words(), [""; 0], "{event:?}");
        driven.key(Key::Escape);
    }
}

#[test]
fn prose_comments_and_strings_have_the_list_only_when_it_is_asked_for() {
    let files = [("notes.md", "tides and tidal\n"), ("tide.rs", TIDE)];
    let (_place, mut driven) = typing("prose", &files);
    driven.typed("tid");
    assert_eq!(driven.words(), [""; 0]);
    assert!(driven.run(Command::CompleteWord));
    assert_eq!(driven.words(), ["[tidal]", "tides", "tide_at"]);
    // It goes on with the word, down to its first letter and before.
    for _ in 0..3 {
        driven.key(Key::Backspace);
    }
    assert_eq!(driven.words().len(), 8, "{:?}", driven.words());
    driven.typed("tides");
    assert_eq!(driven.words(), [""; 0]);
    driven.go_to("tide.rs");
    driven.at_end();
    driven.typed("// ti");
    assert_eq!(driven.words(), [""; 0]);
    driven.run(Command::CompleteWord);
    // Enter takes the word because somebody asked for one.
    driven.key(Key::Enter);
    assert!(driven.whole_text().ends_with("// tide_at"));
    // The tree and a page have no words, and neither has a text that cannot be
    // changed.
    driven.workspace.keys = Keys::Tree;
    assert!(!driven.run(Command::CompleteWord));
    for page in [Command::Settings, Command::Licenses] {
        driven.run(page);
        assert!(!driven.run(Command::CompleteWord), "{page:?}");
    }
    driven.go_to("tide.rs");
    driven.at_end();
    assert!(driven.run(Command::CompleteWord));
    driven.key(Key::Escape);
    let index = driven.workspace.tabs.active_index();
    driven.workspace.tabs[index].doc_mut().lock = Some(Lock::Denied);
    assert!(!driven.run(Command::CompleteWord));
}

#[test]
fn a_word_that_was_taken_is_saved_like_one_that_was_typed() {
    let (place, mut driven) = typing("saved", &[("tide.rs", TIDE)]);
    driven.typed("he");
    driven.run(Command::Save);
    let is_due = |driven: &Driven| driven.workspace.tabs[0].doc().unsaved.is_some();
    assert!(!is_due(&driven));
    driven.run(Command::CompleteWord);
    assert!(!is_due(&driven));
    driven.key(Key::Tab);
    assert!(is_due(&driven));
    driven.run(Command::Save);
    let saved = std::fs::read_to_string(place.join("tide.rs")).expect("the file");
    assert_eq!(saved, format!("{TIDE}height"));
}

/// What an input method composes has proposals of its own.
#[test]
fn a_composition_closes_the_list() {
    let (_place, mut driven) = typing("composing", &[("a.rs", TIDE)]);
    driven.typed("ti");
    assert!(!driven.words().is_empty());
    let composed = Composition::new("\u{65E5}", 0..0, 1);
    driven.send(&Event::Composition(composed));
    assert!(driven.words().is_empty());
}

/// A file that is no text has no words, also while it shows as one.
#[test]
fn a_file_that_only_shows_as_text_offers_none() {
    let files = [("a.rs", "let tideway = 1;\n"), ("b.md", "tideland\n")];
    let (place, mut driven) = typing("made-text", &files);
    place.write("c.bin", b"\0\xFF tidemark \xFF");
    driven.open(&place, "c.bin");
    driven.key(Key::Enter);
    assert!(driven.whole_text().contains("tidemark"));
    driven.go_to("a.rs");
    driven.at_end();
    driven.typed("tid");
    assert_eq!(driven.words(), ["[tideway]", "tideland"]);
}

#[test]
fn the_words_of_the_other_texts_are_offered_after_those_of_this_one() {
    let files = [
        ("a.rs", "let tideway = 1;\n"),
        ("b.rs", "let tidemark = 1;\n"),
        ("c.md", "tideland\n"),
    ];
    let (place, mut driven) = typing("others", &files);
    driven.typed("tid");
    // Those in the same language come first.
    assert_eq!(driven.words(), ["[tideway]", "tidemark", "tideland"]);
    driven.key(Key::Escape);
    let known = driven.workspace.completing.kept.clone();
    assert_eq!(known.len(), 2);
    // They are read once, and again after a change.
    driven.typed(" tid");
    let again = &driven.workspace.completing.kept;
    let is_same = |one: &Kept, other: &Kept| Arc::ptr_eq(&one.words, &other.words);
    assert!(
        known
            .iter()
            .zip(again)
            .all(|(one, other)| is_same(one, other))
    );
    driven.go_to("b.rs");
    driven.typed("tidings ");
    driven.go_to("a.rs");
    driven.at_end();
    driven.typed(" tid");
    assert_eq!(
        driven.words(),
        ["[tideway]", "tidemark", "tidings", "tideland"]
    );
    // What closes has no words any more.
    driven.go_to("b.rs");
    driven.run(Command::CloseTab);
    driven.go_to("a.rs");
    driven.at_end();
    driven.typed(" tid");
    assert_eq!(driven.words(), ["[tideway]", "tideland"]);
    drop(place);
}

#[test]
fn the_setting_leaves_only_the_command() {
    let place = folder("completion-setting", &[("tide.rs", TIDE)]);
    place.write("own/settings.toml", "complete_words = false\n");
    let mut windows = started(&place, None, &[], crate::ui::Language::English);
    let mut driven = windows.pop().expect("a window");
    driven.open(&place, "tide.rs");
    driven.at_end();
    driven.typed("he");
    assert_eq!(driven.words(), [""; 0]);
    driven.run(Command::CompleteWord);
    assert_eq!(driven.words(), ["[height]"]);
    driven.typed("i");
    assert_eq!(driven.words(), ["[height]"]);
    // The next word has none, even one that comes at once.
    driven.send(&Event::Text(" he".to_owned()));
    assert_eq!(driven.words(), [""; 0]);
    driven.typed(" he");
    assert_eq!(driven.words(), [""; 0]);
}

#[test]
fn several_cursors_get_the_same_word() {
    let (_place, mut driven) = typing("cursors", &[("tide.rs", "let height = 1;\n\n\n")]);
    driven.key(Key::Up);
    driven.run(Command::AddCursorBelow);
    driven.typed("he");
    assert_eq!(driven.words(), ["[height]"]);
    driven.typed("i");
    driven.key(Key::Tab);
    assert_eq!(driven.whole_text(), "let height = 1;\n\nheight\nheight");
}

/// A screen reader can put the cursor elsewhere while the list shows. Nothing there is the
/// word that was typed.
#[test]
fn a_cursor_that_a_screen_reader_moves_ends_the_list() {
    let text = "let height = 1;\n\u{6F22}\u{6F22}\n";
    let (_place, mut driven) = typing("reader", &[("tide.rs", text)]);
    driven.typed("he");
    assert_eq!(driven.words(), ["[height]"]);
    driven.send(&Event::Select(Span::at(16 + 3)));
    assert_eq!(driven.words(), [""; 0]);
    driven.key(Key::Tab);
    let expected = "let height = 1;\n\u{6F22}  \u{6F22}\nhe";
    assert_eq!(driven.whole_text(), expected);
}

#[test]
fn the_list_stands_below_the_word_and_takes_the_mouse() {
    let (_place, mut driven) = typing("mouse", &[("tide.rs", TIDE)]);
    driven.typed("xx re");
    let view = window();
    let (places, left) = driven.workspace.completion_places(&view).expect("a list");
    // The words begin where the word begins.
    let text = driven.workspace.active_view().expect("a view");
    let (area, inner) = driven.workspace.text_area(&view).expect("an area");
    let word = text.rect_of(TIDE.len() + 3, &inner).expect("a place");
    drop(text);
    assert!((area.x + word.x - left).abs() < 1.0);
    assert!((places.top - (area.y + word.y + word.height)).abs() < 1.0);
    // They are drawn over the text.
    let frame = driven.workspace.frame(&whole_window());
    let layer = frame.layers.last().expect("a layer");
    let first: String = layer
        .glyphs
        .iter()
        .take(6)
        .map(|glyph| glyph.character)
        .collect();
    assert_eq!(first, "refret");
    assert_eq!(driven.workspace.completion_area(&view), Some(places.area()));
    // A press on the second row takes its word, and the second press of a
    // double click does nothing in the text.
    let (x, y) = (left + 4.0, places.row_top(1, &view) + 4.0);
    driven.mouse(PRESS, x, y);
    assert_eq!(driven.added(), "xx return");
    let cursor = driven.workspace.active_view().expect("a view").cursor;
    driven.mouse(MouseAction::Press { clicks: 2 }, x, y);
    let view = driven.workspace.active_view().expect("a view");
    assert_eq!((view.cursor, view.selected()), (cursor, None));
}

#[test]
fn a_long_list_scrolls_and_keeps_inside_the_text() {
    let words: String = (10..60).map(|number| format!("tide{number}\n")).collect();
    let (_place, mut driven) = typing("long", &[("tide.rs", &words)]);
    driven.typed("ti");
    assert_eq!(driven.words().len(), 50);
    let view = window();
    let (places, _) = driven.workspace.completion_places(&view).expect("a list");
    // Below the last lines there is no room.
    let (area, _) = driven.workspace.text_area(&view).expect("an area");
    assert!(places.top >= area.y && places.top + places.height <= area.y + area.height);
    assert_eq!(places.rows, 12);
    driven.key(Key::PageDown);
    driven.key(Key::Down);
    let shown = driven.workspace.completing.shown().expect("a list");
    assert_eq!((shown.choice.chosen, shown.choice.first), (12, 1));
    // The wheel scrolls it and leaves the choice.
    let (x, y) = (places.left + 4.0, places.list_top + 4.0);
    driven.send(&Event::Scroll {
        wheel: turn(1.0),
        x,
        y,
    });
    let shown = driven.workspace.completing.shown().expect("a list");
    assert_eq!(shown.choice.chosen, 12);
    assert!(shown.choice.first > 1);
    // Beside it the wheel scrolls the text, which closes it.
    driven.send(&Event::Scroll {
        wheel: turn(-1.0),
        x: area.x + area.width - 40.0,
        y: area.y + 10.0,
    });
    assert_eq!(driven.words(), [""; 0]);
}

#[test]
fn a_text_that_another_window_changes_has_no_list_any_more() {
    let (place, mut driven) = typing("stale", &[("tide.rs", TIDE)]);
    let mut other = driven.beside(&place, "tide.rs");
    driven.typed("he");
    assert_eq!(driven.words(), ["[height]"]);
    other.at_end();
    other.key(Key::Backspace);
    other.typed("x");
    // Before this window hears of it, a key takes no word into the new text.
    driven.key(Key::Tab);
    assert_eq!(driven.words(), [""; 0]);
    assert!(driven.whole_text().starts_with(TIDE));
    assert!(!driven.added().contains("height"));
    // Nor does the list stay once it hears of a change.
    other.run(Command::SelectAll);
    other.typed("größe");
    driven.at_end();
    driven.typed(" gr");
    assert_eq!(driven.words(), ["[größe]"]);
    other.typed("n");
    driven.send(&Event::TextsChanged);
    assert_eq!(driven.words(), [""; 0]);
}

const HARBOR: &str = "\
pub struct Harbor {
    pub name: String,
    rows: Vec<u32>,
}

impl Harbor {
    pub fn new(name: &str) -> Self {
        todo!()
    }

    pub fn tides(&self, days: usize) -> &[u32] {
        &self.rows
    }
}
";

/// The rows of the list: the letter of what each name stands for, the name with what it
/// takes, and its type.
fn rows(driven: &Driven) -> Vec<String> {
    let row = |own: &Suggestion| {
        let letter = own.kind.map_or('-', |kind| {
            let kind = format!("{kind:?}");
            kind.chars().next().unwrap_or('?')
        });
        let row = format!("{letter} {}{} {}", own.text, own.takes, own.gives);
        row.trim_end().to_owned()
    };
    let shown = driven.workspace.completing.shown();
    shown.map_or_else(Vec::new, |shown| shown.words.iter().map(row).collect())
}

#[test]
fn what_belongs_to_a_value_comes_with_its_dot() {
    let main =
        "fn main() {\n    let harbor = Harbor::new(\"a\");\n    let unknown = other();\n    \n}\n";
    let text = format!("{HARBOR}{main}");
    let (_place, mut driven) = typing("members", &[("main.rs", &text)]);
    for _ in 0..2 {
        driven.key(Key::Up);
    }
    driven.key(Key::End);
    driven.typed("harbor");
    assert_eq!(rows(&driven), ["T Harbor"]);
    driven.typed(".");
    let all = [
        "F name String",
        "F rows Vec<u32>",
        "F tides(days: usize) &[u32]",
    ];
    assert_eq!(rows(&driven), all);
    // Nothing is typed yet: Enter ends the line, and a key that chooses takes.
    driven.key(Key::Enter);
    assert!(driven.whole_text().contains("    harbor.\n"));
    driven.run(Command::Undo);
    driven.key(Key::Backspace);
    assert!(rows(&driven).is_empty());
    driven.typed(".");
    driven.key(Key::Down);
    driven.key(Key::Enter);
    assert!(driven.whole_text().contains("    harbor.rows\n"));
    // One letter is enough for Enter, but a whole name ends the line.
    driven.typed(";harbor.t");
    assert_eq!(rows(&driven), all[2..]);
    driven.key(Key::Backspace);
    assert_eq!(rows(&driven), all);
    driven.typed("t");
    driven.key(Key::Enter);
    assert!(driven.whole_text().contains("harbor.tides\n"));
    driven.typed(";harbor.name");
    driven.key(Key::Enter);
    assert!(driven.whole_text().contains("harbor.name\n"));
    // The type has what makes an object, and Escape closes the list for the word.
    driven.typed("Harbor::");
    assert_eq!(rows(&driven)[0], "F new(name: &str) Self");
    driven.key(Key::Escape);
    driven.typed("n");
    assert!(rows(&driven).is_empty());
    // Of something that is not known the words that stand behind a dot are offered,
    // once two letters say which.
    driven.typed(";unknown.");
    assert!(rows(&driven).is_empty());
    driven.typed("ti");
    assert_eq!(rows(&driven), ["- tides"]);
    // A range and a number have no members.
    for text in [";0..", ";1.", ";\"a. ", ";// harbor."] {
        driven.key(Key::End);
        driven.typed(text);
        assert!(rows(&driven).is_empty(), "{text}");
    }
}

#[test]
fn the_files_of_the_folder_have_names_too() {
    let files = [
        ("main.rs", "fn main() {\n    \n}\n"),
        ("src/harbor.rs", HARBOR),
        ("notes.md", "Harbors\n"),
        ("tools.rs", "pub fn toolbox() {}\n"),
        ("more.rs", "pub fn toolchest() {}\n"),
        ("a.py", ""),
        ("b.py", "def toolbar(name): pass\n"),
    ];
    let place = folder("completion-folder", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "main.rs");
    driven.at_end();
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::End);
    driven.typed("har");
    assert_eq!(rows(&driven), ["T Harbor"]);
    driven.key(Key::Tab);
    driven.typed("::");
    assert_eq!(
        rows(&driven),
        [
            "F new(name: &str) Self",
            "F tides(&self, days: usize) &[u32]"
        ]
    );
    // A file that changed is read again once the system says so.
    let more = HARBOR.replace(
        "    pub fn new(",
        "    pub fn close() {}\n\n    pub fn new(",
    );
    place.write("src/harbor.rs", &more);
    driven.typed("x;Harbor::");
    assert_eq!(rows(&driven).len(), 2);
    driven.send(&Event::FilesChanged);
    driven.typed("x;Harbor::");
    assert_eq!(rows(&driven)[0], "F close()");
    // What an open text says counts before what is saved of it.
    driven.open(&place, "src/harbor.rs");
    driven.at_end();
    driven.typed("impl Harbor { pub fn far() {} }");
    driven.go_to("main.rs");
    driven.typed("x;Harbor::f");
    assert_eq!(rows(&driven), ["F far()"]);
    // The files can be read after the bracket of a call.
    place.write("call.rs", "fn main() {\n    Harbor::new\n}\n");
    let mut other = Driven::new(&place);
    other.open(&place, "call.rs");
    other.key(Key::Down);
    other.key(Key::End);
    other.typed("(");
    assert_eq!(other.parameters(), ["new([name: &str]) Self"]);
    // What an open text no longer has does not come back from its file.
    driven.open(&place, "tools.rs");
    driven.run(Command::SelectAll);
    driven.typed("fn main() { toolb");
    assert!(rows(&driven).is_empty());
    driven.typed("; toolc");
    assert_eq!(rows(&driven), ["F toolchest()"]);
    // Another language has files of its own.
    driven.open(&place, "a.py");
    driven.typed("toolb");
    assert_eq!(rows(&driven)[0], "F toolbar(name)");
    driven.open(&place, "main.rs");
    driven.at_end();
    driven.typed("toolc");
    assert_eq!(rows(&driven), ["F toolchest()"]);
    // Prose reads no files.
    driven.open(&place, "notes.md");
    assert!(driven.workspace.completing.files.is_for("rs"));
    driven.at_end();
    driven.typed("Harb");
    driven.run(Command::CompleteWord);
    assert!(driven.workspace.completing.files.is_for("rs"));
}

#[test]
fn the_scripts_of_a_page_have_names_as_well() {
    let page = "<p title=\"a\">it's here {</p>\n<script>\nconst names = ['a'];\nfunction find(tides) {}\n\n</script>\n";
    let (_place, mut driven) = typing("page", &[("page.html", page)]);
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.typed("names.po");
    assert_eq!(rows(&driven), ["F pop() string | undefined"]);
    driven.typed("p();fin");
    assert_eq!(rows(&driven), ["F find(tides)", "- finally"]);
    driven.typed("d(");
    assert_eq!(driven.parameters(), ["find([tides])"]);
    // The text of the page has none.
    driven.at_end();
    driven.typed("<p>names.");
    assert!(rows(&driven).is_empty());
}

#[test]
fn another_first_letter_has_other_names() {
    let (_place, mut driven) = typing("letters", &[("tide.rs", TIDE)]);
    driven.typed("t");
    driven.run(Command::CompleteWord);
    assert_eq!(driven.words()[0], "[tide_at]");
    driven.key(Key::Backspace);
    driven.typed("pr");
    let print = ["F println!(format, …)", "F print!(format, …)"];
    assert_eq!(rows(&driven)[..2], print);
}

#[test]
fn a_screen_reader_hears_what_a_name_stands_for() {
    let text = format!("{HARBOR}fn main(harbor: Harbor) {{ harbor");
    let (_place, mut driven) = typing("told", &[("main.rs", &text)]);
    driven.typed(".t");
    let window = described(&mut driven.workspace, &whole_window());
    let row = { window.nodes().iter() }.find(|node| node.part.name == "tides");
    let about = &row.expect("a row").part.about;
    assert_eq!(about, "suggestion, function, (days: usize), &[u32]");
    driven.key(Key::Tab);
    driven.typed("(");
    let window = described(&mut driven.workspace, &whole_window());
    let is_box = |name: &str| name == "tides(days: usize) &[u32]";
    let row = { window.nodes().iter() }.find(|node| is_box(&node.part.name));
    assert_eq!(row.expect("a box").part.about, "days: usize");
}

impl Driven {
    /// What the box above a call shows, with what is typed in brackets.
    fn parameters(&self) -> Vec<String> {
        let hint = self.workspace.completing.hint.as_ref();
        let rows = hint.map_or_else(Vec::new, |hint| hint.shown());
        let row = |(way, place): (&crate::names::Way, Option<usize>)| {
            let takes = way.takes.iter().enumerate().map(|(index, own)| {
                if place == Some(index) {
                    format!("[{own}]")
                } else {
                    own.clone()
                }
            });
            let takes = takes.collect::<Vec<_>>().join(", ");
            format!("{}({takes}) {}", way.name, way.gives)
                .trim_end()
                .to_owned()
        };
        rows.into_iter().map(row).collect()
    }
}

#[test]
fn a_call_shows_what_the_function_takes() {
    let text = format!(
        "{TIDE}fn draw(name: &str, rows: &[u32]) {{}}\n// (a call\nfn main() {{\n    \n}}\n"
    );
    let (_place, mut driven) = typing("parameters", &[("tide.rs", &text)]);
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::End);
    let shows = |driven: &mut Driven, typed: &str, expected: &[&str]| {
        driven.typed(typed);
        assert_eq!(driven.parameters(), expected, "{typed}");
    };
    let draw = "draw([name: &str], rows: &[u32])";
    let rows = "draw(name: &str, [rows: &[u32]])";
    shows(&mut driven, "draw(", &[draw]);
    // A bracket and a comma in a string count for nothing.
    shows(&mut driven, "\"a, (b", &[draw]);
    driven.key(Key::End);
    shows(&mut driven, ", ", &[]);
    driven.key(Key::Left);
    driven.key(Key::Left);
    assert!(driven.parameters().is_empty());
    driven.key(Key::Left);
    driven.typed(",");
    assert_eq!(driven.parameters(), [rows]);
    // A call in the call, and back to the outer one.
    shows(&mut driven, " &[tide_at(", &["tide_at([hour: u32]) u32"]);
    shows(&mut driven, "3)", &[rows]);
    shows(&mut driven, "]", &[rows]);
    // Escape closes it for the call, and the command brings it back.
    assert!(driven.key(Key::Escape));
    assert!(driven.parameters().is_empty());
    driven.typed(" ");
    assert!(driven.parameters().is_empty());
    driven.run(Command::ShowParameters);
    assert_eq!(driven.parameters(), [rows]);
    // It goes with the end of the call, and is not there where a function is defined.
    shows(&mut driven, ")", &[]);
    shows(&mut driven, ";\nfn tide_at(", &[]);
}

#[test]
fn a_choice_stays_when_more_is_known() {
    let (_place, mut driven) = typing("choice", &[("tide.rs", TIDE)]);
    driven.typed("re");
    driven.key(Key::Down);
    driven.key(Key::Down);
    let before = driven.words();
    assert_eq!(before[2], "[Result]");
    driven.workspace.gather_again(&mut driven.platform);
    driven.send(&Event::Gathered);
    assert_eq!(driven.words(), before);
    // Enter takes it, because somebody chose it.
    driven.key(Key::Enter);
    assert_eq!(driven.added(), "Result");
    // Without a choice the first one stands there again.
    driven.typed(" re");
    driven.workspace.gather_again(&mut driven.platform);
    driven.send(&Event::Gathered);
    assert_eq!(driven.words()[0], "[ref]");
}

#[test]
fn the_way_that_takes_as_many_comes_first_and_escape_does_nothing_else() {
    let text = "class Chart\n{\n    void Draw(int first) {}\n    void Draw(int first, int other) {}\n    void Run()\n    {\n        \n        \n    }\n}\n";
    let (_place, mut driven) = typing("ways", &[("Chart.cs", text)]);
    for _ in 0..4 {
        driven.key(Key::Up);
    }
    driven.key(Key::End);
    driven.run(Command::AddCursorBelow);
    driven.typed("Draw(");
    let (one, two) = ("Draw([int first])", "Draw([int first], int other)");
    assert_eq!(driven.parameters(), [one, two]);
    driven.typed("1, ");
    let (one, two) = ("Draw(int first)", "Draw(int first, [int other])");
    assert_eq!(driven.parameters(), [two, one]);
    let cursors = |driven: &Driven| {
        let tab = driven.workspace.tabs.active().expect("a tab");
        tab.doc_mut().view_of(tab.id).cursor_count()
    };
    assert_eq!(cursors(&driven), 2);
    assert!(driven.key(Key::Escape));
    assert!(driven.parameters().is_empty());
    assert_eq!(cursors(&driven), 2);
    driven.key(Key::Escape);
    assert_eq!(cursors(&driven), 1);
}
