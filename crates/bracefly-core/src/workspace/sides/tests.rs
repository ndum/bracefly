//! Tests of the two sides of the text: the list of the tabs by itself, a text
//! on both sides, tabs that go over, and what the mouse and the keys do on the
//! side beside the one with the keys.

use std::rc::Rc;

use super::{Side, Tab, Tabs};
use crate::editorconfig::Properties;
use crate::frame::{Color, Frame, Glyph, Viewport};
use crate::testing::{Place, Random, glyphs_of, quads_of, turn};
use crate::ui::{
    App, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction, PointerShape, SaveChoice,
};
use crate::view::TextView;
use crate::workspace::document::Document;
use crate::workspace::driven::{
    Driven, PRESS, assert_files, folder, hold, numbered, started, whole_window, window,
};
use crate::workspace::outside::Outside;
use crate::workspace::preview::Preview;
use crate::workspace::searches::Kind;
use crate::workspace::unread::Wanted;
use crate::workspace::{Keys, Workspace};

/// A tab without a text, used last at `used`.
fn tab(id: u64, used: u64) -> Tab {
    Tab {
        id,
        doc: Rc::default(),
        used,
        bar: None,
        closed_bar: None,
        page: None,
        wanted: None,
        preview: Preview::default(),
    }
}

/// What the list of the tabs is to be: the rows of both sides, the tab that shows
/// on each, and which side has the keys.
#[derive(Debug, Default)]
struct Model {
    rows: [Vec<(u64, u64)>; 2],
    shown: [u64; 2],
    keys: usize,
}

impl Model {
    fn remove(&mut self, id: u64) {
        let has = |row: &Vec<(u64, u64)>| row.iter().any(|(own, _)| *own == id);
        let side = usize::from(has(&self.rows[1]));
        self.rows[side].retain(|(own, _)| *own != id);
        if let Some((last, _)) = self.rows[side].iter().max_by_key(|(_, used)| *used) {
            if self.shown[side] == id {
                self.shown[side] = *last;
            }
            return;
        }
        // The side goes with its last tab, and the other one is the left one.
        if side == 0 {
            self.rows.swap(0, 1);
            self.shown.swap(0, 1);
        }
        self.keys = 0;
    }

    fn assert_is(&self, tabs: &Tabs) {
        let ids: Vec<u64> = tabs.iter().map(|tab| tab.id).collect();
        let [left, right] = [&self.rows[0], &self.rows[1]].map(|row| row.iter().map(|(id, _)| *id));
        assert_eq!(ids, left.chain(right).collect::<Vec<_>>());
        assert_eq!(tabs.has_two(), !self.rows[1].is_empty(), "{self:?}");
        for (index, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            let row: Vec<u64> = tabs[tabs.of(side)].iter().map(|tab| tab.id).collect();
            let own: Vec<u64> = self.rows[index].iter().map(|(id, _)| *id).collect();
            assert_eq!(row, own);
            let shown = tabs.shown(side).map(|shown| tabs[shown].id);
            assert_eq!(
                shown,
                (!own.is_empty()).then_some(self.shown[index]),
                "{self:?}"
            );
            assert!(tabs.of(side).all(|index| tabs.side_of(index) == side));
        }
        let active = tabs.active().map(|tab| tab.id);
        assert_eq!(
            active,
            (!ids.is_empty()).then_some(self.shown[self.keys]),
            "{self:?}"
        );
        let shown = (0..tabs.len()).filter(|index| tabs.is_shown(*index));
        assert_eq!(shown.count(), tabs.sides().len().min(tabs.len()));
        assert_eq!(tabs.side() as usize, self.keys);
    }
}

#[test]
fn both_sides_have_a_tab_that_shows_whatever_happens() {
    let mut random = Random(0x05EE_D0F5_1DE5);
    for _ in 0..200 {
        let (mut tabs, mut model) = (Tabs::default(), Model::default());
        for used in 1..80 {
            let count = tabs.len();
            match random.below(6) {
                0..=2 => {
                    let side = if random.below(2) == 0 {
                        Side::Left
                    } else {
                        Side::Right
                    };
                    let place = random.below(4);
                    let index = tabs.insert(side, place, tab(used, 0));
                    assert_eq!(tabs[index].id, used);
                    // A window without a tab has no right side.
                    let side = if count == 0 { 0 } else { side as usize };
                    let row = &mut model.rows[side];
                    if row.is_empty() {
                        model.shown[side] = used;
                    }
                    row.insert(place.min(row.len()), (used, 0));
                }
                3 if count > 0 => {
                    let index = random.below(count);
                    model.remove(tabs[index].id);
                    let id = tabs[index].id;
                    assert_eq!(tabs.remove(index).id, id);
                }
                4 if count > 0 => {
                    let index = random.below(count);
                    tabs.choose(index);
                    tabs[index].used = used;
                    let (id, side) = (tabs[index].id, tabs.side_of(index) as usize);
                    model.keys = side;
                    model.shown[side] = id;
                    let own = model.rows[side].iter_mut().find(|(own, _)| *own == id);
                    own.expect("a tab").1 = used;
                }
                5 if count > 1 => {
                    let index = random.below(count - 1);
                    let side = tabs.side_of(index);
                    if tabs.side_of(index + 1) == side {
                        let place = index - tabs.of(side).start;
                        tabs.swap(index, index + 1);
                        model.rows[side as usize].swap(place, place + 1);
                    }
                }
                _ => {}
            }
            model.assert_is(&tabs);
        }
        let ids: Vec<u64> = tabs.iter().map(|tab| tab.id).collect();
        let all: Vec<u64> = tabs.take_all().iter().map(|tab| tab.id).collect();
        assert_eq!(all, ids);
        assert!(tabs.is_empty() && !tabs.has_two() && tabs.active().is_none());
    }
}

#[test]
fn a_row_is_parted_where_both_sides_get_a_tab() {
    let row = |count: u64, active: usize| {
        let mut tabs = Tabs::default();
        for id in 0..count {
            tabs.insert(Side::Left, usize::MAX, tab(id, 10 - id));
        }
        tabs.choose(active);
        tabs
    };
    for (right, active, shown) in [
        (1, 0, [0, 1]),
        (2, 3, [0, 3]),
        (2, 2, [0, 2]),
        (3, 1, [1, 3]),
    ] {
        let mut tabs = row(4, active);
        tabs.part(right);
        assert_eq!(tabs.of(Side::Right), right..4);
        let both = [Side::Left, Side::Right].map(|side| tabs.shown(side).expect("a tab"));
        assert_eq!((both, tabs.active_index()), (shown, active));
    }
    for right in [0, 4, 5] {
        let mut tabs = row(4, 2);
        tabs.part(right);
        assert!(!tabs.has_two());
    }
    // Two sides stay as they are.
    let mut tabs = row(4, 0);
    tabs.part(1);
    tabs.part(3);
    assert_eq!(tabs.of(Side::Left), 0..1);
}

/// Three texts of many lines and a short one.
fn texts(test: &str) -> Place {
    let long = numbered(200);
    folder(
        &format!("sides-{test}"),
        &[
            ("a.txt", &*long),
            ("b.txt", &*long.replace("line", "row")),
            ("c.txt", &*long.replace("line", "step")),
            ("d.txt", "one two one\n"),
        ],
    )
}

/// A window with these files as tabs, the last one active. A bar parts the ones
/// at the left from those at the right.
fn sided(test: &str, files: &[&str]) -> (Place, Driven) {
    let place = texts(test);
    let mut driven = Driven::new(&place);
    let mut names = files.iter();
    for name in names.by_ref().take_while(|name| **name != "|") {
        driven.open(&place, name);
    }
    if let Some(first) = names.next() {
        driven.open(&place, first);
        assert!(driven.run(Command::MoveTab));
    }
    for name in names {
        driven.open(&place, name);
    }
    driven.workspace.frame(&whole_window());
    (place, driven)
}

/// Adds the text "mine", which has no file.
fn new_text(driven: &mut Driven) {
    let view = TextView::without_file(Properties::default());
    driven.workspace.add_new(Document::new(view, None));
    driven.typed("mine");
}

/// The names of the tabs on both sides with a bar between them, those that show
/// in brackets and that with the keys between angles.
fn rows(driven: &Driven) -> String {
    let workspace = &driven.workspace;
    let row = |side: &Side| {
        let names = workspace.tabs.of(*side).map(|index| {
            let name = workspace.tabs[index].name(Language::English);
            if index == workspace.tabs.active_index() {
                format!("<{name}>")
            } else if workspace.tabs.is_shown(index) {
                format!("[{name}]")
            } else {
                name
            }
        });
        names.collect::<Vec<_>>().join(" ")
    };
    let rows: Vec<String> = workspace.tabs.sides().iter().map(row).collect();
    rows.join(" | ")
}

/// The first line that shows on `side`, and the line of the cursor there, both
/// counted from one.
fn stands(driven: &Driven, side: Side) -> (usize, usize) {
    let tab = driven.workspace.tab_on(side).expect("a tab");
    let mut doc = tab.doc_mut();
    let view = doc.view_of(tab.id);
    (
        view.first_line() + 1,
        view.text.byte_to_line(view.cursor) + 1,
    )
}

/// The middle of the tab `name` on `side`, or its cross.
fn on_tab(driven: &Driven, side: Side, name: &str, on_cross: bool) -> (f32, f32) {
    let workspace = &driven.workspace;
    let island = workspace.island(side, &window());
    let row = workspace.tabs.of(side);
    let is_it = |index: &usize| workspace.tabs[*index].name(Language::English) == name;
    let place = row.clone().position(|index| is_it(&index)).expect("a tab");
    let (left, right) = workspace.tab_edges(&island)[place];
    let x = if on_cross {
        right - 12.0
    } else {
        f32::midpoint(left, right)
    };
    (island.left + x - workspace.tabs.row(side).scroll, 14.0)
}

#[test]
fn a_text_shows_on_both_sides_with_a_place_of_its_own_on_each() {
    let (place, mut driven) = sided("both", &["b.txt", "a.txt"]);
    driven.select("line 90");
    driven.key(Key::Right);
    let before = stands(&driven, Side::Left);
    assert!(driven.run(Command::OpenBeside));
    assert_eq!(rows(&driven), "b.txt [a.txt] | <a.txt>");
    // It begins where the other one stands.
    assert_eq!(stands(&driven, Side::Right), before);
    driven.workspace.frame(&whole_window());
    // What is typed there shows on both sides, and the place at the left stays.
    driven.run(Command::ScrollToStart);
    driven.key(Key::PageUp);
    driven.key(Key::PageUp);
    driven.typed("x");
    let text = driven.whole_text();
    assert_ne!(stands(&driven, Side::Right), before);
    assert_eq!(stands(&driven, Side::Left), before);
    assert!(driven.run(Command::OtherSide));
    assert_eq!(rows(&driven), "b.txt <a.txt> | [a.txt]");
    assert_eq!((driven.whole_text(), driven.line()), (text, before.1));
    // Where it is open already, the place there is kept.
    let there = stands(&driven, Side::Right);
    assert!(driven.run(Command::OpenBeside));
    assert_eq!(rows(&driven), "b.txt [a.txt] | <a.txt>");
    assert_eq!(stands(&driven, Side::Right), there);
    // The last tab of a side takes the side with it, and the text stays.
    driven.run(Command::CloseTab);
    assert_eq!(rows(&driven), "b.txt <a.txt>");
    assert!(driven.platform.asked.is_empty());
    driven.run(Command::Save);
    let saved = std::fs::read_to_string(place.join("a.txt")).expect("the file");
    assert_eq!(saved.matches('x').count(), 1);
}

#[test]
fn a_tab_goes_to_the_other_side_and_back() {
    let (_place, mut driven) = sided("move", &["a.txt", "b.txt", "c.txt"]);
    driven.select("step 60");
    driven.workspace.frame(&whole_window());
    let before = stands(&driven, Side::Left);
    assert!(driven.run(Command::MoveTab));
    // Where it stood, the text shows that was used before it.
    assert_eq!(rows(&driven), "a.txt [b.txt] | <c.txt>");
    assert_eq!(stands(&driven, Side::Right), before);
    assert_eq!(driven.selected(), ("c.txt".into(), "step 60".into()));
    driven.go_to("a.txt");
    assert_eq!(rows(&driven), "<a.txt> b.txt | [c.txt]");
    assert!(driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "[b.txt] | c.txt <a.txt>");
    driven.go_to("b.txt");
    // It goes behind the one that shows there. The last one of a side takes
    // that along.
    assert!(driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "c.txt a.txt <b.txt>");
    // The only tab of a window stays and shows on both sides.
    driven.run(Command::CloseOtherTabs);
    assert!(driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "[b.txt] | <b.txt>");
    // Where the text is on the other side already, the tab that goes there takes
    // the place of the one that was there.
    driven.select("row 7");
    assert!(driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "<b.txt>");
    assert_eq!(driven.selected().1, "row 7");
}

#[test]
fn the_page_of_the_settings_has_one_side() {
    let (_place, mut driven) = sided("page", &["a.txt"]);
    driven.run(Command::Settings);
    // The section of the keys, which is a long one.
    driven.key(Key::Down);
    driven.key(Key::End);
    assert!(!driven.workspace.can_run(Command::OpenBeside));
    assert!(!driven.run(Command::OpenBeside));
    assert!(driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "[a.txt] | <Settings>");
    // It scrolls under the wheel without the keys, which stay where they are.
    driven.run(Command::OtherSide);
    let first = |driven: &Driven| {
        let [_, _, _, _, _, _, right, ..] = driven.workspace.scrolled();
        right.expect("the page").1.first_line()
    };
    driven.send(&turn(3.0, 800.0, 400.0));
    assert!(first(&driven) > 0);
    assert_eq!(rows(&driven), "<a.txt> | [Settings]");
    // Settings goes there, and a press on it as well.
    driven.run(Command::Settings);
    assert_eq!(rows(&driven), "[a.txt] | <Settings>");
    driven.run(Command::OtherSide);
    driven.click(980.0, 400.0);
    assert_eq!(rows(&driven), "[a.txt] | <Settings>");
    // Alone it has nothing to show on the other side.
    driven.go_to("a.txt");
    driven.run(Command::CloseTab);
    assert!(!driven.run(Command::MoveTab));
    assert_eq!(rows(&driven), "<Settings>");
}

#[test]
fn the_page_of_the_settings_alone_has_no_place_to_go_to() {
    let mut driven = Driven::new(&texts("page-alone"));
    driven.run(Command::Settings);
    assert_eq!(driven.workspace.tab_count(), 1);
    driven.mouse(PRESS, 270.0, 14.0);
    driven.mouse(MouseAction::Drag, 900.0, 300.0);
    assert_eq!(marked(&mut driven).0, None);
    driven.mouse(MouseAction::Release, 900.0, 300.0);
    assert!(!driven.workspace.tabs.has_two());
}

#[test]
fn the_keys_go_from_side_to_side() {
    let (_place, mut driven) = sided("keys", &["a.txt", "b.txt", "|", "c.txt", "d.txt"]);
    assert_eq!(rows(&driven), "a.txt [b.txt] | c.txt <d.txt>");
    assert!(driven.workspace.can_run(Command::OtherSide));
    assert!(driven.run(Command::OtherSide));
    assert_eq!(rows(&driven), "a.txt <b.txt> | c.txt [d.txt]");
    // The commands for tabs stay within the side.
    driven.run(Command::NextTab);
    assert_eq!(rows(&driven), "<a.txt> b.txt | c.txt [d.txt]");
    driven.run(Command::NextTab);
    driven.run(Command::PreviousTab);
    driven.run(Command::PreviousTab);
    assert_eq!(rows(&driven), "a.txt <b.txt> | c.txt [d.txt]");
    for command in [Command::SwitchTab, Command::SwitchTabBack] {
        driven.run(command);
        assert_eq!(rows(&driven), "<a.txt> b.txt | c.txt [d.txt]");
        driven.run(command);
        assert_eq!(rows(&driven), "a.txt <b.txt> | c.txt [d.txt]");
    }
    // From the tree and from a terminal's place they go to a text.
    driven.workspace.keys = Keys::Tree;
    assert!(driven.run(Command::OtherSide));
    assert_eq!(rows(&driven), "a.txt [b.txt] | c.txt <d.txt>");
    assert_eq!(driven.workspace.keys, Keys::Text);
    // The others are those beside it, and all are all of the window.
    driven.run(Command::CloseOtherTabs);
    assert_eq!(rows(&driven), "a.txt [b.txt] | <d.txt>");
    assert!(!driven.workspace.can_run(Command::CloseOtherTabs));
    assert!(!driven.workspace.can_run(Command::NextTab));
    driven.run(Command::CloseAllTabs);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert!(!driven.run(Command::OtherSide));
    assert!(!driven.run(Command::OpenBeside) && !driven.run(Command::MoveTab));
}

#[test]
fn a_text_on_both_sides_is_asked_about_once() {
    let mut driven = Driven::new(&texts("asks"));
    let view = TextView::without_file(Properties::default());
    driven.workspace.add_new(Document::new(view, None));
    driven.typed("x");
    driven.platform.choice = Some(SaveChoice::Cancel);
    let asked = |driven: &mut Driven| std::mem::take(&mut driven.platform.asked).len();
    // On one side it goes without a question, because it stays on the other.
    driven.run(Command::OpenBeside);
    driven.run(Command::CloseTab);
    assert_eq!(
        (rows(&driven), asked(&mut driven)),
        ("<Untitled>".into(), 0)
    );
    driven.run(Command::OpenBeside);
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(asked(&mut driven), 1);
    assert_eq!(rows(&driven), "[Untitled] | <Untitled>");
    driven.platform.choice = Some(SaveChoice::Discard);
    assert!(driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(asked(&mut driven), 1);
    driven.run(Command::CloseAllTabs);
    assert_eq!((driven.workspace.tab_count(), asked(&mut driven)), (0, 1));
}

#[test]
fn a_save_writes_a_text_on_both_sides_once() {
    let (place, mut driven) = sided("once", &["d.txt"]);
    let last = |driven: &Driven| driven.workspace.tabs[0].doc().last_write;
    driven.typed("x");
    driven.run(Command::Save);
    let before = last(&driven).expect("a write");
    driven.run(Command::OpenBeside);
    driven.typed("y");
    driven.run(Command::Save);
    assert_eq!(last(&driven), Some(before + 1));
    assert_files(&place, &[("d.txt", "xyone two one\n")]);
}

#[test]
fn a_file_that_goes_to_the_trash_leaves_no_tab_on_either_side() {
    let (place, mut driven) = sided("trash", &["a.txt", "d.txt"]);
    driven.run(Command::OpenBeside);
    driven.open(&place, "b.txt");
    assert_eq!(rows(&driven), "a.txt [d.txt] | d.txt <b.txt>");
    driven.choose_in_tree("d.txt");
    driven.run(Command::MoveToTrash);
    assert_eq!(driven.platform.trashed, [place.join("d.txt")]);
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
}

/// A text without a file that is on both sides is one text for whatever asks
/// about it, and the keys stay where they are.
#[test]
fn a_new_text_on_both_sides_keeps_the_keys_where_they_are() {
    let (place, mut driven) = sided("new-text", &["a.txt"]);
    new_text(&mut driven);
    driven.run(Command::OpenBeside);
    assert_eq!(rows(&driven), "a.txt [Untitled] | <Untitled>");
    driven.platform.choice = Some(SaveChoice::Cancel);
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(rows(&driven), "a.txt [Untitled] | <Untitled>");
    driven.platform.save_as = Some(place.join("mine.txt"));
    driven.run(Command::Save);
    assert_eq!(rows(&driven), "a.txt [mine.txt] | <mine.txt>");
    assert_files(&place, &[("mine.txt", "mine")]);
    driven.run(Command::CloseTab);
    driven.run(Command::CloseTab);
    assert_eq!(rows(&driven), "<a.txt>");
}

/// Neither of its tabs has to show for that.
#[test]
fn a_text_behind_others_on_both_sides_is_saved_and_asked_about() {
    let (place, mut driven) = sided("behind", &["d.txt"]);
    driven.run(Command::OpenBeside);
    driven.typed("x");
    for side in [Side::Right, Side::Left] {
        assert_eq!(driven.workspace.tabs.side(), side);
        driven.open(&place, if side == Side::Left { "a.txt" } else { "b.txt" });
        driven.run(Command::OtherSide);
    }
    assert_eq!(rows(&driven), "d.txt [a.txt] | d.txt <b.txt>");
    driven.run(Command::Save);
    assert_files(&place, &[("d.txt", "xone two one\n")]);
    // The same goes for one without a file.
    driven.go_to("d.txt");
    new_text(&mut driven);
    driven.run(Command::OpenBeside);
    driven.go_to("a.txt");
    driven.run(Command::OtherSide);
    driven.go_to("b.txt");
    let hidden = "d.txt Untitled [a.txt] | d.txt <b.txt> Untitled";
    assert_eq!(rows(&driven), hidden);
    driven.platform.choice = Some(SaveChoice::Cancel);
    assert!(!driven.workspace.close_requested(&mut driven.platform));
    assert_eq!(driven.platform.asked.len(), 1);
}

/// Other windows hear of a text when they may show it, and two tabs in one
/// window are none.
#[test]
fn a_text_on_both_sides_is_no_news_for_other_windows() {
    let (place, mut driven) = sided("told", &["a.txt"]);
    let mut other = driven.beside(&place, "b.txt");
    driven.run(Command::OpenBeside);
    driven.platform.posted.clear();
    driven.typed("x");
    assert_eq!(driven.platform.posted, []);
    other.open(&place, "a.txt");
    driven.typed("y");
    let told = [(other.workspace.id, Event::TextsChanged)];
    assert_eq!(driven.platform.posted, told);
}

#[test]
fn a_file_opens_on_the_side_with_the_keys_unless_it_is_there() {
    let (place, mut driven) = sided("open", &["a.txt", "|", "b.txt"]);
    driven.open_path(place.join("c.txt"));
    assert_eq!(rows(&driven), "[a.txt] | b.txt <c.txt>");
    // One that is open on the other side is gone to there.
    driven.open_path(place.join("a.txt"));
    assert_eq!(rows(&driven), "<a.txt> | b.txt [c.txt]");
    // Of two tabs of a file that on the side with the keys counts.
    driven.run(Command::OpenBeside);
    assert_eq!(rows(&driven), "[a.txt] | b.txt c.txt <a.txt>");
    driven.go_to("b.txt");
    driven.open_path(place.join("a.txt"));
    assert_eq!(rows(&driven), "[a.txt] | b.txt c.txt <a.txt>");
    driven.run(Command::OtherSide);
    driven.open_path(place.join("a.txt"));
    assert_eq!(rows(&driven), "<a.txt> | b.txt c.txt [a.txt]");
    // A tab that closed opens again where the keys are.
    driven.run(Command::OtherSide);
    driven.run(Command::CloseTab);
    driven.go_to("b.txt");
    driven.run(Command::CloseTab);
    driven.run(Command::OtherSide);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(rows(&driven), "a.txt <b.txt> | [c.txt]");
    // The second tab of a file that stays open is none that closed.
    driven.run(Command::CloseTab);
    driven.run(Command::OpenBeside);
    assert_eq!(rows(&driven), "[a.txt] | c.txt <a.txt>");
    driven.run(Command::CloseTab);
    driven.run(Command::ReopenClosedTab);
    assert_eq!(rows(&driven), "[a.txt] | c.txt <b.txt>");
}

#[test]
fn back_leads_to_the_side_where_one_was() {
    let (_place, mut driven) = sided("back", &["a.txt", "|", "b.txt"]);
    driven.select("row 150");
    driven.run(Command::OtherSide);
    driven.select("line 170");
    assert!(driven.run(Command::Back));
    assert_eq!(
        (rows(&driven), driven.line()),
        ("[a.txt] | <b.txt>".into(), 150)
    );
    assert!(driven.run(Command::Forward));
    assert_eq!(
        (rows(&driven), driven.line()),
        ("<a.txt> | [b.txt]".into(), 170)
    );
}

#[test]
fn a_press_gives_its_side_the_keys_and_the_wheel_does_not() {
    let (_place, mut driven) = sided("mouse", &["a.txt", "|", "b.txt"]);
    // The left side has 256 to 628, and the right one the rest. The wheel turns
    // what lies below the pointer.
    driven.send(&turn(10.0, 400.0, 400.0));
    assert_eq!(stands(&driven, Side::Left).0, 11);
    assert_eq!(stands(&driven, Side::Right).0, 1);
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
    // A press puts the cursor where it is, and what is typed goes there.
    driven.click(328.0, 28.0 + 40.0);
    assert_eq!(rows(&driven), "<a.txt> | [b.txt]");
    assert_eq!(stands(&driven, Side::Left).1, 13);
    driven.typed("x");
    let line = driven.whole_text();
    assert!(line.lines().nth(12).expect("a line").contains('x'));
    // A drag that began on one side selects there, wherever the pointer goes.
    driven.drag((900.0, 100.0), (300.0, 200.0));
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
    let (name, selected) = driven.selected();
    assert_eq!((name.as_str(), selected.lines().count()), ("b.txt", 6));
    // Over both texts the pointer has the shape of the text.
    for x in [400.0, 800.0] {
        let shape = driven.workspace.pointer_shape(x, 400.0, &whole_window());
        assert_eq!(shape, PointerShape::Text);
    }
}

#[test]
fn the_tabs_of_the_other_side_answer_the_mouse() {
    let files = ["a.txt", "b.txt", "|", "c.txt", "d.txt"];
    let (_place, mut driven) = sided("tabs", &files);
    // A press on a tab brings it to the front and gives its side the keys.
    let (x, y) = on_tab(&driven, Side::Left, "a.txt", false);
    driven.click(x, y);
    assert_eq!(rows(&driven), "<a.txt> b.txt | c.txt [d.txt]");
    // The cross and the middle button close one there without the keys.
    let (x, y) = on_tab(&driven, Side::Right, "d.txt", true);
    driven.click(x, y);
    assert_eq!(rows(&driven), "<a.txt> b.txt | [c.txt]");
    let (x, y) = on_tab(&driven, Side::Right, "c.txt", false);
    driven.send(&Event::MiddlePress { x, y });
    assert_eq!(rows(&driven), "<a.txt> b.txt");
    // A right click brings the tab with its menu, which names the side.
    driven.run(Command::OpenBeside);
    let names = |driven: &mut Driven, side| {
        let at = on_tab(driven, side, "a.txt", false);
        driven.send(&Event::ContextMenu(Some(at)));
        let (entries, _) = driven.platform.menus.pop().expect("a menu");
        let names = entries.into_iter().filter_map(|entry| match entry {
            MenuEntry::Command { command, name, .. } => Some((command, name)),
            _ => None,
        });
        let is_one = |command| matches!(command, Command::MoveTab | Command::OpenBeside);
        let names = names.filter(|(command, _)| is_one(*command));
        names.map(|(_, name)| name).collect::<Vec<_>>()
    };
    let left = ["Move Right", "Split Right"];
    assert_eq!(names(&mut driven, Side::Left), left);
    assert_eq!(rows(&driven), "<a.txt> b.txt | [a.txt]");
    driven.workspace.language = Language::German;
    let right = ["Nach links verschieben", "Links teilen"];
    assert_eq!(names(&mut driven, Side::Right), right);
    assert_eq!(rows(&driven), "[a.txt] b.txt | <a.txt>");
}

#[test]
fn each_row_of_tabs_scrolls_by_itself() {
    let names: Vec<String> = (1..=9).map(|number| format!("file-{number}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x\n")).collect();
    let place = folder("sides-rows", &files);
    let mut driven = Driven::new(&place);
    for name in &names {
        driven.open(&place, name);
    }
    // Eight of them stand at the right, where they do not fit.
    driven.go_to("file-1.txt");
    driven.workspace.tabs.part(1);
    driven.workspace.frame(&whole_window());
    let scrolls = |driven: &Driven| {
        [Side::Left, Side::Right].map(|side| driven.workspace.tabs.row(side).scroll)
    };
    let before = scrolls(&driven);
    assert!(before[0] == 0.0 && before[1] > 400.0, "{before:?}");
    driven.send(&turn(-3.0, 800.0, 14.0));
    driven.workspace.frame(&whole_window());
    assert_eq!(scrolls(&driven), [0.0, before[1] - 48.0]);
    // The row stays where it is when the other side goes, as long as its tab is
    // in sight there.
    driven.send(&turn(3.0, 800.0, 14.0));
    driven.run(Command::CloseTab);
    assert_eq!(driven.workspace.tab_count(), 8);
    assert_eq!(scrolls(&driven)[0], before[1]);
}

/// The tab that shows next on a side without the keys comes into sight there,
/// whether the one before it closed or went over.
#[test]
fn a_row_goes_to_the_tab_that_shows_next() {
    let names: Vec<String> = (1..=9).map(|number| format!("file-{number}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x\n")).collect();
    for goes_over in [false, true] {
        let place = folder("sides-next", &files);
        let mut driven = Driven::new(&place);
        for name in &names {
            driven.open(&place, name);
        }
        driven.go_to("file-1.txt");
        driven.workspace.tabs.part(1);
        // At the right the last one shows, and the first one was used before.
        for name in ["file-2.txt", "file-9.txt"] {
            driven.go_to(name);
            driven.workspace.frame(&whole_window());
        }
        assert!(driven.workspace.tabs.row(Side::Right).scroll > 400.0);
        if goes_over {
            driven.run(Command::MoveTab);
        } else {
            driven.run(Command::OtherSide);
            driven.workspace.frame(&whole_window());
            let cross = on_tab(&driven, Side::Right, "file-9.txt", true);
            driven.click(cross.0, cross.1);
            assert_eq!(driven.workspace.tab_count(), 8);
        }
        assert_eq!(
            driven.workspace.tabs.shown(Side::Right),
            Some(1 + usize::from(goes_over))
        );
        driven.workspace.frame(&whole_window());
        assert_eq!(driven.workspace.tabs.row(Side::Right).scroll, 0.0);
    }
}

#[test]
fn a_right_click_in_the_other_text_is_for_that() {
    let (_place, mut driven) = sided("menu", &["a.txt", "|", "b.txt"]);
    driven.run(Command::Find);
    driven.run(Command::OtherSide);
    driven.run(Command::Find);
    driven.send(&Event::ContextMenu(Some((800.0, 28.0 + 28.0 + 40.0))));
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
    assert_eq!(stands(&driven, Side::Right).1, 3);
    // Its search bar has the keys no longer.
    driven.typed("x");
    assert!(
        driven
            .whole_text()
            .lines()
            .nth(2)
            .expect("a line")
            .contains('x')
    );
}

/// Where the place for the held tab shows, and what stands over the window.
fn marked(driven: &mut Driven) -> (Option<(f32, f32, f32)>, String) {
    let mark = window().palette().rail_mark;
    let overlay = driven.workspace.frame(&whole_window()).overlay;
    let edges = overlay.quads.iter().filter(|quad| quad.color == mark);
    let mut edges = edges.map(|quad| (quad.rect.x, quad.rect.y, quad.rect.width));
    let place = edges.next();
    let names: String = overlay.glyphs.iter().map(|glyph| glyph.character).collect();
    (place, names)
}

#[test]
fn a_tab_is_dragged_to_the_other_side() {
    let (_place, mut driven) = sided("drag", &["a.txt", "b.txt", "c.txt"]);
    let from = on_tab(&driven, Side::Left, "b.txt", false);
    driven.mouse(PRESS, from.0, from.1);
    assert_eq!(rows(&driven), "a.txt <b.txt> c.txt");
    // A slip of the hand is none, and neither is the left half of the text.
    for at in [(from.0, from.1 + 13.0), (500.0, 400.0)] {
        driven.mouse(MouseAction::Drag, at.0, at.1);
        assert_eq!(marked(&mut driven), (None, String::new()), "{at:?}");
    }
    // Over the right half the place shows, and the name beside the pointer.
    assert!(driven.mouse(MouseAction::Drag, 700.0, 400.0));
    let place = Some((632.0, 28.0, 364.0));
    assert_eq!(marked(&mut driven), (place, "MoveHereb.txt".into()));
    // Back in its row it is a tab among the others, and the mark goes.
    assert!(driven.mouse(MouseAction::Drag, from.0, from.1));
    assert_eq!(marked(&mut driven).0, None);
    driven.mouse(MouseAction::Drag, 990.0, 799.0);
    driven.mouse(MouseAction::Release, 990.0, 799.0);
    assert_eq!(rows(&driven), "a.txt [c.txt] | <b.txt>");
    assert_eq!(marked(&mut driven), (None, String::new()));
    // Into the row of the other side, at the place under the pointer.
    let from = on_tab(&driven, Side::Left, "a.txt", false);
    let to = on_tab(&driven, Side::Right, "b.txt", false);
    driven.mouse(PRESS, from.0, from.1);
    driven.mouse(MouseAction::Drag, 300.0, 400.0);
    assert_eq!(marked(&mut driven).0, None, "over its own text");
    driven.mouse(MouseAction::Release, from.0, from.1);
    driven.drag(from, (to.0 - 10.0, to.1));
    assert_eq!(rows(&driven), "[c.txt] | <a.txt> b.txt");
    let from = on_tab(&driven, Side::Right, "b.txt", false);
    driven.drag(from, (300.0, 500.0));
    assert_eq!(rows(&driven), "c.txt <b.txt> | [a.txt]");
    // Over the tree and what lies below the text it is let go for nothing.
    driven.run(Command::FindInFolder);
    let from = on_tab(&driven, Side::Right, "a.txt", false);
    for to in [(100.0, 300.0), (400.0, 790.0)] {
        driven.drag(from, to);
        assert_eq!(rows(&driven), "c.txt [b.txt] | <a.txt>", "{to:?}");
    }
}

/// A press on a tab over the right half of a single side often slips down a
/// little.
#[test]
fn a_press_that_slips_takes_no_tab_away() {
    let names: Vec<String> = (1..=7).map(|number| format!("file-{number}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x\n")).collect();
    let place = folder("sides-slip", &files);
    let mut driven = Driven::new(&place);
    for name in &names {
        driven.open(&place, name);
    }
    driven.workspace.frame(&whole_window());
    let (x, _) = on_tab(&driven, Side::Left, "file-7.txt", false);
    assert!(x > 640.0, "{x}");
    driven.mouse(PRESS, x, 26.0);
    driven.mouse(MouseAction::Drag, x, 38.0);
    assert_eq!(marked(&mut driven).0, None);
    driven.mouse(MouseAction::Drag, x, 41.0);
    assert!(marked(&mut driven).0.is_some());
    driven.mouse(MouseAction::Drag, x, 38.0);
    driven.mouse(MouseAction::Release, x, 38.0);
    assert!(!driven.workspace.tabs.has_two());
}

/// The keys can go to the other side while the mouse holds a tab: by F6, a
/// debugger that stops there, or a file from outside.
#[test]
fn a_held_tab_goes_by_its_own_side_whichever_has_the_keys() {
    let names = ["a.txt", "b.txt", "|", "c.txt", "d.txt"];
    for (side, name) in [
        (Side::Left, "a.txt"),
        (Side::Left, "b.txt"),
        (Side::Right, "c.txt"),
        (Side::Right, "d.txt"),
    ] {
        let (_place, mut driven) = sided("held", &names);
        let from = on_tab(&driven, side, name, false);
        driven.mouse(PRESS, from.0, from.1);
        driven.run(Command::OtherSide);
        let before = rows(&driven);
        assert_ne!(driven.workspace.tabs.side(), side);
        // It stays where it is over its own side ...
        let own = driven.workspace.island(side, &window()).left + 100.0;
        for at in [(from.0 + 3.0, from.1), (own, 300.0)] {
            driven.mouse(MouseAction::Drag, at.0, at.1);
            driven.workspace.frame(&whole_window());
        }
        driven.mouse(MouseAction::Release, own, 300.0);
        assert_eq!(rows(&driven), before);
        // ... goes on among the tabs there, and over to the others.
        let ends = driven
            .workspace
            .tab_edges(&driven.workspace.island(side, &window()));
        let is_first = matches!(name, "a.txt" | "c.txt");
        let x = if is_first { ends[1].1 - 2.0 } else { 2.0 };
        let x = driven.workspace.island(side, &window()).left + x;
        driven.mouse(PRESS, from.0, from.1);
        driven.run(Command::OtherSide);
        driven.mouse(MouseAction::Drag, x, from.1);
        driven.mouse(MouseAction::Release, x, from.1);
        let place = |driven: &Driven| {
            let tabs = &driven.workspace.tabs;
            let is_it = |index: &usize| tabs[*index].name(Language::English) == name;
            let index = (0..tabs.len()).find(is_it).expect("the tab");
            let side = tabs.side_of(index);
            (side, index - tabs.of(side).start)
        };
        assert_eq!(place(&driven), (side, usize::from(is_first)), "{name}");
        let from = on_tab(&driven, side, name, false);
        driven.mouse(PRESS, from.0, from.1);
        driven.run(Command::OtherSide);
        let to = driven.workspace.island(side.other(), &window()).left + 100.0;
        driven.mouse(MouseAction::Drag, to, 300.0);
        driven.mouse(MouseAction::Release, to, 300.0);
        assert_eq!(place(&driven).0, side.other(), "{name}");
        assert_eq!(driven.workspace.tab_count(), 4);
    }
}

#[test]
fn a_tab_that_is_let_go_on_its_own_side_keeps_its_text() {
    let (_place, mut driven) = sided("held-text", &["a.txt", "|", "b.txt"]);
    driven.run(Command::OtherSide);
    new_text(&mut driven);
    driven.go_to("a.txt");
    driven.run(Command::CloseTab);
    assert_eq!(rows(&driven), "<Untitled> | [b.txt]");
    let from = on_tab(&driven, Side::Left, "Untitled", false);
    driven.mouse(PRESS, from.0, from.1);
    driven.run(Command::OtherSide);
    driven.mouse(MouseAction::Drag, 300.0, 300.0);
    driven.mouse(MouseAction::Release, 300.0, 300.0);
    assert_eq!(rows(&driven), "[Untitled] | <b.txt>");
    driven.run(Command::OtherSide);
    assert_eq!(driven.whole_text(), "mine");
}

#[test]
fn the_only_tab_is_dragged_to_both_sides() {
    let (_place, mut driven) = sided("drag-one", &["a.txt"]);
    let from = on_tab(&driven, Side::Left, "a.txt", false);
    driven.drag(from, (900.0, 300.0));
    assert_eq!(rows(&driven), "[a.txt] | <a.txt>");
    // Back over the other one it is one again.
    let from = on_tab(&driven, Side::Right, "a.txt", false);
    driven.drag(from, (300.0, 300.0));
    assert_eq!(rows(&driven), "<a.txt>");
}

/// A press without a release before it, as when another program took the mouse meanwhile, ends
/// the drag, and the place where the tab would have gone shows no more.
#[test]
fn a_press_ends_the_drag_of_a_tab() {
    let (_place, mut driven) = sided("drag-press", &["a.txt"]);
    let is_marked = |driven: &mut Driven| {
        let quads = driven.workspace.frame(&whole_window()).overlay.quads;
        // The place takes the right half of the text.
        quads.iter().any(|quad| quad.rect.width > 300.0)
    };
    // On this page nothing lies at the lower edge, so that nothing else changes there.
    driven.run(Command::Settings);
    driven.click(990.0, 780.0);
    let from = on_tab(&driven, Side::Left, "Settings", false);
    driven.mouse(PRESS, from.0, from.1);
    assert!(driven.mouse(MouseAction::Drag, 990.0, 780.0));
    assert!(is_marked(&mut driven));
    let look = driven.workspace.look();
    assert!(driven.mouse(PRESS, 990.0, 780.0));
    assert!(!is_marked(&mut driven));
    // That alone has the window drawn, whatever the press does besides.
    assert_ne!(driven.workspace.look(), look);
    assert!(!driven.mouse(PRESS, 990.0, 780.0));
    assert_eq!(rows(&driven), "a.txt <Settings>");
}

/// The field of a page shows that it has the keys, so a press that brings only its side to the
/// front has the window drawn.
#[test]
fn a_press_that_changes_the_side_has_the_window_drawn() {
    let (_place, mut driven) = sided("side-press", &["a.txt", "|", "b.txt"]);
    driven.run(Command::Settings);
    driven.click(990.0, 780.0);
    driven.run(Command::OtherSide);
    assert_eq!(rows(&driven), "<a.txt> | b.txt [Settings]");
    let look = driven.workspace.look();
    assert!(driven.mouse(PRESS, 990.0, 780.0));
    assert_eq!(rows(&driven), "[a.txt] | b.txt <Settings>");
    assert_ne!(driven.workspace.look(), look);
}

#[test]
fn the_gap_between_the_sides_goes_with_the_pointer() {
    let (_place, mut driven) = sided("gap", &["a.txt", "|", "b.txt"]);
    let widths = |driven: &Driven| {
        [Side::Left, Side::Right].map(|side| {
            let area = driven.workspace.island(side, &window()).area();
            (area.x, area.width)
        })
    };
    assert_eq!(widths(&driven), [(256.0, 372.0), (628.0, 372.0)]);
    let shape = |driven: &Driven| {
        let shape = driven
            .workspace
            .pointer_shape(628.0, 400.0, &whole_window());
        shape == PointerShape::Columns
    };
    assert!(shape(&driven));
    // The line in it shows while the pointer is over it or holds it.
    let mark = window().palette().rail_mark;
    let is_marked = |driven: &mut Driven| {
        let quads = driven.workspace.frame(&whole_window()).overlay.quads;
        quads.iter().any(|quad| quad.color == mark)
    };
    assert!(!is_marked(&mut driven));
    assert!(driven.send(&Event::Pointer(Some((629.0, 400.0)))));
    assert!(is_marked(&mut driven));
    driven.mouse(PRESS, 629.0, 400.0);
    assert!(driven.mouse(MouseAction::Drag, 681.0, 500.0));
    assert!(is_marked(&mut driven));
    assert_eq!(widths(&driven), [(256.0, 424.0), (680.0, 320.0)]);
    // Each side keeps a fifth, and at least 38 cells.
    driven.mouse(MouseAction::Drag, 990.0, 500.0);
    assert_eq!(widths(&driven), [(256.0, 440.0), (696.0, 304.0)]);
    driven.mouse(MouseAction::Drag, 100.0, 500.0);
    assert_eq!(widths(&driven), [(256.0, 304.0), (560.0, 440.0)]);
    driven.mouse(MouseAction::Drag, 582.0, 500.0);
    driven.mouse(MouseAction::Release, 582.0, 500.0);
    driven.send(&Event::Pointer(Some((800.0, 400.0))));
    assert!(!is_marked(&mut driven));
    assert_eq!(widths(&driven)[0], (256.0, 325.0));
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
    // The sides keep their shares in a window of another width.
    let wide = Viewport {
        width: 256 + 1488,
        ..window()
    };
    let area = driven.workspace.island(Side::Left, &wide).area();
    assert_eq!(area.width, 650.0);
    // In a wider one a fifth is more than those cells.
    let mut other = sided("gap-wide", &["a.txt", "|", "b.txt"]).1;
    let wide = Viewport {
        width: 256 + 2000,
        ..window()
    };
    other.window = Some(Viewport {
        height: 824,
        ..wide
    });
    for (to, width) in [(300.0, 400.0), (2200.0, 1600.0)] {
        let from = other.workspace.island(Side::Right, &wide).left;
        other.drag((from, 400.0), (to, 400.0));
        let area = other.workspace.island(Side::Left, &wide).area();
        assert_eq!(area.width, width);
    }
    // Every pixel is found again.
    for x in 560..=696_u16 {
        let x = f32::from(x);
        let (from, _) = widths(&driven)[1];
        driven.mouse(PRESS, from, 400.0);
        driven.mouse(MouseAction::Drag, x, 400.0);
        driven.mouse(MouseAction::Release, x, 400.0);
        assert_eq!(widths(&driven)[1].0, x);
    }
    // It ends with the text, above the panel.
    driven.run(Command::FindInFolder);
    let at = |driven: &Driven, y| {
        let (from, _) = widths(driven)[1];
        driven.workspace.pointer_shape(from, y, &whole_window())
    };
    assert_eq!(at(&driven, 100.0), PointerShape::Columns);
    assert_ne!(at(&driven, 780.0), PointerShape::Columns);
    // A double click parts them in the middle again.
    let (from, _) = widths(&driven)[1];
    driven.mouse(MouseAction::Press { clicks: 2 }, from, 400.0);
    assert_eq!(widths(&driven), [(256.0, 372.0), (628.0, 372.0)]);
    assert_eq!(driven.workspace.sizes.left, None);
}

/// The middles of the thumbs that show in `frame`.
fn thumbs(frame: &Frame, colors: [Color; 2]) -> Vec<(f32, f32)> {
    let quads = frame.overlay.quads.iter();
    let thumbs = quads.filter(|quad| colors.contains(&quad.color));
    thumbs
        .map(|quad| {
            let rect = quad.rect;
            (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
        })
        .collect()
}

#[test]
fn each_side_has_its_own_scroll_bars() {
    let (_place, mut driven) = sided("bars", &["a.txt", "|", "b.txt"]);
    let palette = window().palette();
    let colors = [palette.thumb, palette.thumb_held];
    let shown = |driven: &mut Driven| thumbs(&driven.workspace.frame(&whole_window()), colors);
    // The one on the side of the pointer shows.
    driven.send(&Event::Pointer(Some((400.0, 400.0))));
    let [(x, y)] = shown(&mut driven)[..] else {
        panic!("one bar");
    };
    assert!((616.0..628.0).contains(&x), "{x}");
    // A drag of it scrolls that text, and the keys stay on the other side.
    driven.drag((x, y), (x, y + 300.0));
    assert!(stands(&driven, Side::Left).0 > 50);
    assert_eq!(stands(&driven, Side::Right), (1, 1));
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
    driven.send(&Event::Pointer(Some((900.0, 400.0))));
    let bars = shown(&mut driven);
    let right = bars.iter().filter(|(x, _)| *x > 980.0);
    assert_eq!((bars.len(), right.count()), (2, 1));
    // Without the pointer one shows for a moment where the text moves.
    let (_place, mut driven) = sided("bars-alone", &["a.txt", "|", "b.txt"]);
    driven.send(&Event::Pointer(None));
    assert_eq!(shown(&mut driven), []);
    driven.run(Command::ScrollToEnd);
    let [(x, _)] = shown(&mut driven)[..] else {
        panic!("one bar");
    };
    assert!(x > 980.0, "{x}");
}

/// Where tabs get another width, the cursor that showed stays in sight on both
/// sides.
#[test]
fn both_cursors_stay_in_sight_when_the_tabs_get_wider() {
    let line = "\t".repeat(5) + "x";
    let place = folder("sides-wider", &[("a.rs", &*line), ("b.rs", &*line)]);
    let mut driven = Driven::new(&place);
    for name in ["a.rs", "b.rs"] {
        driven.open(&place, name);
        driven.key(Key::End);
    }
    driven.run(Command::MoveTab);
    driven.workspace.frame(&whole_window());
    let across = |driven: &Driven| {
        [Side::Left, Side::Right].map(|side| {
            let tab = driven.workspace.tab_on(side).expect("a tab");
            tab.doc_mut().view_of(tab.id).scrolled().places().1 > 0.0
        })
    };
    assert_eq!(across(&driven), [false; 2]);
    place.write(".editorconfig", "[*]\ntab_width = 12\n");
    driven.send(&Event::FilesChanged);
    assert_eq!(across(&driven), [true; 2]);
}

#[test]
fn only_the_text_with_the_keys_shows_its_cursor() {
    let (_place, mut driven) = sided("cursor", &["a.txt", "|", "d.txt"]);
    let palette = window().palette();
    let looks = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let quads = quads_of(&frame);
        let xs = |color: Color| -> Vec<f32> {
            let own = quads.iter().filter(|quad| quad.color == color);
            // The tree has rows of these colours, too.
            let own = own.map(|quad| quad.rect.x);
            own.filter(|x| *x >= 256.0).collect()
        };
        let glyphs = glyphs_of(&frame);
        let numbers = glyphs
            .iter()
            .filter(|glyph| glyph.color == palette.current_line_number && glyph.baseline > 28.0);
        (
            [palette.cursor, palette.current_line].map(xs),
            [palette.chosen, palette.chosen_unfocused, palette.tab].map(xs),
            numbers.map(|glyph| glyph.x).collect::<Vec<_>>(),
            frame.active_caret().map(|caret| caret.rect.x),
        )
    };
    let (cursors, tabs, numbers, caret) = looks(&mut driven);
    assert_eq!(cursors, [vec![668.0], vec![628.0]]);
    // The tab of the side with the keys is the stronger one.
    assert_eq!(tabs, [vec![628.0], vec![256.0], vec![]]);
    // Both lines of a cursor have a stronger number.
    assert_eq!(numbers, [280.0, 644.0]);
    assert_eq!(caret, Some(668.0));
    driven.run(Command::OtherSide);
    let (cursors, tabs, ..) = looks(&mut driven);
    assert_eq!(cursors, [vec![304.0], vec![256.0]]);
    assert_eq!(tabs, [vec![256.0], vec![628.0], vec![]]);
    // The brackets at its cursor are the other's as little.
    // With one side the tab looks as ever.
    driven.run(Command::CloseTab);
    assert_eq!(looks(&mut driven).1, [vec![], vec![], vec![256.0]]);
}

#[test]
fn each_side_has_its_own_search_bar() {
    let (_place, mut driven) = sided("search", &["a.txt", "|", "b.txt"]);
    driven.run(Command::Find);
    driven.typed("1");
    driven.run(Command::OtherSide);
    // The other text has none, and the keys.
    driven.key(Key::End);
    driven.typed("!");
    assert!(driven.whole_text().starts_with("line 1!\n"));
    driven.run(Command::Find);
    // Both bars show the query of the window, and one the caret.
    let accent = window().palette().accent;
    let fields = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let quads = quads_of(&frame);
        let own = quads.iter().filter(|quad| quad.color == accent);
        own.map(|quad| quad.rect.x > 628.0).collect::<Vec<_>>()
    };
    assert_eq!(fields(&mut driven), [false]);
    driven.run(Command::OtherSide);
    assert_eq!(fields(&mut driven), [true]);
    // A press on a field of the other side gives that the keys. Both bars lie
    // at the same height.
    let field = driven.workspace.bar_field(Kind::Query, &window());
    let (field, _) = field.expect("a field");
    let (x, y) = (field.x + 24.0, field.y + 12.0);
    let shape = |driven: &Driven| {
        let shape = driven
            .workspace
            .pointer_shape(x - 372.0, y, &whole_window());
        shape == PointerShape::Text
    };
    assert!(shape(&driven));
    driven.click(x - 372.0, y);
    assert_eq!(fields(&mut driven), [false]);
    assert_eq!(rows(&driven), "<a.txt> | [b.txt]");
    // Escape closes the one with the keys.
    driven.key(Key::Escape);
    assert!(
        driven
            .workspace
            .tab_on(Side::Left)
            .expect("a tab")
            .bar
            .is_none()
    );
    assert!(
        driven
            .workspace
            .tab_on(Side::Right)
            .expect("a tab")
            .bar
            .is_some()
    );
}

/// The bars of a narrow side end at its edge, also where they have more to show.
#[test]
fn no_side_draws_over_the_other_one() {
    let (_place, mut driven) = sided("narrow", &["a.txt", "|", "b.txt"]);
    driven.workspace.tabs[1].doc_mut().lock = Some(crate::file::Lock::Protected);
    driven.workspace.tabs[1].doc_mut().refused = true;
    driven.run(Command::OtherSide);
    driven.run(Command::Replace);
    driven.typed("1");
    for width in [560, 700, 1000] {
        let narrow = Viewport {
            width,
            ..whole_window()
        };
        let areas = [Side::Left, Side::Right].map(|side| {
            let viewport = driven.workspace.islands(&narrow);
            driven.workspace.island(side, &viewport).area()
        });
        let frame = driven.workspace.frame(&narrow);
        let top = narrow.chrome.title;
        let is_on = |rect: &crate::frame::Rect| rect.x >= areas[0].x && rect.y >= top;
        let bars = frame.glyphs.iter();
        let bars = bars.filter(|glyph| glyph.x >= areas[0].x && glyph.baseline < areas[0].height);
        assert_eq!(bars.count(), 0, "{width}");
        // The first layer has the grounds of the islands.
        for layer in &frame.layers[1..] {
            let shows = layer.quads.iter().any(|quad| is_on(&quad.rect))
                || layer.glyphs.iter().any(|glyph| glyph.x >= areas[0].x);
            let is_within = layer.clip.is_some_and(|clip| {
                let mut areas = areas.iter();
                areas.any(|area| clip.x >= area.x && clip.x + clip.width <= area.x + area.width)
            });
            assert!(!shows || is_within, "{width} {:?}", layer.clip);
        }
    }
}

/// The bar on the other side goes along with the query, also where that takes
/// a while, and the cursor there stays.
#[test]
fn both_texts_find_what_is_typed_on_one_side() {
    let (place, mut driven) = sided("search-both", &["a.txt"]);
    // The matches of an expression in it are looked for beside the window.
    place.write("long.txt", numbered(2_000));
    driven.open(&place, "long.txt");
    driven.run(Command::MoveTab);
    driven.run(Command::Find);
    driven.run(Command::ToggleRegex);
    driven.typed("ne 1$");
    driven.run(Command::OtherSide);
    driven.run(Command::Find);
    // How many each bar says that there are.
    let found = |driven: &mut Driven| {
        let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
        let bar = glyphs
            .iter()
            .filter(|glyph| (28.0..56.0).contains(&glyph.baseline));
        let (left, right): (Vec<&Glyph>, Vec<&Glyph>) = bar.partition(|glyph| glyph.x < 628.0);
        [left, right].map(|side| {
            let said: String = side.iter().map(|glyph| glyph.character).collect();
            let counter = said.trim_start_matches(|sign| sign != '/').get(1..);
            let digits = counter.unwrap_or_default().chars();
            digits.take_while(char::is_ascii_digit).collect::<String>()
        })
    };
    assert_eq!(found(&mut driven), ["1", "1"]);
    let there = stands(&driven, Side::Right);
    driven.key(Key::End);
    driven.key(Key::Backspace);
    driven.workspace.frame(&whole_window());
    assert_eq!(found(&mut driven), ["111", "1111"]);
    assert_eq!(stands(&driven, Side::Right), there);
    assert_eq!(rows(&driven), "<a.txt> | [long.txt]");
}

/// What is typed on one side changes the matches of the same text on the other
/// one, which are looked for again after a pause.
#[test]
fn the_bar_on_the_other_side_wakes_the_window() {
    let (place, mut driven) = sided("search-wakes", &["a.txt"]);
    place.write("long.txt", numbered(2_000));
    driven.open(&place, "long.txt");
    driven.run(Command::MoveTab);
    driven.run(Command::OpenBeside);
    driven.run(Command::OtherSide);
    driven.run(Command::Find);
    driven.run(Command::ToggleRegex);
    driven.typed("ne 1$");
    driven.run(Command::OtherSide);
    assert_eq!(rows(&driven), "a.txt <long.txt> | [long.txt]");
    assert_eq!(driven.workspace.search_wait(), None);
    driven.typed("x");
    assert!(driven.workspace.search_wait().is_some());
}

/// What is found late on the side that the keys left moves the cursor there. It
/// is no place that the user went to, and Forward still leads where it did.
#[test]
fn what_is_found_late_on_the_other_side_is_no_jump() {
    let (place, mut driven) = sided("search-late", &["a.txt"]);
    place.write("long.txt", numbered(2_000));
    driven.open(&place, "long.txt");
    driven.run(Command::MoveTab);
    driven.run(Command::Find);
    driven.run(Command::ToggleRegex);
    driven.typed("ne 1$");
    driven.platform.held = Some(Vec::new());
    // Those of a new query are looked for, and the user goes on at the left.
    driven.key(Key::Backspace);
    driven.typed("5$");
    driven.run(Command::OtherSide);
    driven.click(400.0, 28.0 + 40.0);
    driven.click(400.0, 28.0 + 16.0 * 30.0);
    driven.run(Command::Back);
    assert_eq!(driven.line(), 3);
    let there = stands(&driven, Side::Right).1;
    let tasks = driven.platform.held.take().expect("held tasks");
    for event in tasks.into_iter().filter_map(|task| task()) {
        driven.send(&event);
    }
    assert_ne!(stands(&driven, Side::Right).1, there);
    assert_eq!(rows(&driven), "<a.txt> | [long.txt]");
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), 31);
}

/// A place that was wanted in a text that is still being read is gone to when
/// that is there, also when the keys are on the other side by then.
#[test]
fn a_place_that_was_wanted_is_gone_to_without_the_keys() {
    let place = texts("wanted");
    place.write("long.txt", numbered(8_000));
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.open(&place, "b.txt");
    driven.run(Command::MoveTab);
    let mut held = hold(&driven.workspace);
    driven.open_path(place.join("long.txt"));
    held.at();
    let wanted = Wanted::Line(5_000);
    driven.workspace.show_wanted(wanted, &window());
    driven.run(Command::OtherSide);
    held.open();
    driven.wait_for(driven.workspace.tabs.shown(Side::Right).expect("a tab"));
    driven.send(&Event::Tick);
    assert_eq!(rows(&driven), "<a.txt> | b.txt [long.txt]");
    assert_eq!(stands(&driven, Side::Right).1, 5_000);
    // It is not gone to again by whoever comes there.
    driven.run(Command::OtherSide);
    driven.run(Command::ScrollToStart);
    driven.key(Key::PageDown);
    let line = driven.line();
    driven.send(&Event::Tick);
    assert_eq!(driven.line(), line);
}

#[test]
fn a_field_keeps_the_keys_for_who_comes_back_by_them() {
    let (_place, mut driven) = sided("field", &["a.txt", "|", "b.txt"]);
    driven.run(Command::Find);
    driven.typed("1");
    // F6 there and back leads into the field again.
    driven.run(Command::OtherSide);
    driven.run(Command::OtherSide);
    driven.typed("2");
    assert_eq!(driven.workspace.bar_text(Kind::Query), "12");
    // A press takes the keys from it, also one on the other side.
    driven.click(400.0, 400.0);
    driven.run(Command::OtherSide);
    driven.typed("3");
    assert_eq!(driven.workspace.bar_text(Kind::Query), "12");
    assert!(driven.whole_text().contains('3'));
    assert_eq!(rows(&driven), "[a.txt] | <b.txt>");
}

#[test]
fn a_bar_about_a_file_stands_on_its_side() {
    let (_place, mut driven) = sided("notice", &["a.txt", "|", "b.txt"]);
    let height = |driven: &Driven, side| {
        let island = driven.workspace.island(side, &window());
        driven.workspace.notice_height(&island)
    };
    driven.workspace.tabs[0].doc_mut().outside = Some(Outside::Gone);
    assert!(height(&driven, Side::Left) > 0.0);
    assert_eq!(height(&driven, Side::Right), 0.0);
    // A press on a button of it is for that file, whichever has the keys.
    let before = height(&driven, Side::Left);
    driven.workspace.frame(&whole_window());
    let text = driven
        .workspace
        .text_area_on(&driven.workspace.island(Side::Left, &window()));
    assert_eq!(text.expect("a text").0.y, 28.0 + before);
    // Its button, by the letters of its label.
    let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
    let bar = 28.0..28.0 + before;
    let own = glyphs
        .iter()
        .filter(|glyph| bar.contains(&glyph.baseline) && glyph.x < 628.0);
    let own: Vec<_> = own.collect();
    let is_label = |glyphs: &[&Glyph]| {
        glyphs
            .iter()
            .map(|glyph| glyph.character)
            .eq("Save".chars())
    };
    let place = own.windows(4).position(is_label).expect("the button");
    driven.click(own[place].x + 4.0, own[place].baseline - 4.0);
    assert_eq!(rows(&driven), "<a.txt> | [b.txt]");
    assert_eq!(height(&driven, Side::Left), 0.0);
}

#[test]
fn what_is_wrong_with_the_settings_stands_at_the_left() {
    let place = texts("settings");
    place.write("own/settings.toml", "tab_width = \"x\"\n");
    let files = ["a.txt", "b.txt"].map(|name| place.join(name));
    let mut driven = started(&place, None, &files, Language::English).remove(0);
    driven.run(Command::MoveTab);
    let height = |driven: &Driven, side| {
        let island = driven.workspace.island(side, &window());
        driven.workspace.notice_height(&island)
    };
    let both = |driven: &Driven| [Side::Left, Side::Right].map(|side| height(driven, side) > 0.0);
    assert_eq!(both(&driven), [true, false]);
    driven.run(Command::OtherSide);
    assert_eq!(both(&driven), [true, false]);
    driven.run(Command::OtherSide);
    // Escape closes it from the other side as well, but not what is asked of a
    // file there.
    driven.key(Key::Escape);
    assert_eq!(both(&driven), [false, false]);
    driven
        .workspace
        .tab_on(Side::Left)
        .expect("a tab")
        .doc_mut()
        .refused = true;
    driven
        .workspace
        .tab_on(Side::Left)
        .expect("a tab")
        .doc_mut()
        .lock = Some(crate::file::Lock::Protected);
    assert_eq!(both(&driven), [true, false]);
    assert!(!driven.workspace.close_notice());
    assert_eq!(both(&driven), [true, false]);
}

/// The windows that a session with those of `driven` opens again.
fn again(place: &Place, driven: &mut Driven) -> Driven {
    let session = place.join("own/session.toml");
    let record = driven.workspace.record(&driven.platform);
    let mut editor = driven.workspace.editor.borrow_mut();
    editor.update(driven.workspace.id, record);
    place.write("own/session.toml", editor.session_text());
    drop(editor);
    let mut windows = started(place, Some(session), &[], Language::English);
    assert_eq!(windows.len(), 1);
    windows.remove(0)
}

#[test]
fn the_session_keeps_both_sides() {
    let files = ["a.txt", "b.txt", "|", "b.txt", "c.txt", "d.txt"];
    let (place, mut driven) = sided("session", &files[..2]);
    driven.run(Command::OpenBeside);
    driven.select("row 120");
    driven.workspace.frame(&whole_window());
    let there = stands(&driven, Side::Right);
    for name in &files[4..] {
        driven.open(&place, name);
    }
    driven.go_to("c.txt");
    driven.run(Command::OtherSide);
    driven.go_to("a.txt");
    driven.drag((628.0, 400.0), (680.0, 400.0));
    assert_eq!(rows(&driven), "<a.txt> b.txt | b.txt [c.txt] d.txt");
    let mut back = again(&place, &mut driven);
    assert_eq!(rows(&back), "<a.txt> b.txt | b.txt [c.txt] d.txt");
    assert_eq!(back.workspace.sizes, driven.workspace.sizes);
    let island = back.workspace.island(Side::Right, &window());
    assert_eq!(island.left, 680.0);
    // The place of a text on each side is its own.
    back.workspace.choose_tab(2);
    assert_eq!(stands(&back, Side::Right), there);
    // With the keys on the right side.
    assert_eq!(rows(&back), "[a.txt] b.txt | <b.txt> c.txt d.txt");
    let mut back = again(&place, &mut back);
    assert_eq!(rows(&back), "[a.txt] b.txt | <b.txt> c.txt d.txt");
    // A file that is gone leaves the rest as it was, and a side without any
    // file is none.
    std::fs::remove_file(place.join("b.txt")).expect("the file goes");
    let mut fewer = again(&place, &mut back);
    assert_eq!(rows(&fewer), "[a.txt] | c.txt <d.txt>");
    std::fs::remove_file(place.join("a.txt")).expect("the file goes");
    let fewer = again(&place, &mut fewer);
    assert_eq!(rows(&fewer), "c.txt <d.txt>");
}

#[test]
fn a_drive_that_is_not_there_keeps_its_places_on_both_sides() {
    let (place, driven) = sided("reach", &["a.txt", "|", "b.txt", "c.txt"]);
    let mut record = driven.workspace.record(&driven.platform);
    // The first tab of each side lay on a drive that the start did not reach.
    let away = [record.tabs.remove(1), record.tabs.remove(0)];
    let [right, left] = away;
    record.unreached.tabs = vec![(0, left), (1, right)];
    (record.active, record.beside) = (0, None);
    let mut editor = driven.workspace.editor.borrow_mut();
    editor.update(driven.workspace.id, record);
    place.write("own/session.toml", editor.session_text());
    drop(editor);
    let session = Some(place.join("own/session.toml"));
    let back = started(&place, session, &[], Language::English).remove(0);
    assert_eq!(rows(&back), "[a.txt] | b.txt <c.txt>");
}

/// The rows of the next start, when the session of `files` has tab `away` as one
/// on a drive that this start did not reach, once at the place `from`, and
/// `shown` are the active tab and the one beside it among the others.
fn after_a_start_without(
    test: &str,
    files: &[&str],
    (away, from): (usize, usize),
    shown: (usize, Option<usize>),
) -> String {
    let (place, driven) = sided(test, files);
    let mut record = driven.workspace.record(&driven.platform);
    let away = record.tabs.remove(away);
    record.unreached.tabs = vec![(from, away)];
    (record.active, record.beside) = shown;
    let mut editor = driven.workspace.editor.borrow_mut();
    editor.update(driven.workspace.id, record);
    place.write("own/session.toml", editor.session_text());
    drop(editor);
    let session = Some(place.join("own/session.toml"));
    rows(&started(&place, session, &[], Language::English).remove(0))
}

#[test]
fn a_file_that_opened_without_the_drive_stays_on_its_side() {
    // The one at the right was the second tab. Two were opened since.
    let files = ["a.txt", "c.txt", "d.txt", "|", "b.txt"];
    let back = after_a_start_without("reach-new", &files, (3, 1), (1, None));
    assert_eq!(back, "a.txt <c.txt> d.txt | [b.txt]");
    // The first one of all shifts those that show.
    let files = ["a.txt", "b.txt", "|", "c.txt", "d.txt"];
    let back = after_a_start_without("reach-first", &files, (0, 0), (0, Some(2)));
    assert_eq!(back, "a.txt <b.txt> | c.txt [d.txt]");
    let back = after_a_start_without("reach-keys", &files, (0, 0), (1, Some(0)));
    assert_eq!(back, "a.txt [b.txt] | <c.txt> d.txt");
}

#[test]
fn what_is_typed_ahead_goes_along_to_the_other_side() {
    let place = texts("reading");
    // A short file is read without a stop.
    place.write("long.txt", numbered(8_000));
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let mut held = hold(&driven.workspace);
    driven.open_path(place.join("long.txt"));
    held.at();
    // The text is still to come when it is to show on the other side as well.
    driven.typed("x");
    driven.run(Command::OpenBeside);
    driven.typed("y");
    assert_eq!(rows(&driven), "a.txt <long.txt>");
    held.open();
    driven.arrives();
    assert_eq!(rows(&driven), "a.txt [long.txt] | <long.txt>");
    assert!(driven.whole_text().starts_with("xyline 1\n"));
}

#[test]
fn a_text_that_is_not_there_has_its_page_on_its_side() {
    let (place, mut driven) = sided("missing", &["a.txt"]);
    place.write("e.txt", b"\x00\x01\x02\x03binary\x00");
    driven.open_path(place.join("e.txt"));
    driven.run(Command::MoveTab);
    assert_eq!(rows(&driven), "[a.txt] | <e.txt>");
    let said = |driven: &mut Driven| {
        let glyphs = glyphs_of(&driven.workspace.frame(&whole_window()));
        let right = glyphs
            .iter()
            .filter(|glyph| glyph.x > 640.0 && glyph.baseline > 40.0);
        right.map(|glyph| glyph.character).collect::<String>()
    };
    let page = said(&mut driven);
    assert!(!page.is_empty());
    driven.run(Command::OtherSide);
    assert_eq!(said(&mut driven), page);
}

fn mouse(action: MouseAction, (x, y): (f32, f32)) -> Event {
    Event::Mouse {
        action,
        x,
        y,
        modifiers: Modifiers::default(),
    }
}

/// What must hold for the tabs of `workspace` after every event.
fn assert_whole(workspace: &Workspace, what: &str) {
    let tabs = &workspace.tabs;
    if tabs.is_empty() {
        assert!(!tabs.has_two() && tabs.active_index() == 0, "{what}");
        return;
    }
    for side in tabs.sides() {
        let row = tabs.of(*side);
        assert!(!row.is_empty(), "{what}");
        assert!(
            tabs.shown(*side).is_some_and(|shown| row.contains(&shown)),
            "{what}"
        );
    }
    let mut ids: Vec<u64> = tabs.iter().map(|tab| tab.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), tabs.len(), "{what}");
}

#[test]
fn two_sides_hold_whatever_one_does_in_a_window_of_any_size() {
    let commands = [
        Command::OpenBeside,
        Command::OpenBeside,
        Command::MoveTab,
        Command::MoveTab,
        Command::OtherSide,
        Command::NextTab,
        Command::PreviousTab,
        Command::SwitchTab,
        Command::SwitchTabBack,
        Command::CloseTab,
        Command::CloseOtherTabs,
        Command::ReopenClosedTab,
        Command::Back,
        Command::Forward,
        Command::Find,
        Command::Replace,
        Command::FindInFolder,
        Command::ToggleFileTree,
        Command::ToggleWrapping,
        Command::Settings,
        Command::Undo,
        Command::SelectAll,
        Command::GoToLine,
        Command::CommandPalette,
    ];
    let place = texts("random");
    let mut random = Random(0x000A_5EED_51DE);
    for round in 0..12 {
        let mut driven = Driven::new(&place);
        let mut size = whole_window();
        for step in 0..160 {
            let (width, height) = (size.width.max(1) as usize, size.height.max(1) as usize);
            #[expect(clippy::cast_precision_loss, reason = "a point of a window")]
            let at = (random.below(width) as f32, random.below(height) as f32);
            let event = match random.below(12) {
                0..=3 => Event::Command(random.pick(&commands)),
                4 => {
                    let name = random.pick(&["a.txt", "b.txt", "c.txt", "d.txt"]);
                    driven
                        .workspace
                        .open_path(place.join(name), &mut driven.platform);
                    Event::Tick
                }
                5 => Event::Text("x".into()),
                6 => Event::ContextMenu(Some(at)),
                7 => Event::MiddlePress { x: at.0, y: at.1 },
                8 => turn(3.0, at.0, at.1),
                9 => {
                    size = Viewport {
                        width: random.pick(&[0, 1, 90, 300, 620, 1000, 2400]),
                        height: random.pick(&[0, 20, 60, 300, 824]),
                        ..size
                    };
                    Event::Pointer(Some(at))
                }
                10 => {
                    for action in [PRESS, MouseAction::Drag] {
                        driven.send_in(&mouse(action, at), &size);
                    }
                    mouse(MouseAction::Release, (at.1, at.0))
                }
                _ => Event::Key {
                    key: random.pick(&[Key::Escape, Key::Enter, Key::Down, Key::End]),
                    modifiers: Modifiers::default(),
                },
            };
            driven.send_in(&event, &size);
            let what = format!("round {round}, step {step}: {event:?}");
            assert_whole(&driven.workspace, &what);
            let frame = driven.workspace.frame(&size);
            driven.workspace.reuse(frame);
        }
    }
}
