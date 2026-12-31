//! Tests of the tree of a window, of its news and of the texts in it.

use super::{Act, News, Part, Role, Row, Span, Text, Unit, Window};
use crate::frame::{Frame, Layer, Rect};
use crate::rope::Rope;
use crate::testing::Random;
use crate::ui::{Event, Key, Modifiers, MouseAction};
use crate::unicode;

const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: 800.0,
    height: 600.0,
};

fn at(x: f32, y: f32) -> Rect {
    Rect {
        x,
        y,
        width: 40.0,
        height: 20.0,
    }
}

/// The window with `parts`, of which `above` lie over the others.
fn window(parts: Vec<Part>, above: Vec<Part>, before: Option<&Window>) -> Window {
    let mut frame = Frame {
        parts,
        ..Frame::default()
    };
    frame.overlay.parts = above;
    let window = Window::of(&mut frame, AREA, before);
    assert!(frame.parts.is_empty() && frame.overlay.parts.is_empty());
    window
}

/// The names of all parts with what they are parts of, in the order in which they are read.
fn names(window: &Window) -> Vec<String> {
    let nodes = window.nodes().iter().skip(1);
    nodes
        .map(|node| {
            let parent = window.parent_of(node).expect("a parent");
            format!("{}/{}", parent.part.name, node.part.name)
        })
        .collect()
}

fn text(content: &str) -> Text {
    Text {
        content: Rope::from(content),
        selected: vec![(0, 0)],
        has_lines: true,
        ..Text::default()
    }
}

#[test]
fn the_parts_are_read_from_the_top_down_and_the_boxes_last() {
    let list = Part::new(Role::List, "list", at(0.0, 100.0)).with([
        Part::new(Role::ListItem, "two", at(0.0, 120.0)),
        Part::new(Role::ListItem, "one", at(0.0, 100.0)),
    ]);
    let parts = vec![
        Part::new(Role::Button, "right", at(60.0, 0.0)),
        list,
        Part::new(Role::Button, "left", at(0.0, 0.0)),
    ];
    let above = vec![Part::new(Role::Group, "box", at(50.0, 0.0))];
    let window = window(parts, above, None);
    // What lies in a part keeps the order in which it was told.
    let expected = ["/left", "/right", "/list", "list/two", "list/one", "/box"];
    assert_eq!(names(&window), expected);
    // The box lies above the button.
    assert_eq!(window.at(70.0, 10.0).part.name, "box");
    assert_eq!(window.at(95.0, 10.0).part.name, "right");
    assert_eq!(window.at(5.0, 105.0).part.name, "one");
    assert_eq!(window.at(5.0, 300.0).part.role, Role::Window);
    let left = window.at(5.0, 5.0);
    assert_eq!(window.beside(left, true).expect("one").part.name, "right");
    assert!(window.beside(left, false).is_none());
    assert_eq!(window.node(left.id), Some(left));
    assert!(window.node(1).is_none());
}

/// What is drawn later lies above, in whatever order the parts are read.
/// A program can ask before anybody could describe the window.
#[test]
fn a_window_that_nobody_described_has_itself() {
    let before = Window::default();
    assert_eq!(before.focus().part.role, Role::Window);
    assert_eq!(before.at(5.0, 5.0).part.role, Role::Window);
    assert_eq!((names(&before).len(), before.active()), (0, None));
    let button = Part::new(Role::Button, "one", at(0.0, 0.0));
    let now = window(vec![button], Vec::new(), Some(&before));
    assert_eq!(now.since(&before), [News::Parts(0)]);
}

#[test]
fn the_part_at_a_point_is_the_one_that_was_drawn_last() {
    let part = |name: &str, y: f32| Part::new(Role::Button, name, at(0.0, y));
    let group = Part::new(Role::Group, "group", at(100.0, 0.0)).with([
        Part::new(Role::Button, "lower", at(100.0, 0.0)),
        Part::new(Role::Button, "upper", at(110.0, 0.0)),
    ]);
    let parts = vec![part("first", 10.0), part("last", 0.0), group];
    let own = window(parts.clone(), Vec::new(), None);
    assert_eq!(names(&own)[0], "/last");
    assert_eq!(own.at(5.0, 15.0).part.name, "last");
    assert_eq!(own.at(5.0, 25.0).part.name, "first");
    assert_eq!(own.at(120.0, 5.0).part.name, "upper");
    // A box lies above all of them.
    let above = vec![Part::new(Role::Group, "box", at(100.0, 0.0))];
    let own = window(parts, above, None);
    assert_eq!(own.at(120.0, 5.0).part.name, "box");
}

/// A box takes the keys, however deep they are in it and in what lies below.
#[test]
fn what_lies_below_a_box_has_no_keys() {
    let row = Part::new(Role::TreeItem, "row", at(0.0, 0.0)).focused(true);
    let tree = Part::new(Role::Tree, "tree", at(0.0, 0.0)).with([row]);
    let field = |has_keys| Part::new(Role::Field, "field", at(50.0, 0.0)).focused(has_keys);
    let group = |has_keys| Part::new(Role::Group, "box", at(50.0, 0.0)).with([field(has_keys)]);
    let with_keys = |window: &Window| -> Vec<String> {
        let nodes = window.nodes().iter();
        let own = nodes.filter(|node| node.part.state.has_keys);
        own.map(|node| node.part.name.clone()).collect()
    };
    let open = window(vec![tree.clone()], vec![group(true)], None);
    assert_eq!(with_keys(&open), ["field"]);
    assert_eq!(open.focus().part.name, "field");
    // One without them, such as a list of proposals, leaves them where they are.
    let beside = window(vec![tree], vec![group(false)], None);
    assert_eq!(with_keys(&beside), ["row"]);
}

/// What scrolls out of its part is not there, and what shows by half is as large as that.
#[test]
fn a_part_is_cut_with_its_parts() {
    let row = |name: &str, y: f32| Part::new(Role::ListItem, name, at(0.0, y));
    let rows = [row("above", -30.0), row("half", -10.0), row("whole", 20.0)];
    let list = Rect {
        height: 200.0,
        ..at(0.0, -40.0)
    };
    let mut list = Part::new(Role::List, "list", list).with(rows);
    assert!(list.cut(at(0.0, 0.0)));
    let shown: Vec<(&str, f32, f32)> = { list.parts.iter() }
        .map(|part| (part.name.as_str(), part.rect.y, part.rect.height))
        .collect();
    assert_eq!((list.rect.y, list.rect.height), (0.0, 20.0));
    assert_eq!(shown, [("half", 0.0, 10.0)]);
    // One that only touches the edge does not show.
    assert!(!row("beside", 20.0).cut(at(0.0, 0.0)));
    assert!(!Part::new(Role::Button, "", at(40.0, 0.0)).cut(at(0.0, 0.0)));
}

/// What a layer cuts off is not there for a screen reader either.
#[test]
fn a_layer_shows_only_what_lies_in_it() {
    let row = |name: &str, y: f32| Part::new(Role::TreeItem, name, at(0.0, y));
    let layer = Layer {
        clip: Some(Rect {
            height: 30.0,
            ..at(0.0, 0.0)
        }),
        parts: vec![row("whole", 0.0), row("half", 20.0), row("gone", 40.0)],
        ..Layer::default()
    };
    let mut frame = Frame {
        layers: vec![layer],
        ..Frame::default()
    };
    let own = Window::of(&mut frame, AREA, None);
    let shown: Vec<(&str, f32)> = { own.nodes().iter().skip(1) }
        .map(|node| (node.part.name.as_str(), node.part.rect.height))
        .collect();
    assert_eq!(shown, [("whole", 20.0), ("half", 10.0)]);
}

/// What moves takes along where it opens and where its text stands.
#[test]
fn a_part_moves_with_all_that_is_in_it() {
    let mut own = Part::new(Role::TreeItem, "src", at(10.0, 20.0));
    own.opens_at = Some((15.0, 25.0));
    own.text = Some(Box::new(Text {
        rows: vec![Row {
            bytes: 0..1,
            end: 1,
            rect: at(10.0, 20.0),
            stops: vec![(0, 12.0), (1, 20.0)],
        }],
        ..text("x")
    }));
    let mut own = own.with([Part::new(Role::Button, "in", at(12.0, 22.0))]);
    own.shift((100.0, 200.0));
    assert_eq!((own.rect.x, own.rect.y), (110.0, 220.0));
    assert_eq!(own.opens_at, Some((115.0, 225.0)));
    assert_eq!((own.parts[0].rect.x, own.parts[0].rect.y), (112.0, 222.0));
    let row = &own.text.as_ref().expect("a text").rows[0];
    assert_eq!((row.rect.x, row.rect.y), (110.0, 220.0));
    assert_eq!(row.stops, [(0, 112.0), (1, 120.0)]);
}

#[test]
fn a_part_keeps_its_number_as_long_as_it_is_there() {
    let row = |name: &str, key: usize| Part::new(Role::ListItem, name, AREA).keyed(key);
    let old = window(
        vec![
            Part::new(Role::Button, "save", AREA),
            Part::new(Role::List, "list", AREA).with([row("a", 0), row("b", 1)]),
            Part::new(Role::Button, "same", AREA),
            Part::new(Role::Button, "same", AREA),
        ],
        Vec::new(),
        None,
    );
    let new = window(
        vec![
            Part::new(Role::Button, "more", AREA),
            Part::new(Role::List, "list", AREA).with([row("c", 0), row("b", 1)]),
            Part::new(Role::Button, "same", AREA),
            Part::new(Role::Button, "save", AREA),
            Part::new(Role::Button, "same", AREA),
        ],
        Vec::new(),
        None,
    );
    let ids = |window: &Window, name: &str| -> Vec<u64> {
        let nodes = window.nodes().iter();
        let own = nodes.filter(|node| node.part.name == name);
        own.map(|node| node.id).collect()
    };
    for name in ["save", "list", "b", "same"] {
        assert_eq!(ids(&old, name), ids(&new, name), "{name}");
    }
    // The first row is another one now, in the same place.
    assert_eq!(ids(&old, "a"), ids(&new, "c"));
    // Two that say the same are two.
    let same = ids(&old, "same");
    assert_eq!(same.len(), 2);
    assert_ne!(same[0], same[1]);
    // A line that says something else now is the same line.
    let line = |words: &str| {
        let own = window(vec![Part::new(Role::Label, words, AREA)], Vec::new(), None);
        own.nodes()[1].id
    };
    assert_eq!(line("1 match"), line("2 matches"));
    // A button of the same name in another part is another button.
    let inside = Part::new(Role::Group, "group", AREA);
    let inside = inside.with([Part::new(Role::Button, "save", AREA)]);
    let other = window(vec![inside], Vec::new(), None);
    assert_ne!(ids(&other, "save"), ids(&old, "save"));
}

/// The search with its field and the rows below it.
fn search(typed: &str, rows: &[&str], chosen: usize, before: Option<&Window>) -> Window {
    let mut field = Part::new(Role::Field, "search", AREA).focused(true);
    field.text = Some(Box::new(text(typed)));
    let rows = rows.iter().enumerate().map(|(index, name)| {
        let row = Part::new(Role::ListItem, *name, AREA).keyed(index);
        row.active(index == chosen)
    });
    let list = Part::new(Role::List, "results", AREA).with(rows);
    window(vec![field, list], Vec::new(), before)
}

#[test]
fn the_keys_go_along_with_the_chosen_row_until_somebody_types() {
    let focus = |window: &Window| window.focus().part.name.clone();
    let said = |new: &Window, old: &Window| -> Vec<News> {
        let is_said = |news: &News| matches!(news, News::Said(_) | News::Focus(_));
        new.since(old).into_iter().filter(is_said).collect()
    };
    let first = search("", &["a", "b"], 0, None);
    assert_eq!(focus(&first), "search");
    // Typing leaves them in the field, and what Enter would take is said.
    let typed = search("c", &["c", "cd"], 0, Some(&first));
    assert_eq!(focus(&typed), "search");
    assert_eq!(said(&typed, &first), [News::Said("c".to_owned())]);
    // The same row again is no news.
    let again = search("c", &["c", "cd"], 0, Some(&typed));
    assert_eq!(said(&again, &typed), []);
    // An arrow goes to the next row.
    let below = search("c", &["c", "cd"], 1, Some(&again));
    assert_eq!(focus(&below), "cd");
    let row = below.focus().id;
    assert_eq!(said(&below, &again), [News::Focus(row)]);
    // There they stay while nothing happens, and also at the first row.
    let still = search("c", &["c", "cd"], 1, Some(&below));
    assert_eq!(
        (focus(&still), said(&still, &below)),
        ("cd".to_owned(), vec![])
    );
    let back = search("c", &["c", "cd"], 0, Some(&still));
    assert_eq!(focus(&back), "c");
    // The next letter brings them back into the field.
    let next = search("cd", &["cd"], 0, Some(&back));
    assert_eq!(focus(&next), "search");
    let field = next.focus().id;
    let expected = [News::Focus(field), News::Said("cd".to_owned())];
    assert_eq!(said(&next, &back), expected);
}

#[test]
fn what_changes_is_told() {
    let old = window(
        vec![
            Part::new(Role::Toggle, "case", AREA).on(false),
            Part::new(Role::Label, "1 match", AREA)
                .keyed("count")
                .live(),
            Part::new(Role::Label, "quiet", AREA).keyed("quiet"),
            Part::new(Role::Tab, "a", AREA).selected(true),
            Part::new(Role::Tab, "b", AREA).selected(false),
            Part::new(Role::TreeItem, "folder", AREA).open(false),
            Part::new(Role::Number, "size", AREA).valued("13"),
            Part::new(Role::Button, "place", AREA).valued("1:1"),
            Part::new(Role::Label, "gone soon", AREA)
                .keyed("state")
                .live(),
            Part::new(Role::List, "rows", AREA).with([Part::new(Role::ListItem, "x", AREA)]),
        ],
        Vec::new(),
        None,
    );
    assert_eq!(old.since(&old), []);
    let new = window(
        vec![
            Part::new(Role::Toggle, "case", AREA).on(true),
            Part::new(Role::Label, "2 matches", AREA)
                .keyed("count")
                .live(),
            Part::new(Role::Label, "not told", AREA).keyed("quiet"),
            Part::new(Role::Tab, "a", AREA).selected(false),
            Part::new(Role::Tab, "b", AREA).selected(true),
            Part::new(Role::TreeItem, "folder", AREA).open(true),
            Part::new(Role::Number, "size", AREA).valued("14"),
            Part::new(Role::Button, "place", AREA).valued("1:2"),
            Part::new(Role::Label, "", AREA).keyed("state").live(),
            Part::new(Role::List, "rows", AREA).with([Part::new(Role::ListItem, "y", AREA)]),
            Part::new(Role::Label, "came", AREA).keyed("new").live(),
        ],
        Vec::new(),
        Some(&old),
    );
    let id = |name: &str| {
        let mut nodes = new.nodes().iter().skip(1);
        nodes.find(|node| node.part.name == name).expect(name).id
    };
    let expected = [
        News::Parts(0),
        News::On(id("case")),
        News::Name(id("2 matches")),
        News::Name(id("not told")),
        News::Open(id("folder")),
        News::Value(id("size")),
        // What stands on a button is read with its name.
        News::Name(id("place")),
        News::Name(id("")),
        News::Parts(id("rows")),
        News::Chosen(id("b")),
        News::Said("2 matches".to_owned()),
        News::Said("came".to_owned()),
    ];
    assert_eq!(new.since(&old), expected);
}

/// In a list that opens nothing is chosen anew, and in one that was there it is told once.
#[test]
fn a_list_that_opens_tells_of_no_choice() {
    let list = |chosen: usize| {
        let rows = ["a", "b"].into_iter().enumerate();
        let rows = rows
            .map(|(index, name)| Part::new(Role::ListItem, name, AREA).selected(index == chosen));
        Part::new(Role::List, "list", AREA).with(rows)
    };
    let none = window(Vec::new(), Vec::new(), None);
    let open = window(vec![list(0)], Vec::new(), Some(&none));
    assert_eq!(open.since(&none), [News::Parts(0)]);
    let next = window(vec![list(1)], Vec::new(), Some(&open));
    let row = next.nodes().iter().find(|node| node.part.name == "b");
    let row = row.expect("the row").id;
    assert_eq!(next.since(&open), [News::Chosen(row)]);
    assert_eq!(window(vec![list(1)], Vec::new(), None).since(&next), []);
}

/// What a program asks for is done the way of the mouse.
#[test]
fn an_act_presses_where_the_mouse_would() {
    let mut folder = Part::new(Role::TreeItem, "src", at(0.0, 0.0)).open(false);
    folder.opens_at = Some((5.0, 10.0));
    let file = Part::new(Role::TreeItem, "a.txt", at(0.0, 20.0));
    let number = Rect {
        width: 100.0,
        ..at(100.0, 0.0)
    };
    let field = |name: &str, y: f32, has_keys: bool, selected: (usize, usize)| {
        let mut part = Part::new(Role::Field, name, at(200.0, y)).focused(has_keys);
        part.text = Some(Box::new(Text {
            selected: vec![selected],
            has_lines: name == "text",
            ..text("one two")
        }));
        part
    };
    let parts = vec![
        folder,
        file,
        Part::new(Role::Number, "size", number),
        field("text", 0.0, true, (3, 3)),
        field("search", 40.0, false, (7, 4)),
    ];
    let own = window(parts, Vec::new(), None);
    let id = |name: &str| {
        let mut nodes = own.nodes().iter();
        nodes.find(|node| node.part.name == name).expect(name).id
    };
    let place = |act: Act| act.place(&own);
    assert_eq!(place(Act::Press(id("src"))), Some(((20.0, 10.0), 1)));
    assert_eq!(place(Act::Turn(id("src"))), Some(((5.0, 10.0), 1)));
    // A file opens with the second press, and one chooses it.
    assert_eq!(place(Act::Press(id("a.txt"))), Some(((20.0, 30.0), 2)));
    assert_eq!(place(Act::Choose(id("a.txt"))), Some(((20.0, 30.0), 1)));
    assert_eq!(place(Act::Turn(id("a.txt"))), Some(((20.0, 30.0), 1)));
    // The buttons of a number are at its ends.
    let step = |up| place(Act::Step(id("size"), up));
    assert_eq!(step(true), Some(((190.0, 10.0), 1)));
    assert_eq!(step(false), Some(((110.0, 10.0), 1)));
    let press = |clicks, (x, y)| {
        [MouseAction::Press { clicks }, MouseAction::Release].map(|action| Event::Mouse {
            action,
            x,
            y,
            modifiers: Modifiers::default(),
        })
    };
    let twice = [press(1, (20.0, 30.0)), press(2, (20.0, 30.0))].concat();
    assert_eq!(Act::Press(id("a.txt")).events(&own), twice);
    let menu = Event::ContextMenu(Some((20.0, 10.0)));
    assert_eq!(Act::Menu(id("src")).events(&own), [menu]);
    // The text with the keys is selected in at once, and another one gets them first.
    let span = Span { start: 1, end: 2 };
    let select = |span| Event::Select(span);
    assert_eq!(Act::Select(id("text"), span).events(&own), [select(span)]);
    let mut events = press(1, (220.0, 50.0)).to_vec();
    events.push(select(span));
    assert_eq!(Act::Select(id("search"), span).events(&own), events);
    // Whoever gets them has its cursor where it was.
    *events.last_mut().expect("one") = select(Span { start: 7, end: 4 });
    assert_eq!(Act::Focus(id("search")).events(&own), events);
    assert_eq!(Act::Focus(id("text")).events(&own), []);
    assert_eq!(Act::Focus(id("src")).events(&own), []);
    // What is written takes the place of all that stands there.
    let key = |key| Event::Key {
        key,
        modifiers: Modifiers::default(),
    };
    let write = |name: &str, text: &str| Act::Write(id(name), text.to_owned()).events(&own);
    let whole = select(Span { start: 0, end: 7 });
    let mut events = press(1, (220.0, 50.0)).to_vec();
    events.extend([whole.clone(), Event::Text("new".to_owned())]);
    assert_eq!(write("search", "new"), events);
    events[3] = key(Key::Delete);
    assert_eq!(write("search", ""), events);
    // A number is typed as with the keyboard, without its unit.
    let mut events = press(1, (150.0, 10.0)).to_vec();
    events.extend([Event::Text("14.5".to_owned()), key(Key::Enter)]);
    assert_eq!(write("size", " 14.5 px"), events);
    // Nobody writes a whole text, and nothing else has a place for one.
    assert_eq!(write("text", "new"), []);
    assert_eq!(write("src", "new"), []);
    // What is gone does nothing.
    let gone = [
        Act::Press(7),
        Act::Menu(7),
        Act::Select(7, span),
        Act::Focus(7),
    ];
    for act in gone {
        assert_eq!((act.place(&own), act.events(&own)), (None, Vec::new()));
    }
}

#[test]
fn a_text_tells_what_was_typed_and_where_the_cursor_is() {
    let with = |content: &str, selected: (usize, usize)| {
        let mut part = Part::new(Role::Field, "text", AREA).focused(true);
        part.text = Some(Box::new(Text {
            selected: vec![selected],
            ..text(content)
        }));
        window(vec![part], Vec::new(), None)
    };
    let old = with("ab", (1, 1));
    let id = old.focus().id;
    assert_eq!(with("ab", (1, 2)).since(&old), [News::Cursor(id)]);
    let both = [News::Text(id), News::Cursor(id)];
    assert_eq!(with("abc", (3, 3)).since(&old), both);
}

/// The lines of a terminal, of which the first one has the number `first`, with the cursor at
/// the end of line `row`.
fn output(first: u64, lines: &[&str], row: usize) -> Text {
    let content = lines.join("\n");
    let before: usize = lines[..row].iter().map(|line| line.len() + 1).sum();
    let end = before + lines[row].len();
    Text {
        selected: vec![(end, end)],
        first: Some(first),
        ..text(&content)
    }
}

#[test]
fn a_terminal_tells_the_new_lines_and_not_what_one_types() {
    let old = output(5, &["> ", ""], 0);
    let typed = output(5, &["> dir", ""], 0);
    assert_eq!(typed.written_since(&old), None);
    let done = output(5, &["> dir", "a.txt", "", "b.txt", "> "], 4);
    let said = done.written_since(&typed);
    assert_eq!(said.as_deref(), Some("a.txt\nb.txt\n>"));
    // What comes in pieces is said once, with the line in which the cursor waited.
    let waits = output(5, &["> dir", ""], 1);
    assert_eq!(waits.written_since(&typed), None);
    let first = output(5, &["> dir", "a.txt", ""], 2);
    assert_eq!(first.written_since(&waits).as_deref(), Some("a.txt"));
    let half = output(5, &["> dir", "loading"], 1);
    let whole = output(5, &["> dir", "loading ... done", "> "], 2);
    let said = whole.written_since(&half);
    assert_eq!(said.as_deref(), Some("... done\n>"));
    // The same lines further up are no news.
    let scrolled = output(7, &["", "b.txt", "> ls", "c.txt", "> "], 4);
    // Whoever types faster than the frames come hears that as well.
    let said = scrolled.written_since(&done);
    assert_eq!(said.as_deref(), Some("ls\nc.txt\n>"));
    // A program that fills the screen moves its cursor.
    let moved = output(7, &["", "b.txt", "> ls", "c.txt", "> "], 1);
    let below = output(7, &["", "b.txt", "> ls", "c.txt", "> "], 3);
    assert_eq!(below.written_since(&moved), None);
    // The window says them, whatever else there is to tell.
    let terminal = |text: Text, before: Option<&Window>| {
        let mut part = Part::new(Role::Field, "terminal", AREA).focused(true);
        part.text = Some(Box::new(text));
        window(vec![part], Vec::new(), before)
    };
    let before = terminal(typed.clone(), None);
    let news = terminal(done.clone(), Some(&before)).since(&before);
    let said = News::Said("a.txt\nb.txt\n>".to_owned());
    assert_eq!(news.last(), Some(&said), "{news:?}");
    // So much that the last line before is gone.
    let gone = output(90, &["x", "y"], 1);
    assert_eq!(gone.written_since(&done).as_deref(), Some("x\ny"));
}

const SAMPLE: &str = "let  a\u{E9} = b(c);\r\n\n  \u{1F469}\u{200D}\u{1F4BB}x\nlast";

/// Every unit of `sample`, one after the other, by the plainest of ways.
fn units(sample: &str, unit: Unit) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut start = 0;
    for line in sample.split_inclusive('\n') {
        let end = start + line.len();
        let text = line.trim_end_matches('\n').trim_end_matches('\r');
        let mut cuts = vec![0];
        match unit {
            Unit::Whole => {
                return vec![Span {
                    start: 0,
                    end: sample.len(),
                }];
            }
            Unit::Line | Unit::Row => cuts.push(line.len()),
            Unit::Character => {
                for cluster in unicode::clusters(text) {
                    cuts.push(cuts[cuts.len() - 1] + cluster.len());
                }
                cuts.push(line.len());
            }
            Unit::Word => {
                // A word begins where a letter stands behind something else, or a sign
                // behind something that is none.
                let class = |own: char| match own {
                    ' ' => 0,
                    _ if own.is_alphanumeric() => 1,
                    _ => 2,
                };
                let mut before = 0;
                for cluster in unicode::clusters(text) {
                    let at = cluster.as_ptr().addr() - text.as_ptr().addr();
                    let own = class(cluster.chars().next().expect("a character"));
                    if own != 0 && own != before {
                        cuts.push(at);
                    }
                    before = own;
                }
                cuts.extend([text.len(), line.len()]);
            }
        }
        cuts.dedup();
        for pair in cuts.windows(2) {
            spans.push(Span {
                start: start + pair[0],
                end: start + pair[1],
            });
        }
        start = end;
    }
    spans
}

const UNITS: [Unit; 5] = [
    Unit::Character,
    Unit::Word,
    Unit::Row,
    Unit::Line,
    Unit::Whole,
];

#[test]
fn every_place_lies_in_the_units_that_a_plain_look_finds() {
    let own = text(SAMPLE);
    for unit in UNITS {
        let units = units(SAMPLE, unit);
        for at in 0..SAMPLE.len() {
            let floor = own.content.floor_char_boundary(at);
            let expected = units
                .iter()
                .find(|own| (own.start..own.end).contains(&floor));
            let expected = *expected.expect("a unit");
            assert_eq!(own.unit_at(at, unit), expected, "{unit:?} {at}");
            assert_eq!(own.enclosing(Span { start: at, end: 9 }, unit), expected);
        }
        // From one to the next, there and back again.
        let (mut at, mut starts) = (0, vec![0]);
        while let Some(next) = own.next(at, unit, true) {
            assert!(next > at);
            starts.push(next);
            at = next;
        }
        let mut expected: Vec<usize> = units.iter().map(|own| own.start).collect();
        expected.push(SAMPLE.len());
        assert_eq!(starts, expected, "{unit:?}");
        let mut back = vec![SAMPLE.len()];
        while let Some(next) = own.next(back[back.len() - 1], unit, false) {
            back.push(next);
        }
        back.reverse();
        assert_eq!(back, expected, "{unit:?}");
    }
}

#[test]
fn a_stretch_moves_by_units_and_stops_at_the_last_one() {
    let own = text(SAMPLE);
    for unit in UNITS {
        let units = units(SAMPLE, unit);
        let count = i32::try_from(units.len()).expect("a few");
        for (index, from) in units.iter().enumerate() {
            let place = i32::try_from(index).expect("a few");
            for by in -count - 1..=count + 1 {
                let to = (place + by).clamp(0, count - 1);
                let expected = units[usize::try_from(to).expect("not negative")];
                let (span, went) = own.moved(*from, unit, by);
                assert_eq!(
                    (span, went),
                    (expected, to - place),
                    "{unit:?} {index} {by}"
                );
            }
        }
    }
    // From within one it goes to the units beside that, and covers all of the next one.
    let words = text("one two three");
    let within = Span { start: 5, end: 6 };
    let (before, behind) = (Span { start: 0, end: 4 }, Span { start: 8, end: 13 });
    assert_eq!(words.moved(within, Unit::Word, -1), (before, -1));
    assert_eq!(words.moved(within, Unit::Word, 1), (behind, 1));
    // A cursor stays one, and goes to the start of its own first.
    assert_eq!(words.moved(Span::at(5), Unit::Word, -1), (Span::at(4), -1));
    assert_eq!(words.moved(Span::at(5), Unit::Word, 1), (Span::at(8), 1));
    // A cursor goes behind the last character, but not beyond the last line.
    let end = SAMPLE.len();
    let last = Span::at(end - 1);
    let one = (Span::at(end), 1);
    assert_eq!(own.moved(last, Unit::Character, 5), one);
    assert_eq!(own.moved(Span::at(end - 4), Unit::Line, 1).1, 0);
    // An empty line at the end is a line.
    let own = text("a\n");
    assert_eq!(own.moved(Span::at(0), Unit::Line, 3), (Span::at(2), 1));
    assert_eq!(own.unit_at(2, Unit::Line), Span::at(2));
    let own = text("");
    for unit in UNITS {
        assert_eq!(own.moved(Span::at(0), unit, 1), (Span::at(0), 0));
        assert_eq!(own.moved(Span::at(0), unit, -1), (Span::at(0), 0));
        assert_eq!(own.unit_at(7, unit), Span::at(0));
    }
}

#[test]
fn an_end_of_a_stretch_moves_alone_and_takes_the_other_one_along() {
    let own = text("ab cd ef");
    let span = Span { start: 3, end: 5 };
    let ends = |is_end, count| own.stretched(span, is_end, Unit::Word, count);
    let of = |start, end| Span { start, end };
    assert_eq!(ends(true, 1), (of(3, 6), 1));
    assert_eq!(ends(true, 9), (of(3, 8), 2));
    assert_eq!(ends(true, -2), (of(0, 0), -2));
    assert_eq!(ends(false, -1), (of(0, 5), -1));
    assert_eq!(ends(false, 2), (of(8, 8), 2));
}

#[test]
fn a_stretch_is_read_as_long_as_somebody_wants_it() {
    let own = text(SAMPLE);
    let whole = own.unit_at(0, Unit::Whole);
    assert_eq!(own.read(whole, None), SAMPLE);
    assert_eq!(own.read(whole, Some(6)), "let  a");
    assert_eq!(own.read(whole, Some(0)), "");
    // A picture takes two units and is not cut in two.
    let picture = Span { start: 21, end: 40 };
    assert_eq!(own.read(picture, Some(1)), "");
    assert_eq!(own.read(picture, Some(2)), "\u{1F469}");
    assert_eq!(
        text("\u{1F469}x").read(Span { start: 0, end: 5 }, Some(2)),
        "\u{1F469}"
    );
    // One that is older than the text.
    let old = Span {
        start: 9000,
        end: 3,
    };
    assert_eq!(own.read(old, None), "");
}

#[test]
fn words_are_found_from_either_end() {
    let own = text("one \u{C4}one On\u{E9} one");
    let whole = own.unit_at(0, Unit::Whole);
    let find = |span, words, backward, ignores| own.find(span, words, backward, ignores);
    let of = |start, end| Some(Span { start, end });
    assert_eq!(find(whole, "one", false, false), of(0, 3));
    assert_eq!(find(whole, "one", true, false), of(15, 18));
    assert_eq!(find(whole, "\u{E4}ONE", false, true), of(4, 9));
    assert_eq!(find(whole, "\u{E4}ONE", false, false), None);
    let middle = Span { start: 6, end: 17 };
    assert_eq!(find(middle, "one", false, false), of(6, 9));
    assert_eq!(find(middle, "one", true, false), of(6, 9));
    assert_eq!(find(whole, "", false, false), None);
    // A letter can take more room than the one that stands for it.
    let own = text("STRA\u{1E9E}E");
    let whole = own.unit_at(0, Unit::Whole);
    let found = own.find(whole, "stra\u{DF}", false, true);
    assert_eq!(found, Some(Span { start: 0, end: 7 }));
}

/// A long text is looked through piece by piece, and nothing at an edge is missed.
#[test]
fn words_are_found_wherever_a_piece_ends() {
    let mut random = Random(0x14B_F1ED);
    for _ in 0..400 {
        let letters = ["a", "b", "\u{E9}", "\u{1F980}"];
        let content: String = (0..random.below(60))
            .map(|_| random.pick(&letters))
            .collect();
        let words: String = (0..=random.below(4))
            .map(|_| random.pick(&letters))
            .collect();
        let own = text(&content);
        let whole = own.unit_at(0, Unit::Whole);
        let span = |start: usize| Span {
            start,
            end: start + words.len(),
        };
        let found = |backward| own.find(whole, &words, backward, false);
        assert_eq!(
            found(false),
            content.find(&words).map(span),
            "{words} {content}"
        );
        // The last place, also where it lies over the one before.
        let mut starts = content.char_indices().map(|(at, _)| at).rev();
        let last = starts.find(|at| content[*at..].starts_with(&words));
        assert_eq!(found(true), last.map(span), "{words} {content}");
    }
}

/// Nobody gets a copy of a text of a gigabyte.
#[test]
fn a_long_text_is_told_as_far_as_somebody_listens() {
    let own = text(&"\u{1F980} ".repeat(30_000));
    let whole = own.unit_at(0, Unit::Whole);
    let units = |most| own.read(whole, most).encode_utf16().count();
    // Each picture with its blank takes three units, and none is cut in two.
    assert_eq!(units(None), 65_535);
    assert_eq!(units(Some(usize::MAX)), 65_535);
    assert_eq!(units(Some(10)), 9);
}

/// Of a few words the chosen one has the keys, to which an arrow goes.
#[test]
fn the_keys_are_at_the_chosen_one_of_a_few_words() {
    let choice = |chosen: usize, has_keys: bool| {
        let words = ["light", "dark"].into_iter().enumerate();
        let words = words
            .map(|(index, word)| Part::new(Role::Option, word, AREA).selected(index == chosen));
        let own = Part::new(Role::Choice, "scheme", AREA).with(words);
        window(vec![own.focused(has_keys)], Vec::new(), None)
    };
    let old = choice(0, true);
    assert_eq!(old.focus().part.name, "light");
    let new = choice(1, true);
    let id = new.focus().id;
    assert_eq!(new.since(&old), [News::Chosen(id), News::Focus(id)]);
    assert_eq!(choice(1, false).focus().id, 0);
    // A list has them itself.
    let row = Part::new(Role::ListItem, "row", AREA).selected(true);
    let list = Part::new(Role::List, "list", AREA)
        .with([row])
        .focused(true);
    let own = window(vec![list], Vec::new(), None);
    assert_eq!(own.focus().part.name, "list");
}

#[test]
fn a_row_says_all_that_stands_in_it() {
    let row = Part::new(Role::TreeItem, "a.txt", AREA).about("modified");
    assert_eq!(
        (row.spoken(), row.help()),
        ("a.txt, modified".to_owned(), "")
    );
    let value = Part::new(Role::Button, "Encoding", AREA)
        .valued("UTF-8")
        .about("of the file");
    assert_eq!(value.spoken(), "Encoding, UTF-8");
    assert_eq!(value.help(), "of the file");
    let number = Part::new(Role::Number, "Size", AREA).valued("13");
    assert_eq!(number.spoken(), "Size");
}

#[test]
fn a_line_without_an_end_is_looked_at_where_somebody_is() {
    let long = "word ".repeat(100_000);
    let own = text(&long);
    let middle = 250_000;
    let word = Span {
        start: middle,
        end: middle + 5,
    };
    assert_eq!(own.unit_at(middle + 2, Unit::Word), word);
    assert_eq!(own.next(middle, Unit::Word, false), Some(middle - 5));
}

/// Three rows of cells that are ten pixels wide: two of a wrapped line and an empty one.
fn shown() -> Text {
    let row = |bytes: std::ops::Range<usize>, end: usize, y: f32| {
        #[expect(clippy::cast_precision_loss, reason = "a few letters")]
        let stops = (bytes.start..=bytes.end).map(|at| (at, (at - bytes.start) as f32 * 10.0));
        Row {
            stops: stops.collect(),
            bytes,
            end,
            rect: Rect {
                x: 0.0,
                y,
                width: 300.0,
                height: 20.0,
            },
        }
    };
    Text {
        rows: vec![row(0..4, 4, 0.0), row(4..7, 8, 20.0), row(8..8, 8, 40.0)],
        ..text("abcdefg\n")
    }
}

/// One sign can be made of several characters. Between two of them there is no place: what
/// covers a part of it covers all, and a cursor shows behind it.
#[test]
fn a_cursor_within_a_sign_has_its_place_behind_it() {
    let mut own = shown();
    own.rows.truncate(1);
    own.rows[0].stops = vec![(0, 0.0), (3, 20.0), (4, 30.0)];
    let places = |start, end| -> Vec<(f32, f32)> {
        let places = own.places(Span { start, end }).into_iter();
        places.map(|own| (own.x, own.width)).collect()
    };
    assert_eq!(
        (places(0, 0), places(3, 3)),
        (vec![(0.0, 1.0)], vec![(20.0, 1.0)])
    );
    assert_eq!(
        (places(1, 1), places(2, 2)),
        (vec![(20.0, 1.0)], vec![(20.0, 1.0)])
    );
    assert_eq!(
        (places(1, 2), places(2, 4)),
        (vec![(0.0, 20.0)], vec![(0.0, 30.0)])
    );
}

#[test]
fn a_wrapped_line_is_read_row_by_row_and_has_a_place_in_each() {
    let own = shown();
    assert_eq!(own.unit_at(2, Unit::Row), Span { start: 0, end: 4 });
    assert_eq!(own.unit_at(4, Unit::Row), Span { start: 4, end: 8 });
    assert_eq!(own.unit_at(8, Unit::Row), Span::at(8));
    // At the end of a text without a last line feed the cursor stands in its last row.
    let mut whole = shown();
    whole.content = Rope::from("abcdefg");
    (whole.rows[1].end, whole.rows[2].bytes) = (7, 9..9);
    assert_eq!(whole.unit_at(7, Unit::Row), Span { start: 4, end: 7 });
    assert_eq!(own.unit_at(2, Unit::Line), Span { start: 0, end: 8 });
    let places = |start, end| -> Vec<[f32; 4]> {
        let places = own.places(Span { start, end }).into_iter();
        places
            .map(|own| [own.x, own.y, own.width, own.height])
            .collect()
    };
    assert_eq!(places(1, 3), [[10.0, 0.0, 20.0, 20.0]]);
    let both = [[20.0, 0.0, 20.0, 20.0], [0.0, 20.0, 20.0, 20.0]];
    assert_eq!(places(2, 6), both);
    let all = own.place(Span { start: 2, end: 6 }).expect("a place");
    assert_eq!(
        [all.x, all.y, all.width, all.height],
        [0.0, 0.0, 40.0, 40.0]
    );
    assert_eq!(text("abc").place(Span { start: 0, end: 2 }), None);
    // A cursor stands in one row only: in the second one at the place where the line is
    // wrapped, and at the end of the text in the last one.
    assert_eq!(places(4, 4), [[0.0, 20.0, 1.0, 20.0]]);
    assert_eq!(places(7, 7), [[30.0, 20.0, 1.0, 20.0]]);
    assert_eq!(places(8, 8), [[0.0, 40.0, 1.0, 20.0]]);
    // The point goes to the nearest side of a letter.
    for (x, y, expected) in [
        (0.0, 5.0, 0),
        (14.0, 5.0, 1),
        (16.0, 5.0, 2),
        (200.0, 5.0, 4),
        (11.0, 25.0, 5),
        (90.0, 45.0, 8),
        (90.0, 500.0, 8),
        (0.0, -50.0, 0),
    ] {
        assert_eq!(own.nearest(x, y), expected, "{x} {y}");
    }
}

#[test]
fn units_of_any_text_lie_one_behind_the_other() {
    const PIECES: [&str; 12] = [
        "a", "b1", " ", "  ", "\n", "\r\n", ".", "->", "\u{E9}", "\u{65E5}", "e\u{301}", "\t",
    ];
    let mut random = Random(0x14B);
    for _ in 0..400 {
        let sample: String = (0..random.below(30))
            .map(|_| random.pick(&PIECES))
            .collect();
        let own = text(&sample);
        for unit in UNITS {
            let mut at = 0;
            while let Some(next) = own.next(at, unit, true) {
                let here = own.unit_at(at, unit);
                assert_eq!(
                    here,
                    Span {
                        start: at,
                        end: next
                    },
                    "{sample:?} {unit:?}"
                );
                assert_eq!(own.next(next, unit, false), Some(at), "{sample:?} {unit:?}");
                at = next;
            }
            assert_eq!(at, sample.len(), "{sample:?} {unit:?}");
        }
    }
}
