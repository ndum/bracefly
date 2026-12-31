//! What the tests of the window share: a folder with files, and a window that
//! is driven by events and whose tasks in the background run at once.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use super::describing_tests::described;
use super::fields::contains;
use super::tests::pause_passes;
use super::unread::Unread;
use super::{Keys, Workspace, editor};
use crate::frame::{Frame, Glyph, Rect, Viewport};
use crate::reading::{Memory, Reader};
use crate::testing::{Held, Place, TestPlatform, glyphs_of, viewport};
use crate::ui::{App, Command, Event, Key, Language, Modifiers, MouseAction};

/// Whether each event of a driven test is followed by a look at what the window tells
/// screen readers, which takes several times as long as the test.
static LOOKS: OnceLock<bool> = OnceLock::new();

fn looks_at_descriptions() -> bool {
    std::env::var_os("BRACEFLY_TEST_DESCRIPTIONS").is_some()
}

/// The folder of the test `test` with `files`, each a path and a text.
pub(super) fn folder(test: &str, files: &[(&str, &str)]) -> Place {
    let place = Place::new(&format!("driven-{test}"));
    for (name, text) in files {
        place.write(name, text);
    }
    place
}

/// A text of `count` lines, each with its number.
pub(super) fn numbered(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// Holds what `workspace` reads from now on before each of its blocks.
pub(super) fn hold(workspace: &Workspace) -> Held {
    let held = Held::new();
    let reader = Reader::held(Memory::new(|_| None), &held);
    workspace.editor.borrow_mut().reader = reader;
    held
}

/// The editor of `windows` ends without a goodbye: the session is as it was
/// written last, and nothing is cleaned up.
pub(super) fn crash(windows: Vec<Driven>) {
    let editor = Rc::clone(&windows[0].workspace.editor);
    let platform = &windows[0].platform;
    editor.borrow_mut().write_session_now(platform);
    editor.borrow_mut().copies.end();
    windows.into_iter().for_each(std::mem::forget);
    std::mem::forget(editor);
}

/// From now on the tabs of `workspace` and the windows beside it wait for no
/// save when they close.
pub(super) fn close_at_once(workspace: &Workspace) {
    workspace.editor.borrow_mut().patience = Some(Duration::ZERO);
}

/// A window with the folder of `place`, whose files are held.
pub(super) fn holding(place: &Place) -> (Driven, Held) {
    let driven = Driven::new(place);
    let held = hold(&driven.workspace);
    (driven, held)
}

/// Where the settings file lies in the folder of a test.
pub(super) const FILE: &str = "own/settings.toml";

/// The windows that the editor opens at its start for `paths`, with the
/// settings file of `place` and the session in `session`, on a system in
/// `language`.
pub(super) fn started(
    place: &Place,
    session: Option<PathBuf>,
    paths: &[PathBuf],
    language: Language,
) -> Vec<Driven> {
    let started = editor::start(session, Some(place.join(FILE)), paths, |_| None);
    let windows = started.windows.into_iter().map(|(window, _)| {
        let mut driven = Driven::of(window);
        driven.platform.language = language;
        driven.workspace.started(&mut driven.platform);
        driven
    });
    windows.collect()
}

/// One window without a folder, on a system in `language`.
pub(super) fn empty_window(place: &Place, language: Language) -> Driven {
    let mut windows = started(place, None, &[], language);
    windows.pop().expect("a window")
}

/// What the settings file of `place` holds.
pub(super) fn saved(place: &Place) -> String {
    std::fs::read_to_string(place.join(FILE)).expect("a settings file")
}

/// Three files in two folders.
pub(super) fn three_files(test: &str) -> Place {
    folder(
        test,
        &[
            (
                "src/main.rs",
                "fn main() {\n    let one = 1;\n    one();\n}\n",
            ),
            ("src/one.rs", "// one and One\nfn one() {}\n"),
            ("readme.md", "Nothing.\nThe one.\n"),
        ],
    )
}

/// What the files of `place` hold on disk.
pub(super) fn assert_files(place: &Place, files: &[(&str, &str)]) {
    for (path, text) in files {
        let bytes = std::fs::read(place.join(path)).expect("a file");
        assert_eq!(String::from_utf8(bytes).expect("UTF-8"), *text, "{path}");
    }
}

/// The window of the tests above its status bar: 1000 by 800 pixels, cells
/// of 8 by 16.
pub(super) fn window() -> Viewport {
    Viewport {
        width: 1000,
        ..viewport(800)
    }
}

/// The whole window, as events and frames get it: with the status bar, which
/// is one row and a half high.
pub(super) fn whole_window() -> Viewport {
    Viewport {
        height: 824,
        ..window()
    }
}

/// A single press of the main button.
pub(super) const PRESS: MouseAction = MouseAction::Press { clicks: 1 };

/// A window and its platform.
pub(super) struct Driven {
    pub(super) workspace: Workspace,
    pub(super) platform: TestPlatform,
    /// The measures of the window, where a test needs others than
    /// [`whole_window`].
    pub(super) window: Option<Viewport>,
}

impl Default for Driven {
    /// A window as the program makes one, which shares what its editor has.
    fn default() -> Self {
        Self::of(Workspace::new())
    }
}

impl Driven {
    /// The window `workspace` with a platform of its own.
    pub(super) fn of(workspace: Workspace) -> Self {
        Self {
            workspace,
            platform: TestPlatform::default(),
            window: None,
        }
    }

    /// A window with the folder of `place`, the keys in the text.
    pub(super) fn new(place: &Place) -> Self {
        let mut driven = Self::of(Workspace::new());
        driven.workspace.open_folder(&place.0);
        driven.workspace.keys = Keys::Text;
        driven
    }

    /// The names of the tabs, the active one in brackets.
    pub(super) fn row(&self) -> Vec<String> {
        let workspace = &self.workspace;
        let tabs = workspace.tabs.iter().enumerate();
        tabs.map(|(index, tab)| {
            let name = tab.name(workspace.language);
            if index == workspace.tabs.active_index() {
                format!("[{name}]")
            } else {
                name
            }
        })
        .collect()
    }

    /// Another window with the same texts and the file `name` of `place`.
    pub(super) fn beside(&self, place: &Place, name: &str) -> Self {
        let editor = Rc::clone(&self.workspace.editor);
        let mut other = Self::of(Workspace::with_editor(editor));
        other.open(place, name);
        other
    }

    /// Opens the file `name` of `place` as a tab with the keys.
    pub(super) fn open(&mut self, place: &Place, name: &str) {
        self.workspace
            .open_document(&place.0.join(name), &mut self.workspace.conventions())
            .expect("the file opens");
        self.workspace.keys = Keys::Text;
        self.workspace.follow_readings();
    }

    /// Opens the file at `path` as the lists do, and takes its text as the end
    /// of their event does.
    pub(super) fn open_path(&mut self, path: impl AsRef<std::path::Path>) {
        let path = path.as_ref();
        assert!(self.workspace.open_path(path, &mut self.platform));
        self.workspace.follow_readings();
    }

    /// Chooses the row `name` in the tree and gives the tree the keys.
    pub(super) fn choose_in_tree(&mut self, name: &str) {
        let tree = self.workspace.tree.as_mut().expect("a tree");
        let row = tree
            .rows
            .iter()
            .position(|row| row.name == name)
            .expect("the row");
        tree.choose(row, 20);
        self.workspace.keys = Keys::Tree;
    }

    /// Hands `event` to the window, and then what its tasks in the
    /// background report, until they have nothing left to say.
    pub(super) fn send(&mut self, event: &Event) -> bool {
        self.send_in(event, &self.window())
    }

    fn window(&self) -> Viewport {
        self.window.unwrap_or_else(whole_window)
    }

    /// The same for a window with other measures.
    pub(super) fn send_in(&mut self, event: &Event, window: &Viewport) -> bool {
        if let Some(later) = &self.platform.later {
            later.next_event();
        }
        let changed = self.workspace.handle(event, window, &mut self.platform);
        // What comes of one task can begin others, but not for ever.
        for _ in 0..1000 {
            let Some(event) = self.platform.background.pop() else {
                if LOOKS.get_or_init(looks_at_descriptions) == &true {
                    described(&mut self.workspace, window);
                }
                return changed;
            };
            self.workspace.handle(&event, window, &mut self.platform);
        }
        panic!("the tasks in the background never end");
    }

    pub(super) fn run(&mut self, command: Command) -> bool {
        self.send(&Event::Command(command))
    }

    pub(super) fn key(&mut self, key: Key) -> bool {
        self.send(&Event::Key {
            key,
            modifiers: Modifiers::default(),
        })
    }

    /// Alt+Down.
    pub(super) fn alt_down(&mut self) -> bool {
        self.send(&Event::Key {
            key: Key::Down,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
        })
    }

    /// Types `text` a character at a time.
    pub(super) fn typed(&mut self, text: &str) {
        for character in text.chars() {
            self.send(&Event::Text(character.to_string()));
        }
    }

    /// Types `text` and presses Enter.
    pub(super) fn search(&mut self, text: &str) {
        self.typed(text);
        self.key(Key::Enter);
    }

    /// Searches the folder for `query` with the row of Replace open and
    /// types `text` as the replacement.
    pub(super) fn find_to_replace(&mut self, query: &str, text: &str) {
        self.run(Command::ReplaceInFolder);
        self.search(query);
        self.key(Key::Tab);
        self.key(Key::Delete);
        self.typed(text);
    }

    /// Replaces every `query` in the folder by `text`.
    pub(super) fn replace_all(&mut self, query: &str, text: &str) {
        self.find_to_replace(query, text);
        assert!(self.run(Command::ReplaceAll));
    }

    /// Gives the keys to the tab of the file `name`.
    pub(super) fn go_to(&mut self, name: &str) {
        let mut tabs = self.workspace.tabs.iter();
        let index = tabs.position(|tab| tab.name(Language::English) == name);
        self.workspace.activate(index.expect("a tab"));
        self.workspace.keys = Keys::Text;
    }

    /// Renames the entry `from` of the tree to `name`, which is typed over
    /// the name without its ending.
    pub(super) fn rename(&mut self, from: &str, name: &str) {
        self.choose_in_tree(from);
        self.run(Command::Rename);
        self.typed(name);
        self.key(Key::Enter);
        assert_eq!(self.errors(), [""; 0]);
    }

    /// Does `action` with the main button at `x`, `y`; returns whether the
    /// window changed.
    pub(super) fn mouse(&mut self, action: MouseAction, x: f32, y: f32) -> bool {
        self.send(&Event::Mouse {
            action,
            x,
            y,
            modifiers: Modifiers::default(),
        })
    }

    pub(super) fn click(&mut self, x: f32, y: f32) {
        self.mouse(PRESS, x, y);
        self.mouse(MouseAction::Release, x, y);
    }

    /// Presses the main button at `from` and lets it go at `to`.
    pub(super) fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.mouse(PRESS, from.0, from.1);
        self.mouse(MouseAction::Drag, to.0, to.1);
        self.mouse(MouseAction::Release, to.0, to.1);
    }

    /// The active tab's file name and its selected text.
    pub(super) fn selected(&self) -> (String, String) {
        let view = self.workspace.active_view().expect("a tab");
        let selected = view.selected().unwrap_or(view.cursor..view.cursor);
        let name = view.file_name().unwrap_or_default();
        (name, view.text.slice_to_string(selected))
    }

    /// The text of the active tab.
    pub(super) fn whole_text(&self) -> String {
        let view = self.workspace.active_view().expect("a tab");
        view.text.to_string()
    }

    /// The line of the active tab's cursor, counted from one.
    pub(super) fn line(&self) -> usize {
        let view = self.workspace.active_view().expect("a tab");
        view.text.byte_to_line(view.cursor) + 1
    }

    /// Selects the first `text` in the active tab.
    pub(super) fn select(&self, text: &str) {
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        let mut doc = tab.doc_mut();
        let view = doc.view_of(tab.id);
        let start = view.text.to_string().find(text).expect("the text");
        view.show_match(start..start + text.len(), &window());
    }

    /// Puts the cursor of the active tab at its start.
    pub(super) fn to_start(&self) {
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        tab.doc_mut().view_of(tab.id).place_cursor(0, &window());
    }

    /// Whether the text of the active file is still to come.
    pub(super) fn is_reading(&self) -> bool {
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        tab.doc().is_being_read()
    }

    /// Waits until the read of the active file has ended.
    pub(super) fn wait(&self) {
        self.wait_for(self.workspace.tabs.active_index());
    }

    /// Waits until the read of the file of tab `index` has ended.
    pub(super) fn wait_for(&self, index: usize) {
        let doc = self.workspace.tabs[index].doc();
        let Some(Unread::Reading(reading, _)) = &doc.unread else {
            panic!("no file is read");
        };
        reading.wait(None);
    }

    /// Waits until the read of the active file has ended, after which the window
    /// looks at it.
    pub(super) fn arrives(&mut self) {
        self.wait();
        assert!(self.send(&Event::Tick));
        assert!(!self.is_reading());
    }

    /// Another program opens the file `name` of `place` in the editor, a jump
    /// that Back comes back from.
    pub(super) fn go_to_file(&mut self, place: &Place, name: &str) {
        self.send(&Event::OpenPaths {
            paths: vec![place.join(name)],
            wait: None,
            routed: true,
        });
    }

    /// Waits until the change of the active file that is held against its text
    /// has come to its end, after which the window looks at it.
    pub(super) fn is_renewed(&mut self) {
        let is_held = |driven: &Self| {
            let doc = driven.workspace.tabs[driven.workspace.tabs.active_index()].doc();
            let renewal = doc.renewal.as_ref();
            renewal.inspect(|renewal| renewal.wait(None)).is_some()
        };
        assert!(is_held(self), "nothing is held against the text");
        self.send(&Event::Tick);
        assert!(!is_held(self), "it is held against the text again");
    }

    /// Lets the pause before the automatic saving pass.
    pub(super) fn a_second_passes(&mut self) {
        pause_passes(&mut self.workspace);
        self.send(&Event::Tick);
    }

    /// The messages of the boxes since the last call.
    pub(super) fn errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.platform.errors)
    }

    /// Another program writes `text` into the settings file of `place`, and
    /// the watch of the window tells of it; returns whether the window
    /// changed.
    pub(super) fn others_write(&mut self, place: &Place, text: &str) -> bool {
        place.write(FILE, text);
        self.send(&Event::SettingsChanged)
    }

    /// Everything that the window shows, row by row.
    pub(super) fn rows_shown(&mut self) -> Vec<String> {
        rows_of(glyphs_of(&self.workspace.frame(&self.window())).iter())
    }

    /// The rows of the page that stands in the place of the text, or of the
    /// text itself.
    pub(super) fn page(&mut self) -> Vec<String> {
        let window = window();
        let left = self.workspace.tree_width(&window);
        let top = Workspace::bar_height(&window);
        let bottom = f32::from(u16::try_from(window.height).expect("a small window"));
        let glyphs = glyphs_of(&self.workspace.frame(&whole_window()));
        let page = glyphs.iter();
        rows_of(
            page.filter(|glyph| glyph.x >= left && glyph.baseline > top && glyph.baseline < bottom),
        )
    }

    /// The glyphs of the bar about the active file, row by row from left to
    /// right.
    fn notice_glyphs(&mut self) -> Vec<Glyph> {
        let window = window();
        let left = self.workspace.tree_width(&window);
        let right = self.workspace.right_viewport(&window);
        let top = Workspace::bar_height(&right);
        let bottom = top
            + self
                .workspace
                .notice_height(&self.workspace.active_island(&window));
        let glyphs = self.workspace.frame(&whole_window()).glyphs.into_iter();
        let mut glyphs: Vec<Glyph> = glyphs
            .filter(|glyph| glyph.x >= left && (top..bottom).contains(&glyph.baseline))
            .collect();
        glyphs.sort_by(|before, after| {
            let row = before.baseline.total_cmp(&after.baseline);
            row.then(before.x.total_cmp(&after.x))
        });
        glyphs
    }

    /// What the bar about the active file says in all of its rows, with the
    /// buttons at the end; empty without a bar.
    pub(super) fn notice(&mut self) -> String {
        let glyphs = self.notice_glyphs();
        rows_of(glyphs.iter()).join(" ")
    }

    /// Clicks the button `label` of that bar.
    pub(super) fn press_notice(&mut self, label: &str) {
        let glyphs = self.notice_glyphs();
        let shown: Vec<char> = glyphs.iter().map(|glyph| glyph.character).collect();
        let label: Vec<char> = label.chars().filter(|own| !own.is_whitespace()).collect();
        let first = shown.windows(label.len()).rposition(|part| part == label);
        let glyph = glyphs[first.expect("the button")];
        self.click(glyph.x + 2.0, glyph.baseline);
    }
}

/// A letter: where it begins, how wide it is, and which one.
type Letter = (f32, f32, char);

/// The texts of `frame` whose letters begin in `area`, row by row, with a space
/// where a gap is.
pub(super) fn read(frame: &Frame, area: Rect) -> Vec<String> {
    let mut rows: Vec<(f32, Vec<Letter>)> = Vec::new();
    for layer in &frame.layers {
        let font = window().metrics(layer.font);
        let cell = layer.size.map_or(font, |size| font.at(size)).cell_width;
        for glyph in &layer.glyphs {
            let (x, y) = (glyph.x, glyph.baseline - 2.0);
            let is_cut = layer.clip.is_some_and(|clip| !contains(&clip, x, y));
            if is_cut || !contains(&area, x, y) {
                continue;
            }
            // A sign on a button is larger than the text beside it.
            let same = |row: f32| (row - glyph.baseline).abs() < 1.6;
            let letter = (x, cell, glyph.character);
            match rows.iter_mut().find(|(row, _)| same(*row)) {
                Some((_, letters)) => letters.push(letter),
                None => rows.push((glyph.baseline, vec![letter])),
            }
        }
    }
    rows.sort_by(|above, below| above.0.total_cmp(&below.0));
    let text = |mut letters: Vec<Letter>| {
        letters.sort_by(|left, right| left.0.total_cmp(&right.0));
        let (mut text, mut end) = (String::new(), letters[0].0);
        for (x, cell, character) in letters {
            if x > end + cell / 4.0 {
                text.push(' ');
            }
            text.push(character);
            end = x + cell;
        }
        text
    };
    rows.into_iter().map(|(_, letters)| text(letters)).collect()
}

/// The text that `glyphs` show, row by row, with a space where a gap is.
pub(super) fn rows_of<'a>(glyphs: impl Iterator<Item = &'a Glyph>) -> Vec<String> {
    let mut rows: Vec<(f32, Vec<&Glyph>)> = Vec::new();
    for glyph in glyphs {
        let same = |row: f32| (row - glyph.baseline).abs() < 0.5;
        match rows.iter_mut().find(|(row, _)| same(*row)) {
            Some((_, glyphs)) => glyphs.push(glyph),
            None => rows.push((glyph.baseline, vec![glyph])),
        }
    }
    rows.sort_by(|above, below| above.0.total_cmp(&below.0));
    rows.into_iter()
        .map(|(_, mut glyphs)| {
            glyphs.sort_by(|left, right| left.x.total_cmp(&right.x));
            let mut text = String::new();
            let mut end = glyphs[0].x;
            for glyph in glyphs {
                if glyph.x > end + 4.0 {
                    text.push(' ');
                }
                text.push(glyph.character);
                end = glyph.x + 8.0;
            }
            text
        })
        .collect()
}
