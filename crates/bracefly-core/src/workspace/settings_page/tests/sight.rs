//! What of the page shows in a window that is too low for all of it, and
//! that every window can show some of it.

use super::*;
use crate::frame::Family;
use crate::testing::{Random, turn};
use crate::ui::MouseAction;
use crate::workspace::driven::FILE;
use crate::workspace::page::Way;
use crate::workspace::settings_page::Around;

/// A window that shows about half of the section of the saving.
fn low() -> Viewport {
    Viewport {
        height: 340,
        ..whole_window()
    }
}

/// The page in the window [`low`], with the keys at the setting `name`.
fn low_page(test: &str, name: &str) -> (Place, Driven) {
    let place = folder(&format!("page-sight-{test}"), &[]);
    let mut driven = page(&place, Language::English);
    driven.window = Some(low());
    driven.workspace.frame(&low());
    driven.go(name);
    (place, driven)
}

impl Driven {
    /// How many thumbs of scroll bars show.
    fn thumbs(&mut self) -> usize {
        let palette = window().palette();
        let frame = self.drawn();
        let quads = frame.overlay.quads.iter();
        let thumbs = [palette.thumb, palette.thumb_held];
        quads.filter(|quad| thumbs.contains(&quad.color)).count()
    }

    /// The first line that shows.
    fn first(&self) -> usize {
        self.the_page().down.whole
    }

    /// Whether all of the row of the setting `name` shows.
    fn is_whole(&self, name: &str) -> bool {
        let (page, _) = self.page_area(&self.above());
        let row = self.place_of(on(name, Part::Itself));
        row.y >= page.y && row.y + row.height <= page.y + page.height
    }

    fn turn(&mut self, lines: f32) -> bool {
        self.send(&turn(lines, 600.0, 200.0))
    }
}

/// The settings of the saving, in their order.
const SAVING: [&str; 10] = [
    "auto_save",
    "auto_save_delay",
    "format_on_save",
    "trim_trailing_whitespace",
    "insert_final_newline",
    "local_history",
    "restore_windows",
    "end_of_line",
    "highlight_file_limit",
    "highlight_line_limit",
];

#[test]
fn a_key_brings_the_chosen_row_into_sight() {
    let (_place, mut driven) = low_page("keys", "auto_save");
    assert_eq!(driven.first(), 0);
    let mut before = 0;
    for name in &SAVING[1..] {
        while driven.setting() != *name {
            driven.key(Key::Down);
        }
        assert!(driven.is_whole(name), "{name}");
        // It scrolls no further than it has to.
        assert!(
            driven.first() >= before && driven.first() < before + 9,
            "{name}"
        );
        before = driven.first();
    }
    assert!(before > 10);
    for name in SAVING.iter().rev().skip(1) {
        while driven.setting() != *name {
            driven.key(Key::Up);
        }
        assert!(driven.is_whole(name), "{name}");
    }
    // The title is back with the first one.
    assert_eq!(driven.first(), 0);
    // To both ends, and by pages.
    driven.key(Key::End);
    assert_eq!(driven.setting(), "highlight_line_limit");
    assert!(driven.is_whole("highlight_line_limit"));
    driven.key(Key::Home);
    assert_eq!((driven.setting(), driven.first()), ("auto_save", 0));
    // A page is what shows but for two lines, which are four rows here.
    driven.key(Key::PageDown);
    assert_eq!(driven.setting(), "insert_final_newline");
    driven.key(Key::PageUp);
    assert_eq!(driven.setting(), "auto_save");
    // On macOS these keys are commands that scroll.
    driven.run(Command::ScrollToEnd);
    assert_eq!(driven.setting(), "highlight_line_limit");
    driven.run(Command::ScrollPageUp);
    assert_ne!(driven.setting(), "highlight_line_limit");
    driven.run(Command::ScrollToStart);
    assert_eq!(driven.setting(), "auto_save");
}

#[test]
fn the_wheel_scrolls_and_the_next_key_brings_the_row_back() {
    let (_place, mut driven) = low_page("wheel", "auto_save");
    assert!(driven.turn(5.0));
    assert_eq!((driven.setting(), driven.first()), ("auto_save", 5));
    assert!(driven.turn(500.0));
    let last = driven.first();
    assert!(!driven.turn(3.0));
    assert!(driven.turn(-5.0));
    assert_eq!(driven.first(), last - 5);
    // A press chooses what it is on and leaves the page where it is.
    driven.press_name("restore_windows");
    assert_eq!(
        (driven.setting(), driven.first()),
        ("restore_windows", last - 5)
    );
    driven.press_on("restore_windows", Part::Main);
    assert_eq!(driven.first(), last - 5);
    driven.turn(-500.0);
    assert_eq!(driven.first(), 0);
    // A key that changes the setting brings it back as one that goes on does.
    assert!(!driven.is_whole("restore_windows"));
    driven.key(Key::Right);
    assert!(driven.is_whole("restore_windows"));
    driven.go("highlight_line_limit");
    driven.turn(-500.0);
    driven.key(Key::Enter);
    assert!(driven.typed_number().is_some());
    assert!(driven.is_whole("highlight_line_limit"));
}

/// Where the sections do not all show the wheel over them scrolls them, and
/// otherwise the rows.
#[test]
fn the_sections_scroll_in_a_very_low_window() {
    let (_place, mut driven) = low_page("sections", "auto_save");
    let over = |driven: &mut Driven| driven.send(&turn(3.0, 100.0, 100.0));
    driven.window = Some(whole_window());
    driven.window = Some(Viewport {
        height: 460,
        ..whole_window()
    });
    driven.drawn();
    assert!(over(&mut driven));
    assert_eq!((driven.first(), driven.the_page().beside.whole), (3, 0));
    driven.window = Some(Viewport {
        height: 200,
        ..whole_window()
    });
    driven.drawn();
    // Its bar shows for a while.
    driven.workspace.bars.run_out();
    driven.send(&Event::Tick);
    assert_eq!(driven.thumbs(), 0);
    assert!(over(&mut driven));
    assert_eq!((driven.the_page().beside.whole, driven.thumbs()), (3, 1));
    let last = |driven: &mut Driven| {
        let (area, _) = driven.page_area(&driven.above());
        let own = driven.place_of(Target::Section(Section::Keys));
        own.y + own.height <= area.y + area.height
    };
    assert!(!last(&mut driven));
    for _ in 0..4 {
        over(&mut driven);
    }
    assert!(last(&mut driven));
    driven.press_target(Target::Section(Section::Keys));
    assert_eq!(driven.section().0, Section::Keys);
    // It goes back once all of them show.
    driven.window = Some(whole_window());
    driven.drawn();
    assert_eq!(driven.the_page().beside.whole, 0);
}

#[test]
fn another_height_keeps_the_row_in_sight() {
    let (_place, mut driven) = low_page("height", "highlight_line_limit");
    assert!(driven.first() > 0);
    // In a high window all of the section shows, from its start.
    driven.window = Some(whole_window());
    driven.drawn();
    assert_eq!(driven.first(), 0);
    driven.window = Some(low());
    driven.drawn();
    assert!(driven.is_whole("highlight_line_limit"));
    // Once the user scrolled away from it, the page stays where it is.
    driven.turn(-500.0);
    driven.window = Some(Viewport {
        height: 380,
        width: 1200,
        ..low()
    });
    driven.drawn();
    assert_eq!(driven.first(), 0);
}

#[test]
fn what_lies_at_an_edge_is_cut_off_there() {
    let place = folder("page-sight-cut", &[(FILE, "font = \"Fira Code\"\n")]);
    let mut driven = page(&place, Language::English);
    driven.press_target(Target::Section(Section::Text));
    driven.window = Some(Viewport {
        text_font: TextFont::Missing,
        height: 300,
        ..whole_window()
    });
    driven.drawn();
    let (area, _) = driven.page_area(&driven.above());
    let (top, bottom) = (area.y, area.y + area.height);
    for _ in 0..40 {
        let frame = driven.drawn();
        for layer in &frame.layers {
            let Some(clip) = layer.clip else {
                continue;
            };
            if clip.height == 0.0 || clip.y < top {
                continue;
            }
            assert!(clip.y >= top && clip.y + clip.height <= bottom, "{clip:?}");
            // Nothing is drawn that is out of sight as a whole.
            let is_interface = layer.font.family == Family::Interface;
            for glyph in layer.glyphs.iter().filter(|_| is_interface) {
                let is_near = (top - 40.0..=bottom + 40.0).contains(&glyph.baseline);
                assert!(is_near, "{glyph:?}");
            }
        }
        if !driven.turn(1.0) {
            break;
        }
    }
    assert!(driven.first() > 5);
}

#[test]
fn the_font_comes_into_sight_before_its_list_opens() {
    let (_place, mut driven) = low_page("list", "font");
    driven.turn(500.0);
    assert!(!driven.is_whole("font"));
    driven.key(Key::Enter);
    assert!(driven.is_whole("font"));
    assert!(!driven.is_closed());
}

#[test]
fn the_scroll_bar_goes_through_the_page() {
    let (_place, mut driven) = low_page("bar", "auto_save");
    let extent = |driven: &Driven, window: &Viewport| {
        let above = driven.workspace.islands(window);
        let island = driven.workspace.active_island(&above);
        let part = driven.workspace.page_part(Way::Down, &island);
        part.expect("the page").1
    };
    // Nothing to scroll has no bar.
    assert!(extent(&driven, &whole_window()).is_none());
    assert!(extent(&driven, &low()).is_some());
    let mouse = |driven: &mut Driven, action: MouseAction, y: f32| {
        let event = Event::Mouse {
            action,
            x: 994.0,
            y,
            modifiers: Modifiers::default(),
        };
        driven.send(&event)
    };
    assert!(mouse(&mut driven, MouseAction::Press { clicks: 1 }, 306.0));
    let last = driven.first();
    assert!(last > 10 && !driven.turn(5.0));
    mouse(&mut driven, MouseAction::Drag, 40.0);
    assert_eq!((driven.setting(), driven.first()), ("auto_save", 0));
    mouse(&mut driven, MouseAction::Release, 40.0);
    // The thumb shows for a while, and the frame has it.
    assert_eq!(driven.thumbs(), 1);
}

#[test]
fn the_bar_shows_when_the_keys_scroll() {
    let (_place, mut driven) = low_page("bar-keys", "auto_save");
    assert_eq!(driven.thumbs(), 0);
    driven.key(Key::Down);
    assert_eq!((driven.setting(), driven.thumbs()), ("auto_save_delay", 0));
    driven.key(Key::End);
    assert_eq!(
        (driven.setting(), driven.thumbs()),
        ("highlight_line_limit", 1)
    );
}

/// Random windows, scales, fonts and keys: the page is drawn, the chosen row shows
/// after a key, and what a press is on is what is drawn there.
#[test]
fn every_window_shows_its_part_of_the_page() {
    let mut random = Random(0x5E77_1465);
    let place = folder(
        "page-windows-of-all-sizes",
        &[(FILE, "font = \"Fira Code\"\n")],
    );
    let mut driven = page(&place, Language::German);
    let fonts = [TextFont::Chosen, TextFont::Missing, TextFont::Uneven];
    for round in 0..700 {
        let mut view = whole_window();
        view.width = u32::try_from(random.below(1500)).expect("a width");
        view.height = u32::try_from(random.below(1000)).expect("a height");
        view.scale = random.pick(&[1.0, 1.25, 1.5, 2.0, 3.0]);
        view.text_font = random.pick(&fonts);
        view.text.line_height = random.pick(&[8.0, 16.0, 40.0, 87.0, 300.0]);
        let times = random.pick(&[0.5, 1.0, 1.25, 2.0, 4.5]);
        view.interface = view.interface.at(13.0 * times);
        let key = random.pick(&[
            Key::Down,
            Key::Down,
            Key::Up,
            Key::PageDown,
            Key::PageUp,
            Key::End,
            Key::Home,
            Key::Right,
            Key::Enter,
            Key::Escape,
            Key::Tab,
        ]);
        let event = Event::Key {
            key,
            modifiers: Modifiers::default(),
        };
        driven.send_in(&event, &view);
        driven.workspace.frame(&view);
        driven.workspace.chooser = None;
        if driven.workspace.page().is_none() {
            // A button opened a file, and the walk goes on from the page.
            driven.run(Command::Settings);
            driven.send_in(&Event::Tick, &view);
        }
        let above = driven.workspace.islands(&view);
        let (_, own) = driven.page_area(&above);
        let around: Around = driven.workspace.around(driven.workspace.tabs.side());
        let page = driven.the_page();
        let laid = page.laid(&own, &around);
        assert!(page.down.whole <= laid.last(Way::Down), "{round}");
        assert!(page.beside.whole <= laid.last(Way::Beside), "{round}");
        let Focus::Row(row) = page.focus else {
            continue;
        };
        if laid.height() < 1.0 || key == Key::Escape {
            continue;
        }
        // What a button did can take its row away.
        let Some(edges) = laid.edges_of(row) else {
            assert_eq!(key, Key::Enter, "{round}: {row:?}");
            driven.key(Key::Home);
            continue;
        };
        let edges = (edges, laid.height(), laid.line(), page.down);
        assert!(laid.is_in_sight(row), "{round}: {key:?} {row:?} {edges:?}");
    }
}
