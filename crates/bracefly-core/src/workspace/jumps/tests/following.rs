//! Tests of the places of Back and Forward in texts that change in blocks
//! of lines, in another window or by another program, and in files that get
//! another name.

use super::{CONTROL, SHIFT, a, b, numbered, started};
use crate::replacements::Replacements;
use crate::testing::Random;
use crate::ui::{Command, Event, Key, Modifiers, MouseAction};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, folder, window};
use crate::workspace::jumps::Jumps;
use crate::workspace::lower::Lower;
use crate::workspace::overlay::Places;

impl Driven {
    /// Selects lines `from` to `to` of the active tab, or puts the cursor at
    /// the start of `from` where it is the same line. No event does it, so
    /// that no place is noted.
    pub(in crate::workspace) fn put(&self, from: usize, to: usize) {
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        let mut doc = tab.doc_mut();
        let view = doc.view_of(tab.id);
        let start = view.text.line_to_byte(from - 1);
        if from == to {
            view.place_cursor(start, &window());
        } else {
            let is_last = to == view.text.len_lines();
            let end = view.text.line_to_byte(to) - usize::from(!is_last);
            view.show_match(start..end, &window());
        }
    }

    /// What the line of the cursor says, without the white space around it
    /// and the signs of a comment.
    fn line_text(&self) -> String {
        let text = self.whole_text();
        let line = text.split('\n').nth(self.line() - 1).unwrap_or_default();
        line.trim().trim_start_matches(['/', ' ']).to_owned()
    }

    /// The lines that Back leads to, the last place noted first.
    fn lines_back(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        while self.run(Command::Back) {
            lines.push(self.line_text());
        }
        lines
    }

    /// Jumps from each of `lines` to the start of the text, as the only
    /// places noted.
    fn jump_from(&mut self, lines: &[usize]) {
        self.workspace.jumps = Jumps::default();
        for line in lines {
            self.put(*line, *line);
            self.press(Key::Home, CONTROL);
        }
    }
}

/// Whether `lines` are those with the numbers 140, 100 and 60, from where
/// [`Driven::jump_from`] left last.
fn assert_all_found(lines: &[String], case: &str) {
    assert_eq!(lines, ["line 140", "line 100", "line 60"], "{case}");
}

#[test]
fn the_places_go_with_their_lines_through_an_edit_of_a_block() {
    let text: String = (1..=200).map(|line| format!("    line {line}\n")).collect();
    for command in [
        Command::IndentLines,
        Command::UnindentLines,
        Command::CommentLine,
        Command::BlockComment,
        Command::MoveLineDown,
        Command::MoveLineUp,
        Command::DuplicateLine,
    ] {
        // Right after the edit, after its undo, and after its redo.
        for more in [
            &[][..],
            &[Command::Undo][..],
            &[Command::Undo, Command::Redo][..],
        ] {
            let place = folder("jumps-blocks", &[("a.rs", &text)]);
            let mut driven = Driven::new(&place);
            driven.open(&place, "a.rs");
            driven.jump_from(&[60, 100, 140]);
            driven.put(50, 150);
            assert!(driven.run(command));
            assert_ne!(driven.whole_text(), text, "{command:?}");
            for step in more {
                assert!(driven.run(*step), "{command:?}");
            }
            driven.put(1, 1);
            assert_all_found(&driven.lines_back(), &format!("{command:?} {more:?}"));
        }
    }
}

#[test]
fn the_places_go_with_their_lines_when_another_program_writes_the_file() {
    let changed = numbered(200)
        .replace("line 2\n", "a new line\nline two\n")
        .replace("line 190\n", "line one hundred ninety\n");
    // With its tab in front, behind another one, and closed.
    for case in ["in front", "behind", "closed"] {
        let (place, mut driven) = started("jumps-written");
        driven.jump_from(&[60, 100, 140]);
        driven.put(120, 120);
        if case != "in front" {
            driven.open(&place, "b.txt");
        }
        if case == "closed" {
            driven.run(Command::PreviousTab);
            driven.run(Command::CloseTab);
            driven.workspace.jumps.back.pop();
        }
        place.write("a.txt", &changed);
        driven.send(&Event::FilesChanged);
        let lines = driven.lines_back();
        if case == "closed" {
            // Of a file that changed while it was closed only the numbers of
            // the lines are known.
            assert_eq!(lines, ["line 139", "line 99", "line 59"]);
            continue;
        }
        assert_all_found(&lines, case);
        assert_eq!(driven.whole_text(), changed);
    }
    // The cursor and the first line of the window, too.
    let (place, mut driven) = started("jumps-written-window");
    driven.put(120, 120);
    let first = driven.workspace.active_view().expect("a tab").first_line();
    assert!(first > 50, "{first}");
    place.write("a.txt", &changed);
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.line_text(), "line 120");
    let view = driven.workspace.active_view().expect("a tab");
    assert_eq!(view.first_line(), first + 1);
}

#[test]
fn a_window_at_the_top_of_its_text_stays_there() {
    let (place, mut driven) = started("jumps-top");
    let mut other = driven.beside(&place, "a.txt");
    driven.to_start();
    other.to_start();
    let first = |driven: &Driven| driven.workspace.active_view().expect("a tab").first_line();
    assert_eq!((first(&driven), driven.line()), (0, 1));
    // Whole lines come in above everything, in another window and by another
    // program: the cursor goes with its line, and the window shows them.
    other.platform.clipboard = Some("one\ntwo\n".to_owned());
    other.run(Command::Paste);
    driven.send(&Event::TextsChanged);
    assert_eq!(driven.line_text(), "line 1");
    assert_eq!((first(&driven), driven.line()), (0, 3));
    driven.run(Command::Save);
    place.write("a.txt", format!("three\n{}", driven.whole_text()));
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.line_text(), "line 1");
    assert_eq!((first(&driven), driven.line()), (0, 4));
}

#[test]
fn many_edits_in_another_window_lose_no_place() {
    for is_active in [true, false] {
        let (place, mut driven) = started("jumps-elsewhere");
        driven.jump_from(&[60, 100, 140]);
        driven.put(120, 120);
        let first = driven.workspace.active_view().expect("a tab").first_line();
        let mut other = driven.beside(&place, "a.txt");
        if !is_active {
            driven.open(&place, "b.txt");
        }
        // More than the text records, each told to the first window; they
        // push its lines down.
        let lines = 30;
        for _ in 0..lines {
            for _ in 0..150 {
                other.send(&Event::Text("x".to_owned()));
                driven.send(&Event::TextsChanged);
            }
            other.key(Key::Enter);
            driven.send(&Event::TextsChanged);
        }
        if !is_active {
            driven.run(Command::PreviousTab);
        }
        assert_eq!(driven.line_text(), "line 120");
        driven.key(Key::Left);
        let now = driven.workspace.active_view().expect("a tab").first_line();
        assert_eq!(now, first + lines);
        if is_active {
            assert_all_found(&driven.lines_back(), "typed elsewhere");
        }
    }
}

#[test]
fn an_edit_of_more_changes_than_the_text_records_loses_no_place() {
    let matches = 4_500;
    let mut text = "x\n".repeat(matches);
    text.push_str(&numbered(200));
    let place = folder("jumps-replace-all", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.jump_from(&[matches + 60, matches + 100, matches + 140]);
    let mut other = driven.beside(&place, "a.txt");
    other.put(matches + 120, matches + 120);
    // Some edits of their own come before it.
    driven.typed(&"y".repeat(300));
    driven.run(Command::Replace);
    driven.typed("x");
    driven.key(Key::Tab);
    driven.typed("a\nb");
    driven.run(Command::ReplaceAll);
    driven.key(Key::Escape);
    other.send(&Event::TextsChanged);
    other.key(Key::Left);
    assert_eq!(other.line_text(), "line 119");
    assert_all_found(&driven.lines_back(), "Replace All");
}

#[test]
fn the_places_go_with_their_lines_where_replace_all_changes_every_line() {
    // So many matches that the changes of neighbouring lines are joined.
    let lines = 9_000;
    let text: String = (1..=lines).map(|line| format!("line {line} x\n")).collect();
    let place = folder("jumps-replace-lines", &[("a.txt", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    let mut other = driven.beside(&place, "a.txt");
    for more in [
        &[][..],
        &[Command::Undo][..],
        &[Command::Undo, Command::Redo],
    ] {
        driven.jump_from(&[60, 4_100, 8_140]);
        other.put(5_120, 5_120);
        driven.run(Command::Replace);
        driven.run(Command::SelectAll);
        driven.typed("x");
        driven.key(Key::Tab);
        driven.run(Command::SelectAll);
        driven.typed("y\nz");
        driven.run(Command::ReplaceAll);
        driven.key(Key::Escape);
        for step in more {
            assert!(driven.run(*step));
        }
        other.send(&Event::TextsChanged);
        other.key(Key::Right);
        let sign = if more == [Command::Undo] { "x" } else { "y" };
        assert_eq!(other.line_text(), format!("line 5120 {sign}"), "{more:?}");
        let wanted = [8_140, 4_100, 60].map(|line| format!("line {line} {sign}"));
        assert_eq!(driven.lines_back(), wanted, "{more:?}");
        // Back to the text of the start.
        while driven.whole_text() != text {
            assert!(driven.run(Command::Undo), "{more:?}");
        }
    }
}

#[test]
fn the_session_keeps_the_place_that_a_text_took_along() {
    let (place, mut driven) = started("jumps-session");
    driven.put(100, 101);
    let first = driven.workspace.active_view().expect("a tab").first_line();
    driven.open(&place, "b.txt");
    let mut other = driven.beside(&place, "a.txt");
    for _ in 0..7 {
        other.key(Key::Enter);
    }
    driven.send(&Event::TextsChanged);
    // Also what was typed last.
    other.typed("above");
    driven.send(&Event::TextsChanged);
    let record = driven.workspace.record(&driven.platform);
    let text = other.whole_text();
    let tab = &record.tabs[0];
    let selected = tab.anchor.expect("a selection")..tab.cursor;
    assert_eq!(&text[selected], "line 100\nline 101");
    assert_eq!(tab.first_line, first + 7);
}

#[test]
fn a_text_that_another_window_shows_takes_the_places_of_its_closed_tab_along() {
    let (place, mut driven) = started("jumps-closed-here");
    driven.put(100, 101);
    let mut other = driven.beside(&place, "a.txt");
    driven.open_path(place.join("b.txt"));
    driven.run(Command::PreviousTab);
    driven.run(Command::CloseTab);
    assert_eq!(driven.at(), b(1));
    for _ in 0..10 {
        other.key(Key::Enter);
    }
    other.put(200, 205);
    other.run(Command::IndentLines);
    assert!(driven.run(Command::Back));
    assert_eq!(driven.at(), a(111));
    assert_eq!(driven.selected().1, "line 100\nline 101");
}

#[test]
fn an_entry_renamed_in_another_window_is_found() {
    let text = numbered(200);
    let files = [("sub/a.txt", &*text), ("sub/deep/c.txt", ""), ("b.txt", "")];
    let place = folder("jumps-renamed", &files);
    let mut driven = Driven::new(&place);
    driven.open(&place, "sub/a.txt");
    driven.put(100, 100);
    // The folder stands open in the tree of this window.
    let tree = driven.workspace.tree.as_mut().expect("a tree");
    let row = tree.rows.iter().position(|row| row.name == "sub");
    tree.toggle(row.expect("the folder"));
    let rows = |driven: &Driven| -> Vec<String> {
        let tree = driven.workspace.tree.as_ref().expect("a tree");
        let below = tree.rows.iter().skip(1);
        below.map(|row| row.name.clone()).collect()
    };
    assert_eq!(rows(&driven), ["sub", "deep", "a.txt", "b.txt"]);
    driven.open_path(place.join("b.txt"));
    driven.run(Command::PreviousTab);
    driven.run(Command::CloseTab);
    let mut other = driven.beside(&place, "b.txt");
    other.workspace.open_folder(&place.0);
    for (from, to) in [("sub", "under"), ("under", "below")] {
        other.choose_in_tree(from);
        other.run(Command::Rename);
        other.run(Command::SelectAll);
        other.search(to);
    }
    assert!(place.join("below/a.txt").is_file());
    // The next event brings it here, whatever it is.
    driven.send(&Event::FilesChanged);
    assert_eq!(rows(&driven), ["below", "deep", "a.txt", "b.txt"]);
    assert_eq!(driven.way_back(), [a(100), b(1)]);
    let path = driven.workspace.active_path();
    assert_eq!(path, Some(place.join("b.txt")));
    driven.run(Command::Forward);
    let path = driven.workspace.active_path();
    assert_eq!(path, Some(place.join("below/a.txt")));
    // So do the closed and the recent files, and a window that opens later
    // begins without the old names.
    driven.run(Command::CloseTab);
    driven.run(Command::ReopenClosedTab);
    let path = driven.workspace.active_path();
    assert_eq!(path, Some(place.join("below/a.txt")));
    assert_eq!(driven.platform.errors, [""; 0]);
    let later = driven.beside(&place, "b.txt");
    assert_eq!(later.workspace.moves, 2);
}

#[test]
fn closed_and_recent_files_follow_a_rename_once() {
    for is_elsewhere in [false, true] {
        let files = [("a.txt", ""), ("b.txt", "")];
        let place = folder("jumps-renamed-lists", &files);
        let mut driven = Driven::new(&place);
        for (name, _) in files {
            driven.send(&Event::Dropped(vec![place.join(name)]));
        }
        driven.workspace.remove(0, true);
        let rename = |driven: &mut Driven| {
            driven.choose_in_tree("a.txt");
            driven.run(Command::Rename);
            driven.run(Command::SelectAll);
            driven.search("c.txt");
        };
        if is_elsewhere {
            let mut other = driven.beside(&place, "b.txt");
            other.workspace.open_folder(&place.0);
            rename(&mut other);
        } else {
            rename(&mut driven);
        }
        assert!(place.join("c.txt").is_file());
        driven.run(Command::RecentFiles);
        let names = driven.workspace.listed_names();
        assert_eq!(names, ["c.txt"], "{is_elsewhere}");
        driven.key(Key::Escape);
        driven.run(Command::ReopenClosedTab);
        let path = driven.workspace.active_path();
        assert_eq!(path, Some(place.join("c.txt")), "{is_elsewhere}");
        // Another file with the old name is one of its own.
        place.write("a.txt", "");
        driven.send(&Event::Dropped(vec![place.join("a.txt")]));
        driven.run(Command::CloseTab);
        driven.run(Command::RecentFiles);
        let names = driven.workspace.listed_names();
        assert!(names.contains(&"a.txt".to_owned()), "{names:?}");
        driven.key(Key::Escape);
        driven.run(Command::ReopenClosedTab);
        let path = driven.workspace.active_path();
        assert_eq!(path, Some(place.join("a.txt")), "{is_elsewhere}");
    }
}

#[test]
fn files_that_cannot_be_read_any_more_are_passed_in_silence() {
    let text = numbered(200);
    let files = [("a.txt", &*text), ("b.txt", &*text), ("c.txt", &*text)];
    let place = folder("jumps-unreadable", &files);
    let mut driven = Driven::new(&place);
    for (name, _) in files {
        driven.send(&Event::Dropped(vec![place.join(name)]));
        driven.put(100, 100);
    }
    for name in ["b.txt", "a.txt"] {
        driven.workspace.remove(usize::from(name == "b.txt"), true);
        // A folder in the place of a file cannot be read as one.
        std::fs::remove_file(place.join(name)).expect("removed");
        std::fs::create_dir(place.join(name)).expect("a folder");
    }
    driven.workspace.tabs.choose(0);
    driven.choose_in_tree("c.txt");
    assert!(!driven.run(Command::Back));
    assert_eq!(driven.platform.errors, [""; 0]);
    assert_eq!(driven.workspace.keys, Keys::Tree);
    assert_eq!(driven.workspace.tabs.len(), 1);
}

#[test]
fn a_back_without_another_place_keeps_those_near_the_cursor() {
    let (_place, mut driven) = started("jumps-keep-near");
    driven.jump_from(&[100]);
    driven.put(102, 102);
    assert!(!driven.run(Command::Back));
    assert!(!driven.run(Command::Back));
    driven.put(130, 130);
    assert_eq!(driven.way_back(), [a(100)]);
    // Two of them stay in their order.
    let (_place, mut driven) = started("jumps-keep-two-near");
    driven.jump_from(&[100, 104]);
    driven.put(102, 102);
    assert!(!driven.run(Command::Back));
    driven.put(130, 130);
    assert_eq!(driven.way_back(), [a(104), a(100)]);
    // So does Forward, which led there from line 130.
    let (_place, mut driven) = started("jumps-keep-near-forward");
    driven.jump_from(&[100]);
    driven.put(130, 130);
    assert!(driven.run(Command::Back));
    driven.put(128, 128);
    assert!(!driven.run(Command::Forward));
    driven.put(20, 20);
    assert!(driven.run(Command::Forward));
    assert_eq!(driven.line(), 130);
}

#[test]
fn a_search_ends_with_its_bar_and_with_the_panel() {
    let (_place, mut driven) = started("jumps-two-searches");
    for query in ["line 5", "line 15"] {
        driven.run(Command::Find);
        driven.run(Command::SelectAll);
        driven.typed(query);
        driven.key(Key::Enter);
        driven.key(Key::Escape);
    }
    assert_eq!(driven.line(), 151);
    assert_eq!(driven.way_back(), [a(51), a(20)]);
    // While the bar stays open, another query is the same search.
    let (_place, mut driven) = started("jumps-one-search");
    driven.run(Command::Find);
    for query in ["line 5", "line 15"] {
        driven.run(Command::SelectAll);
        driven.typed(query);
    }
    assert_eq!(driven.line(), 150);
    assert_eq!(driven.way_back(), [a(20)]);
    // In the folder it is the panel.
    for (closes, way) in [(true, vec![b(150), a(20)]), (false, vec![a(20)])] {
        let (place, mut driven) = started("jumps-two-folder-searches");
        place.write("b.txt", numbered(200).replace("line", "row"));
        for query in ["row 150", "row 170"] {
            driven.run(Command::FindInFolder);
            driven.run(Command::SelectAll);
            driven.search(query);
            driven.run(Command::NextResult);
            assert_eq!(driven.at().0, "b.txt", "{query}");
            if closes {
                driven.run(Command::FindInFolder);
                driven.key(Key::Escape);
                assert!(!driven.workspace.is_in(Lower::Search));
            }
        }
        assert_eq!(driven.at(), b(170));
        assert_eq!(driven.way_back(), way, "closes: {closes}");
    }
}

#[test]
fn a_change_from_elsewhere_does_not_end_a_search() {
    let (place, mut driven) = started("jumps-search-changes");
    let mut other = driven.beside(&place, "a.txt");
    driven.run(Command::Find);
    driven.typed("line 5");
    assert_eq!(driven.line(), 50);
    other.key(Key::Enter);
    driven.send(&Event::TextsChanged);
    driven.key(Key::Enter);
    assert_eq!(driven.line(), 52);
    other.run(Command::Save);
    let text = driven.whole_text();
    place.write("a.txt", format!("new\n{text}"));
    driven.send(&Event::FilesChanged);
    assert_eq!(driven.line(), 53);
    for _ in 0..4 {
        driven.key(Key::Enter);
    }
    assert_eq!(driven.line(), 57);
    assert_eq!(driven.way_back(), [a(22)]);
}

#[test]
fn go_to_line_is_a_jump_with_whatever_it_is_chosen() {
    let places = |driven: &Driven| {
        let rows = driven.workspace.listed_names().len();
        Places::new(rows, &window())
    };
    for case in ["Enter", "Shift+Enter", "a click", "a click with Shift"] {
        let (_place, mut driven) = started("jumps-line");
        driven.run(Command::GoToLine);
        driven.typed("150");
        let modifiers = if case.contains("Shift") {
            SHIFT
        } else {
            Modifiers::default()
        };
        if case.contains("Enter") {
            driven.press(Key::Enter, modifiers);
        } else {
            let places = places(&driven);
            driven.send(&Event::Mouse {
                action: MouseAction::Press { clicks: 1 },
                x: places.left + places.width / 2.0,
                y: places.row_top(0, &window()) + 2.0,
                modifiers,
            });
        }
        assert_eq!(driven.line(), 150, "{case}");
        assert_eq!(driven.way_back(), [a(20)], "{case}");
    }
}

#[test]
fn the_whole_text_selected_is_no_place_within_the_text() {
    let (place, mut driven) = started("jumps-all");
    driven.press(Key::End, SHIFT);
    driven.run(Command::SelectAll);
    driven.press(Key::Home, CONTROL);
    assert!(driven.run(Command::Back));
    assert_eq!(
        (driven.at(), driven.selected().1),
        (a(20), "line 20".into())
    );
    assert!(!driven.run(Command::Back));
    // The place is noted near the end of the text as well.
    driven.workspace.jumps = Jumps::default();
    driven.put(200, 200);
    driven.run(Command::SelectAll);
    assert_eq!(driven.line(), 201);
    driven.press(Key::Home, CONTROL);
    assert_eq!(driven.way_back(), [a(200)]);
    // Another file leads back to it as it was.
    driven.run(Command::SelectAll);
    driven.send(&Event::Dropped(vec![place.join("b.txt")]));
    assert!(driven.run(Command::Back));
    assert_eq!(driven.selected().1, numbered(200));
    // Where a field takes the command, the text left no place.
    let (_place, mut driven) = started("jumps-all-field");
    driven.run(Command::Find);
    driven.run(Command::SelectAll);
    assert!(driven.workspace.jumps.back.is_empty());
    driven.key(Key::Escape);
    driven.run(Command::SelectAll);
    driven.run(Command::SelectAll);
    assert_eq!(driven.workspace.jumps.back.len(), 1);
}

/// The sign of a line of [`following_walk`], which tells it from every other.
fn sign(line: &str) -> &str {
    let start = line.find("line ").unwrap_or(line.len());
    let end = line[start..].find(';').map_or(start, |at| start + at + 1);
    &line[start..end]
}

impl Driven {
    /// Puts `new` in the place of every `old` in the text.
    fn replace_each(&mut self, old: &str, new: &str) {
        let mut all = Replacements::default();
        for (at, _) in self.whole_text().match_indices(old) {
            all.push(at..at + old.len(), |out| out.push_str(new));
        }
        let tab = &self.workspace.tabs[self.workspace.tabs.active_index()];
        tab.doc_mut().view_of(tab.id).replace_ranges(&all);
        self.send(&Event::TextsChanged);
    }

    /// The sign of the line of each place that Back knows, and with
    /// `cursor` last of the line of the cursor.
    fn signs(&self, cursor: bool) -> Vec<String> {
        let text = self.whole_text();
        let lines: Vec<&str> = text.split('\n').collect();
        let places = self.workspace.jumps.back.iter().map(|place| {
            let mut place = place.clone();
            self.workspace.follow(&mut place);
            place.spot.line()
        });
        places
            .chain(cursor.then(|| self.line() - 1))
            .map(|line| sign(lines[line]).to_owned())
            .collect()
    }
}

/// What another program could make of `text`: lines indented, moved, added
/// and taken away.
fn written_elsewhere(text: &str, random: &mut Random) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    for _ in 0..random.below(5) {
        let at = random.below(lines.len() - 1);
        match random.below(4) {
            0 => lines.insert(at, "    }".to_owned()),
            1 if lines.len() > 20 => drop(lines.remove(at)),
            2 => {
                let line = lines.remove(at);
                lines.insert(random.below(lines.len()), line);
            }
            _ => {
                let to = (at + random.below(20)).min(lines.len() - 1);
                for line in &mut lines[at..to] {
                    line.insert(0, '\t');
                }
            }
        }
    }
    lines.join("\n")
}

/// Random edits in two windows with one text and by another program: the
/// places of the one window and the cursor of the other go with their lines
/// where these stand once in the text before and after. Returns how often
/// one did.
fn following_walk(random: &mut Random) -> usize {
    const COMMANDS: &[Command] = &[
        Command::IndentLines,
        Command::UnindentLines,
        Command::CommentLine,
        Command::MoveLineDown,
        Command::MoveLineUp,
        Command::DuplicateLine,
        Command::DeleteLine,
        Command::Undo,
        Command::Undo,
        Command::Redo,
    ];
    let mut text: String = (1..=60).map(|line| format!("    line {line};\n")).collect();
    if random.below(2) == 0 {
        text.pop();
    }
    let place = folder("jumps-following", &[("a.rs", &text)]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.rs");
    let mut other = driven.beside(&place, "a.rs");
    let from: Vec<usize> = (0..6).map(|_| 1 + random.below(60)).collect();
    driven.jump_from(&from);
    let (mut history, mut kept) = (Vec::new(), 0);
    for _ in 0..15 {
        let old = driven.whole_text();
        let lines = old.lines().count();
        if lines < 5 {
            break;
        }
        let from = 1 + random.below(lines);
        let to = (from + random.below(25)).min(lines);
        let is_here = random.below(2) == 0;
        let (acting, watching) = if is_here {
            (&mut driven, &mut other)
        } else {
            (&mut other, &mut driven)
        };
        // The cursor of the window that acts goes where its edit puts it.
        let signs = |acting: &Driven, watching: &Driven| {
            let mut signs = acting.signs(false);
            signs.extend(watching.signs(true));
            signs
        };
        acting.put(from, to);
        let before = signs(acting, watching);
        let step = random.below(9);
        history.push(format!("{step} at {from} to {to}, here: {is_here}"));
        match step {
            0..5 => {
                let command = random.pick(COMMANDS);
                history.push(format!("{command:?}"));
                acting.run(command);
            }
            5 => drop(acting.key(Key::Enter)),
            6 => acting.typed("x"),
            7 => acting.replace_each(";", random.pick(&["; //", ";"])),
            _ => {
                acting.run(Command::Save);
                place.write("a.rs", written_elsewhere(&old, random));
                acting.send(&Event::FilesChanged);
            }
        }
        watching.send(&Event::TextsChanged);
        let new = acting.whole_text();
        assert_eq!(watching.whole_text(), new, "{history:?}");
        let after = signs(acting, watching);
        assert_eq!(before.len(), after.len(), "{history:?}");
        for (before, after) in before.iter().zip(&after) {
            let is_one = |text: &str| text.matches(before.as_str()).count() == 1;
            if !before.is_empty() && is_one(&old) && is_one(&new) {
                assert_eq!(before, after, "{history:?}");
                kept += 1;
            }
        }
    }
    kept
}

#[test]
fn the_places_go_with_their_lines_whatever_changes_the_text() {
    let mut random = Random(0x7F7F_9ABC_DEF0_1234);
    let kept: usize = (0..120).map(|_| following_walk(&mut random)).sum();
    assert!(kept > 4_000, "{kept}");
}
