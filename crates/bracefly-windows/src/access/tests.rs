//! Tests of the provider: its objects answer as UI Automation asks them, without a window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bracefly_core::Rope;
use bracefly_core::access::{Part, Role, Row, Text, Window};
use bracefly_core::frame::{Frame, Rect};

use super::Shared;
use super::element::{Element, Root};
use crate::win32::{
    BOOL, BSTR, ExpandCollapseState_Collapsed, HeadingLevel2, IExpandCollapseProvider,
    IRawElementProviderFragment, IRawElementProviderFragmentRoot, IRawElementProviderSimple,
    ISelectionItemProvider, ISelectionProvider, ITextProvider2, ITextRangeProvider,
    IToggleProvider, IUnknown, IValueProvider, Interface, NavigateDirection_FirstChild,
    NavigateDirection_LastChild, NavigateDirection_NextSibling, NavigateDirection_Parent,
    NavigateDirection_PreviousSibling, SAFEARRAY, SafeArrayAccessData, SafeArrayDestroy,
    SafeArrayGetUBound, SafeArrayUnaccessData, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TextUnit_Character, TextUnit_Line, TextUnit_Paragraph,
    TextUnit_Word, ToggleState_On, UIA_AcceleratorKeyPropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_E_ELEMENTNOTAVAILABLE, UIA_ExpandCollapsePatternId,
    UIA_HasKeyboardFocusPropertyId, UIA_HeadingLevelPropertyId, UIA_HelpTextPropertyId,
    UIA_InvokePatternId, UIA_IsEnabledPropertyId, UIA_IsPasswordPropertyId,
    UIA_IsReadOnlyAttributeId, UIA_LevelPropertyId, UIA_NamePropertyId, UIA_PATTERN_ID,
    UIA_PROPERTY_ID, UIA_PositionInSetPropertyId, UIA_SelectionItemPatternId,
    UIA_SelectionPatternId, UIA_SizeOfSetPropertyId, UIA_TextPattern2Id, UIA_TextPatternId,
    UIA_TogglePatternId, UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UiaPoint, VARIANT,
};

const AREA: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: 800.0,
    height: 600.0,
};

fn part(role: Role, name: &str, parts: Vec<Part>) -> Part {
    let mut own = Part::default();
    own.role = role;
    own.name = name.to_owned();
    own.rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 40.0,
    };
    own.parts = parts;
    own
}

/// A tree with a folder and a file, a toggle, a heading, a number and a text with the keys.
fn window() -> Window {
    let mut folder = part(Role::TreeItem, "src", Vec::new());
    folder.state.is_open = Some(false);
    folder.state.is_selected = Some(true);
    (folder.level, folder.place) = (Some(2), Some((1, 2)));
    folder.opens_at = Some((15.0, 25.0));
    let mut file = part(Role::TreeItem, "a.txt", Vec::new());
    file.about = "modified".to_owned();
    file.state.is_selected = Some(false);
    let mut toggle = part(Role::Toggle, "Words", Vec::new());
    toggle.state.is_on = Some(true);
    toggle.state.is_disabled = true;
    toggle.about = "of the search".to_owned();
    toggle.keys = "Alt+W".to_owned();
    let mut heading = part(Role::Heading, "Title", Vec::new());
    heading.level = Some(2);
    let mut number = part(Role::Number, "Size", Vec::new());
    number.value = "13 px".to_owned();
    let mut font = part(Role::Picker, "Font", Vec::new());
    font.value = "Cascadia Code".to_owned();
    let mut token = part(Role::Field, "Token", Vec::new());
    token.state.is_secret = true;
    token.text = Some(Box::new(Text {
        content: Rope::from("dots"),
        ..Text::default()
    }));
    let mut text = part(Role::Field, "a.txt", Vec::new());
    text.state.has_keys = true;
    let row = |bytes: std::ops::Range<usize>, end: usize, y: f32| {
        #[expect(clippy::cast_precision_loss, reason = "a few letters")]
        let stops = (bytes.start..=bytes.end).map(|at| (at, (at - bytes.start) as f32 * 8.0));
        Row {
            stops: stops.collect(),
            bytes,
            end,
            rect: Rect {
                y,
                height: 16.0,
                ..AREA
            },
        }
    };
    text.text = Some(Box::new(Text {
        content: Rope::from("one two\nthree"),
        selected: vec![(4, 7)],
        rows: vec![row(0..7, 8, 0.0), row(8..13, 13, 16.0)],
        has_lines: true,
        is_fixed: false,
        first: None,
    }));
    let mut frame = Frame {
        parts: vec![
            part(Role::Tree, "Files", vec![folder, file]),
            toggle,
            heading,
            number,
            font,
            token,
            text,
        ],
        ..Frame::default()
    };
    Window::of(&mut frame, AREA, None)
}

/// What the threads know of that window, whose number is that of none.
fn shared() -> Arc<Shared> {
    Arc::new(Shared {
        window: 0,
        tree: Mutex::new(Arc::new(window())),
        is_old: AtomicBool::new(false),
        is_closed: AtomicBool::new(false),
    })
}

fn id_of(shared: &Shared, role: Role, name: &str) -> u64 {
    let tree = shared.last();
    let mut nodes = tree.nodes().iter();
    let node = nodes.find(|node| node.part.role == role && node.part.name == name);
    node.expect(name).id
}

fn element(shared: &Arc<Shared>, role: Role, name: &str) -> IRawElementProviderSimple {
    Element::new(shared, id_of(shared, role, name)).into()
}

fn property(of: &IRawElementProviderSimple, wanted: UIA_PROPERTY_ID) -> VARIANT {
    // SAFETY: an object of this test.
    unsafe { of.GetPropertyValue(wanted) }.expect("an answer")
}

fn words(of: &IRawElementProviderSimple, wanted: UIA_PROPERTY_ID) -> String {
    property(of, wanted).text()
}

fn number(of: &IRawElementProviderSimple, wanted: UIA_PROPERTY_ID) -> i32 {
    property(of, wanted).number()
}

fn pattern<T: Interface>(of: &IRawElementProviderSimple, wanted: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: an object of this test.
    let found = unsafe { of.GetPatternProvider(wanted) }.ok()?;
    Some(found.cast().expect("the interface of the pattern"))
}

/// What `array` holds, which goes with it.
fn taken<T: Copy>(array: *mut SAFEARRAY) -> Vec<T> {
    // SAFETY: an array of this kind that an object of this test made.
    unsafe {
        let last = SafeArrayGetUBound(array, 1).expect("an edge");
        let mut data: *mut T = std::ptr::null_mut();
        SafeArrayAccessData(array, (&raw mut data).cast()).expect("its data");
        let count = usize::try_from(last + 1).expect("not negative");
        let all = (0..count).map(|index| data.add(index).read()).collect();
        SafeArrayUnaccessData(array).expect("given back");
        SafeArrayDestroy(array).expect("gone");
        all
    }
}

fn string(text: &BSTR) -> String {
    String::from_utf16_lossy(text)
}

/// The objects of `array`, each of which is counted once more.
fn objects(array: *mut SAFEARRAY) -> Vec<IUnknown> {
    // SAFETY: an array of objects that an object of this test made.
    unsafe {
        let last = SafeArrayGetUBound(array, 1).expect("an edge");
        let mut data: *mut Option<IUnknown> = std::ptr::null_mut();
        SafeArrayAccessData(array, (&raw mut data).cast()).expect("its data");
        let count = usize::try_from(last + 1).expect("not negative");
        let all = (0..count).map(|index| (*data.add(index)).clone().expect("an object"));
        let all = all.collect();
        SafeArrayUnaccessData(array).expect("given back");
        SafeArrayDestroy(array).expect("gone");
        all
    }
}

#[test]
fn a_part_says_what_it_is_and_how_it_is() {
    let shared = shared();
    let folder = element(&shared, Role::TreeItem, "src");
    assert_eq!(
        number(&folder, UIA_ControlTypePropertyId),
        UIA_TreeItemControlTypeId.0
    );
    assert_eq!(words(&folder, UIA_NamePropertyId), "src");
    assert_eq!(number(&folder, UIA_LevelPropertyId), 2);
    assert_eq!(number(&folder, UIA_PositionInSetPropertyId), 1);
    assert_eq!(number(&folder, UIA_SizeOfSetPropertyId), 2);
    // What stands beside the name of a row belongs to that.
    let file = element(&shared, Role::TreeItem, "a.txt");
    assert_eq!(words(&file, UIA_NamePropertyId), "a.txt, modified");
    assert!(property(&file, UIA_HelpTextPropertyId).is_empty());
    let toggle = element(&shared, Role::Toggle, "Words");
    assert_eq!(
        number(&toggle, UIA_ControlTypePropertyId),
        UIA_ButtonControlTypeId.0
    );
    assert_eq!(words(&toggle, UIA_HelpTextPropertyId), "of the search");
    assert_eq!(words(&toggle, UIA_AcceleratorKeyPropertyId), "Alt+W");
    assert!(property(&file, UIA_AcceleratorKeyPropertyId).is_empty());
    let truth = |of, wanted| property(of, wanted).truth();
    assert!(!truth(&toggle, UIA_IsEnabledPropertyId));
    assert!(!truth(&toggle, UIA_HasKeyboardFocusPropertyId));
    let text = element(&shared, Role::Field, "a.txt");
    assert!(truth(&text, UIA_HasKeyboardFocusPropertyId));
    assert!(!truth(&text, UIA_IsPasswordPropertyId));
    let token = element(&shared, Role::Field, "Token");
    assert!(truth(&token, UIA_IsPasswordPropertyId));
    // What stands in a field of one line is its value. Of a longer text that would be all.
    assert_eq!(words(&token, UIA_ValueValuePropertyId), "dots");
    assert!(property(&text, UIA_ValueValuePropertyId).is_empty());
    let heading = element(&shared, Role::Heading, "Title");
    assert_eq!(
        number(&heading, UIA_HeadingLevelPropertyId),
        HeadingLevel2.0
    );
    assert!(property(&heading, UIA_LevelPropertyId).is_empty());
}

#[test]
fn a_part_has_the_patterns_of_what_it_is() {
    let shared = shared();
    let folder = element(&shared, Role::TreeItem, "src");
    let toggle = element(&shared, Role::Toggle, "Words");
    let size = element(&shared, Role::Number, "Size");
    let font = element(&shared, Role::Picker, "Font");
    let files = element(&shared, Role::Tree, "Files");
    // SAFETY: objects of this test.
    unsafe {
        let own: IExpandCollapseProvider =
            pattern(&folder, UIA_ExpandCollapsePatternId).expect("one that opens");
        let state = own.ExpandCollapseState().expect("it");
        assert_eq!(state, ExpandCollapseState_Collapsed);
        let own: ISelectionItemProvider =
            pattern(&folder, UIA_SelectionItemPatternId).expect("one that is chosen");
        assert!(own.IsSelected().expect("it").as_bool());
        let list = own.SelectionContainer().expect("the tree");
        assert_eq!(words(&list, UIA_NamePropertyId), "Files");
        let own: ISelectionProvider = pattern(&files, UIA_SelectionPatternId).expect("a list");
        let chosen = objects(own.GetSelection().expect("the chosen one"));
        assert_eq!(chosen.len(), 1);
        let chosen: IRawElementProviderSimple = chosen[0].cast().expect("a part");
        assert_eq!(words(&chosen, UIA_NamePropertyId), "src");
        let own: IToggleProvider = pattern(&toggle, UIA_TogglePatternId).expect("a toggle");
        assert_eq!(own.ToggleState().expect("it"), ToggleState_On);
        let own: IValueProvider = pattern(&size, UIA_ValuePatternId).expect("a value");
        assert_eq!(string(&own.Value().expect("it")), "13 px");
        assert!(!own.IsReadOnly().expect("it").as_bool());
        // One from a list is chosen there.
        let own: IValueProvider = pattern(&font, UIA_ValuePatternId).expect("a value");
        assert!(own.IsReadOnly().expect("it").as_bool());
        assert!(own.SetValue(crate::win32::w!("14")).is_err());
    }
    let none = |of, wanted| pattern::<IUnknown>(of, wanted).is_none();
    assert!(none(&toggle, UIA_InvokePatternId) && none(&toggle, UIA_TextPatternId));
    assert!(none(&files, UIA_TogglePatternId) && none(&folder, UIA_TogglePatternId));
    // A text of several lines has no value: that would be all of it.
    let text = element(&shared, Role::Field, "a.txt");
    assert!(none(&text, UIA_ValuePatternId));
}

#[test]
fn the_parts_lie_beside_and_within_each_other() {
    let shared = shared();
    let root: IRawElementProviderFragment = Root(Arc::clone(&shared)).into();
    let name =
        |of: &IRawElementProviderFragment| words(&of.cast().expect("a part"), UIA_NamePropertyId);
    // SAFETY: objects of this test.
    unsafe {
        let files = root.Navigate(NavigateDirection_FirstChild).expect("a part");
        assert_eq!(name(&files), "Files");
        let last = root.Navigate(NavigateDirection_LastChild).expect("a part");
        assert_eq!(name(&last), "a.txt");
        assert!(last.Navigate(NavigateDirection_NextSibling).is_err());
        assert!(files.Navigate(NavigateDirection_PreviousSibling).is_err());
        let folder = files
            .Navigate(NavigateDirection_FirstChild)
            .expect("a part");
        let file = folder
            .Navigate(NavigateDirection_NextSibling)
            .expect("a part");
        assert_eq!(
            (name(&folder), name(&file)),
            ("src".into(), "a.txt, modified".into())
        );
        let parent = file.Navigate(NavigateDirection_Parent).expect("a part");
        assert_eq!(name(&parent), "Files");
        // Above the first parts lies the window, which has no number of its own.
        let window = files
            .Navigate(NavigateDirection_Parent)
            .expect("the window");
        assert!(window.GetRuntimeId().expect("none").is_null());
        assert!(root.Navigate(NavigateDirection_Parent).is_err());
        let numbers: Vec<i32> = taken(folder.GetRuntimeId().expect("a number"));
        // One that says that it belongs to the window, and both halves of its own.
        assert_eq!(numbers[0], 3);
        let halves = [numbers[1], numbers[2]].map(|half| u64::from(half.cast_unsigned()));
        let own = halves[0] | halves[1] << 32;
        assert_eq!(own, id_of(&shared, Role::TreeItem, "src"));
        let rect = folder.BoundingRectangle().expect("a place");
        assert_eq!(
            [rect.left, rect.top, rect.width, rect.height],
            [10.0, 20.0, 100.0, 40.0]
        );
        let root: IRawElementProviderFragmentRoot = root.cast().expect("the window");
        assert_eq!(name(&root.GetFocus().expect("the text")), "a.txt");
        // Of those that lie over each other here the last one is above.
        let there = root.ElementProviderFromPoint(12.0, 22.0).expect("a part");
        assert_eq!(name(&there), "a.txt");
    }
}

/// The first question can come while a box is open, when nobody can describe the window.
#[test]
fn a_window_without_a_description_answers_as_well() {
    let shared = shared();
    *shared.tree.lock().expect("it") = Arc::default();
    let root: IRawElementProviderFragmentRoot = Root(Arc::clone(&shared)).into();
    // SAFETY: an object of this test.
    unsafe {
        assert!(root.GetFocus().is_err());
        let there = root.ElementProviderFromPoint(12.0, 22.0);
        let there = there.expect("the window");
        assert!(there.GetRuntimeId().expect("none").is_null());
        assert!(there.Navigate(NavigateDirection_FirstChild).is_err());
    }
}

#[test]
fn a_text_is_read_and_selected_by_stretches() {
    let shared = shared();
    let text = element(&shared, Role::Field, "a.txt");
    let text: ITextProvider2 = pattern(&text, UIA_TextPattern2Id).expect("a text");
    let says = |range: &ITextRangeProvider| {
        // SAFETY: an object of this test.
        string(&unsafe { range.GetText(-1) }.expect("a text"))
    };
    // SAFETY: objects of this test, and places for their answers.
    unsafe {
        let whole = text.DocumentRange().expect("all of it");
        assert_eq!(says(&whole), "one two\nthree");
        assert_eq!(string(&whole.GetText(5).expect("a part")), "one t");
        let chosen = objects(text.GetSelection().expect("one"));
        let chosen: ITextRangeProvider = chosen[0].cast().expect("a stretch");
        assert_eq!(says(&chosen), "two");
        let mut is_active = BOOL(0);
        let caret = text.GetCaretRange(&raw mut is_active).expect("a cursor");
        assert!(is_active.as_bool() && says(&caret).is_empty());
        let unit = |unit| {
            let own = caret.Clone().expect("the same");
            own.ExpandToEnclosingUnit(unit).expect("a unit");
            says(&own)
        };
        assert_eq!(unit(TextUnit_Character), "\n");
        assert_eq!(unit(TextUnit_Line), "one two\n");
        assert_eq!(unit(TextUnit_Paragraph), "one two\n");
        let own = whole.Clone().expect("the same");
        let (start, end) = (TextPatternRangeEndpoint_Start, TextPatternRangeEndpoint_End);
        own.MoveEndpointByRange(end, Some(&whole), start)
            .expect("moved");
        own.ExpandToEnclosingUnit(TextUnit_Word).expect("a word");
        assert_eq!(own.Move(TextUnit_Word, 1).expect("moved"), 1);
        assert_eq!(says(&own), "two");
        let order = |one: &ITextRangeProvider, other: &ITextRangeProvider| {
            let order = one.CompareEndpoints(start, Some(other), start);
            order.map_err(|error| error.raw_os_error())
        };
        let is_same = |one: &ITextRangeProvider, other: &ITextRangeProvider| {
            one.Compare(Some(other)).expect("a truth").as_bool()
        };
        assert_eq!((order(&own, &whole), order(&whole, &own)), (Ok(1), Ok(-1)));
        assert!(is_same(&own, &chosen) && !is_same(&own, &whole));
        let moved = own.MoveEndpointByUnit(end, TextUnit_Character, 2);
        assert_eq!(moved.expect("moved"), 2);
        assert_eq!(says(&own), "two\nt");
        // An end that goes before the start takes that along.
        let last = whole.Clone().expect("the same");
        let moved = last.MoveEndpointByUnit(start, TextUnit_Word, 2);
        assert_eq!(moved.expect("moved"), 2);
        last.MoveEndpointByRange(end, Some(&whole), start)
            .expect("moved");
        assert_eq!(order(&last, &whole), Ok(0));
        // Stretches of two texts have no order.
        let other = element(&shared, Role::Field, "Token");
        let other: ITextProvider2 = pattern(&other, UIA_TextPattern2Id).expect("a text");
        let other = other.DocumentRange().expect("all of it");
        assert!(!is_same(&whole, &other));
        // ERROR_INVALID_PARAMETER, as for one that is none of the editor's.
        assert_eq!(order(&whole, &other), Err(Some(87)));
        assert!(!whole.Compare(None).expect("a truth").as_bool());
        // Two rows, each with its place.
        let places: Vec<f64> = taken(own.GetBoundingRectangles().expect("places"));
        assert_eq!(places, [32.0, 0.0, 24.0, 16.0, 0.0, 16.0, 8.0, 16.0]);
        let found = whole
            .FindText(&BSTR::from("THREE"), false, true)
            .expect("it");
        assert_eq!(says(&found), "three");
        assert!(whole.FindText(&BSTR::from("THREE"), false, false).is_err());
        let there = text
            .RangeFromPoint(UiaPoint { x: 9.0, y: 20.0 })
            .expect("a place");
        there.ExpandToEnclosingUnit(TextUnit_Word).expect("a word");
        assert_eq!(says(&there), "three");
        let own = whole
            .GetAttributeValue(UIA_IsReadOnlyAttributeId)
            .expect("a truth");
        assert!(!own.truth());
        let around = whole.GetEnclosingElement().expect("the field");
        assert_eq!(words(&around, UIA_NamePropertyId), "a.txt");
        assert!(objects(whole.GetChildren().expect("none")).is_empty());
    }
}

/// A screen reader holds on to parts and texts that are gone.
#[test]
fn what_is_gone_says_so() {
    let shared = shared();
    let folder = element(&shared, Role::TreeItem, "src");
    let text = element(&shared, Role::Field, "a.txt");
    let text: ITextProvider2 = pattern(&text, UIA_TextPattern2Id).expect("a text");
    // SAFETY: objects of this test.
    let whole = unsafe { text.DocumentRange() }.expect("all of it");
    let is_gone = |error: std::io::Error| {
        let code = error.raw_os_error().map(i32::cast_unsigned);
        assert_eq!(code, Some(UIA_E_ELEMENTNOTAVAILABLE));
    };
    *shared.tree.lock().expect("it") = Arc::default();
    // SAFETY: objects of this test.
    unsafe {
        is_gone(
            folder
                .GetPropertyValue(UIA_NamePropertyId)
                .err()
                .expect("an error"),
        );
        is_gone(whole.GetText(-1).expect_err("an error"));
        *shared.tree.lock().expect("it") = Arc::new(window());
        assert_eq!(words(&folder, UIA_NamePropertyId), "src");
        // The window is closed.
        shared.is_closed.store(true, Ordering::Release);
        is_gone(
            folder
                .GetPropertyValue(UIA_NamePropertyId)
                .err()
                .expect("an error"),
        );
        is_gone(whole.GetText(-1).expect_err("an error"));
    }
}
