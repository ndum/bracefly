//! Which line of the list Replace takes next and which lines it leaves out:
//! line by line, after Undo and Redo, when lines are joined and
//! parted again, and when the search runs again.

use crate::folder_search::LIMIT;
use crate::testing::{Place, Random};
use crate::ui::{Command, Key, Language};
use crate::workspace::Keys;
use crate::workspace::driven::{Driven, assert_files, folder};

/// What the list says about Replace.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Going {
    /// The chosen line: its file and its number.
    chosen: Option<(String, usize)>,
    /// The byte from which on it still has something to replace.
    from: usize,
    /// Whether Replace went past the last line.
    ended: bool,
    /// The lines that are left out.
    left_out: Vec<(String, usize)>,
}

/// The line `number` of the file `path`.
fn at(path: &str, number: usize) -> (String, usize) {
    (path.to_owned(), number)
}

impl Driven {
    fn going(&self) -> Going {
        let results = &self.workspace.panel.results;
        let chosen = results.chosen.and_then(|row| results.line(row));
        let left_out = results.files_with_excluded().flat_map(|(file, excluded)| {
            let number = |&line: &usize| file.lines[line].number + 1;
            excluded
                .iter()
                .map(move |line| at(&file.path, number(line)))
        });
        Going {
            chosen: chosen.map(|(file, line)| at(&file.path, line.number + 1)),
            from: results.from,
            ended: results.ended,
            left_out: left_out.collect(),
        }
    }

    /// The chosen line, its file and its number.
    fn chosen_line(&self) -> (String, usize) {
        self.going().chosen.expect("a chosen line")
    }

    /// Searches the folder for `query`, an expression with `regex`, and
    /// types `text` into the field of the replacement.
    fn fill(&mut self, query: &str, regex: bool, text: &str) {
        self.run(Command::ReplaceInFolder);
        if self.workspace.panel.options.regex != regex {
            self.run(Command::ToggleRegex);
        }
        self.search(query);
        self.tab(false);
        self.run(Command::SelectAll);
        self.key(Key::Delete);
        self.typed(text);
    }

    /// The texts of the files `paths` of `place`, in their tabs or on disk.
    fn texts(&self, place: &Place, paths: &[&str]) -> Vec<String> {
        let text = |path: &&str| {
            let mut tabs = self.workspace.tabs.iter();
            tabs.find(|tab| tab.name(Language::English) == *path)
                .map_or_else(
                    || std::fs::read_to_string(place.join(path)).expect("a file"),
                    |tab| tab.doc().view.text.to_string(),
                )
        };
        paths.iter().map(text).collect()
    }
}

#[test]
fn an_empty_match_right_after_a_new_text_belongs_to_it() {
    // The empty line after the last line feed has a match too.
    for (text, query, by, steps) in [
        ("a\nb\n", "$", ";", ["a;\nb\n", "a;\nb;\n", "a;\nb;\n;"]),
        (
            "a  \nb  \n",
            "[ \\t]*$",
            "",
            ["a\nb  \n", "a\nb\n", "a\nb\n"],
        ),
    ] {
        let place = folder("empty", &[("a.txt", text)]);
        let mut driven = Driven::new(&place);
        driven.fill(query, true, by);
        for (line, step) in (1..).zip(steps) {
            assert_eq!(driven.chosen_line(), at("a.txt", line));
            assert!(!driven.going().ended);
            driven.key(Key::Enter);
            assert_files(&place, &[("a.txt", step)]);
        }
        assert!(driven.going().ended);
    }
}

#[test]
fn a_line_joined_with_a_new_text_has_only_its_own_matches_replaced() {
    let place = folder("joined", &[("a.txt", "x,\none\nb one\n")]);
    let mut driven = Driven::new(&place);
    driven.fill(",\\n|one", true, "one ");
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "xone one\nb one\n")]);
    // The new text matches as well, and what is left of the line follows it.
    let going = driven.going();
    assert_eq!((going.chosen, going.from), (Some(at("a.txt", 1)), 5));
    // The search that runs again keeps the place.
    driven.run(Command::ReplaceInFolder);
    driven.tab(false);
    assert_eq!(driven.going().from, 5);
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "xone one \nb one\n")]);
    assert_eq!(driven.chosen_line(), at("a.txt", 2));
    driven.run(Command::Undo);
    assert_eq!(driven.going().from, 5);
    // Left out is what is left of it as well, as Undo shows.
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.going().left_out, [at("a.txt", 1)]);
    driven.run(Command::Undo);
    assert_files(&place, &[("a.txt", "x,\none\nb one\n")]);
    assert_eq!(driven.going().left_out, [at("a.txt", 2)]);
    // Chosen with a key it is a line like others.
    driven.run(Command::Redo);
    driven.key(Key::Down);
    driven.key(Key::Up);
    driven.run(Command::ExcludeMatch);
    driven.key(Key::Up);
    assert_eq!(driven.going().left_out, []);
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "xone  one \nb one\n")]);
}

#[test]
fn redo_goes_on_where_the_replacing_did() {
    let files = [
        ("a.txt", "x one\ny one\n"),
        ("b.txt", "one\n"),
        ("c.txt", "one\n"),
    ];
    for text in ["1", "one+one", "one\none"] {
        let place = folder("redo", &files);
        let mut driven = Driven::new(&place);
        driven.fill("one", false, text);
        for line in 0..4 {
            let before = driven.going();
            assert_eq!(before.left_out, []);
            driven.key(Key::Enter);
            let after = driven.going();
            assert_eq!(after.ended, line == 3);
            driven.run(Command::Undo);
            assert_files(&place, &files);
            assert_eq!(driven.going(), before);
            driven.run(Command::Redo);
            assert_eq!(driven.going(), after);
            driven.run(Command::Undo);
            driven.key(Key::Down);
        }
    }
}

#[test]
fn the_end_of_the_list_stays_the_end() {
    let done = ("a.txt", "one+one\none+one\n");
    let place = folder("end", &[("a.txt", "one\none\n")]);
    let mut driven = Driven::new(&place);
    driven.fill("one", false, "one+one");
    driven.key(Key::Enter);
    driven.key(Key::Enter);
    let end = driven.going();
    assert!(end.ended);
    // The search runs again: the next press goes to the top all the same.
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.going(), end);
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[done]);
    assert_eq!(driven.chosen_line(), at("a.txt", 1));
    assert!(!driven.going().ended);
    // A line that came after it is the next one, also in another file.
    driven
        .workspace
        .panel
        .results
        .keep_line("a.txt", super::At::Past);
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.going(), end);
    place.write("a.txt", "one+one\none+one\none\n");
    driven.run(Command::ReplaceInFolder);
    let going = driven.going();
    assert_eq!((going.chosen, going.ended), (Some(at("a.txt", 3)), false));
    driven.run(Command::ReplaceMatch);
    assert!(driven.going().ended);
    place.write("b.txt", "one\n");
    driven.run(Command::ReplaceInFolder);
    let going = driven.going();
    assert_eq!((going.chosen, going.ended), (Some(at("b.txt", 1)), false));
    // Exclude at the end means the last line, and takes it in again.
    driven.run(Command::ReplaceMatch);
    assert!(driven.going().ended);
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.going().left_out, [at("b.txt", 1)]);
    driven.run(Command::ExcludeMatch);
    driven.run(Command::ReplaceMatch);
    assert_files(&place, &[("b.txt", "one+one+one+one\n")]);
}

#[test]
fn when_the_chosen_line_left_the_list_the_one_after_it_is_chosen() {
    let files = [("a.txt", "one\n"), ("b.txt", "one\n"), ("c.txt", "one\n")];
    let place = folder("left", &files);
    let mut driven = Driven::new(&place);
    driven.fill("one", false, "1");
    driven.key(Key::Down);
    assert_eq!(driven.chosen_line(), at("b.txt", 1));
    place.write("b.txt", "two\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.chosen_line(), at("c.txt", 1));
    // Without one after it, it is the last one, which was not replaced.
    place.write("c.txt", "two\n");
    driven.run(Command::ReplaceInFolder);
    let going = driven.going();
    assert_eq!((going.chosen, going.ended), (Some(at("a.txt", 1)), false));
    place.write("a.txt", "two\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.going().chosen, None);
    place.write("b.txt", "one\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.chosen_line(), at("b.txt", 1));
}

#[test]
fn a_line_left_out_stays_so_when_lines_are_joined_and_parted() {
    let text = "x,\none\nb, one\n";
    let place = folder("left-out", &[("a.txt", text)]);
    let mut driven = Driven::new(&place);
    driven.fill(",\\n|one", true, ";");
    driven.key(Key::Down);
    driven.run(Command::ExcludeMatch);
    assert_eq!(driven.going().left_out, [at("a.txt", 2)]);
    driven.key(Key::PageUp);
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "x;one\nb, one\n")]);
    assert_eq!(driven.going().left_out, [at("a.txt", 1)]);
    // Replace All passes it, and so does Undo of that in one step.
    driven.run(Command::ReplaceAll);
    assert_files(&place, &[("a.txt", "x;one\nb, ;\n")]);
    assert_eq!(driven.going().left_out, [at("a.txt", 1)]);
    driven.run(Command::Undo);
    driven.run(Command::Undo);
    assert_files(&place, &[("a.txt", text)]);
    assert_eq!(driven.going().left_out, [at("a.txt", 2)]);
    driven.run(Command::Redo);
    assert_eq!(driven.going().left_out, [at("a.txt", 1)]);
    // Lines that go up into the one before, one of them left out.
    let place = folder("breaks", &[("a.txt", "1\n2\n3\n4\n")]);
    let mut driven = Driven::new(&place);
    driven.fill("\\n", true, " ");
    driven.key(Key::Down);
    driven.run(Command::ExcludeMatch);
    driven.key(Key::PageUp);
    while !driven.going().ended {
        driven.key(Key::Enter);
    }
    assert_files(&place, &[("a.txt", "1 2\n3 4 ")]);
}

#[test]
fn undo_of_another_query_leaves_the_choice() {
    let text = "two\none\none\n";
    let place = folder("another", &[("a.txt", text), ("b.txt", "one\ntwo\n")]);
    let mut driven = Driven::new(&place);
    driven.open(&place, "a.txt");
    driven.fill("two", false, "2");
    driven.key(Key::Enter);
    driven.fill("one", false, "1");
    driven.key(Key::Down);
    driven.run(Command::ExcludeMatch);
    let before = driven.going();
    assert_eq!(before.chosen, Some(at("b.txt", 1)));
    driven.workspace.keys = Keys::Text;
    for replaced in [text, "2\none\none\n"] {
        driven.run(if replaced == text {
            Command::Undo
        } else {
            Command::Redo
        });
        assert_eq!(driven.texts(&place, &["a.txt"]), [replaced]);
        assert_eq!(driven.going(), before);
    }
    // One done with other file patterns does not either.
    driven.run(Command::Undo);
    driven.fill("two", false, "2");
    driven.tab(false);
    driven.search("a.txt");
    driven.tab(true);
    driven.key(Key::Enter);
    driven.tab(false);
    driven.run(Command::SelectAll);
    driven.key(Key::Delete);
    driven.search("");
    assert_eq!(driven.chosen_line(), at("b.txt", 2));
    driven.workspace.keys = Keys::Text;
    driven.run(Command::Undo);
    assert_eq!(driven.texts(&place, &["a.txt"]), [text]);
    assert_eq!(driven.rows().len(), 4);
    assert_eq!(driven.chosen_line(), at("b.txt", 2));
}

#[test]
fn a_list_without_lines_has_no_chosen_one() {
    let place = folder("no-lines", &[("a.txt", "one\n")]);
    let mut driven = Driven::new(&place);
    driven.fill("one", false, "1");
    driven.key(Key::Enter);
    assert!(driven.rows().is_empty());
    assert_eq!(driven.workspace.panel.results.chosen, None);
    for key in [Key::Down, Key::Up, Key::Enter] {
        assert!(!driven.key(key));
    }
}

#[test]
fn a_list_cut_at_the_limit_goes_on_behind_its_last_line() {
    // `y` is no match at the end of the first file's line.
    let many = "y\n".repeat(LIMIT + 5);
    let place = folder("behind", &[("a.txt", "ax\n"), ("b.txt", &many)]);
    let mut driven = Driven::new(&place);
    driven.fill("x$|^y", true, "y");
    driven.key(Key::Enter);
    assert_eq!(driven.chosen_line(), at("b.txt", 1));
    // The last line, whose match is replaced by itself: by now there is
    // room for the one after it.
    let last = driven.workspace.panel.results.first_line_of(0) + LIMIT - 2;
    driven.workspace.panel.results.choose(last, 9);
    assert_eq!(driven.chosen_line(), at("b.txt", LIMIT - 1));
    driven.key(Key::Enter);
    assert_eq!(driven.chosen_line(), at("b.txt", LIMIT));
    // The same where the replaced match is none any more.
    driven.run(Command::SelectAll);
    driven.typed("z");
    driven.key(Key::Enter);
    assert_eq!(driven.chosen_line(), at("b.txt", LIMIT + 1));
    assert!(!driven.going().ended);
}

#[test]
fn a_file_cut_in_a_line_goes_on_right_after_the_new_text() {
    let place = folder("in-a-line", &[("a.txt", &"x".repeat(LIMIT + 5))]);
    let mut driven = Driven::new(&place);
    driven.fill("x", false, "y");
    driven.key(Key::Enter);
    // All matches that the line has by now are still to be replaced.
    let going = driven.going();
    assert_eq!(going.chosen, Some(at("a.txt", 1)));
    assert_eq!((going.from, going.ended), (0, false));
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", &"y".repeat(LIMIT + 5))]);
    // Nothing is left to choose.
    assert_eq!(driven.workspace.panel.results.chosen, None);
}

#[test]
fn an_empty_match_after_the_last_line_of_a_cut_list_belongs_to_the_new_text() {
    let place = folder("cut-empty", &[("a.txt", &"a\n".repeat(LIMIT + 5))]);
    let mut driven = Driven::new(&place);
    driven.fill("$", true, ";");
    driven.workspace.panel.results.choose(LIMIT, 9);
    driven.key(Key::Enter);
    let going = driven.going();
    assert_eq!(going.chosen, Some(at("a.txt", LIMIT)));
    assert!(going.ended);
}

#[test]
fn a_match_that_a_new_text_brought_is_not_the_next_one() {
    // The first file is listed as a whole, the second one is cut.
    let many = "x\n".repeat(LIMIT);
    let place = folder("brought", &[("a.txt", "xb\n"), ("b.txt", &many)]);
    let mut driven = Driven::new(&place);
    driven.fill("x|^b", true, "\\n");
    driven.key(Key::Enter);
    assert_files(&place, &[("a.txt", "\nb\n")]);
    assert_eq!(driven.chosen_line(), at("b.txt", 1));
}

#[test]
fn the_line_that_shows_the_same_is_chosen_again_before_a_nearer_one() {
    let place = folder("shows", &[("a.txt", "one a\none b\none c\n")]);
    let mut driven = Driven::new(&place);
    driven.fill("one", false, "1");
    driven.key(Key::Down);
    assert_eq!(driven.chosen_line(), at("a.txt", 2));
    place.write("a.txt", "one x\none y\none z\none a\none b\none c\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.chosen_line(), at("a.txt", 5));
    // Without such a line it is the nearest one.
    place.write("a.txt", "one 1\none 2\none 3\none 4\n");
    driven.run(Command::ReplaceInFolder);
    assert_eq!(driven.chosen_line(), at("a.txt", 4));
}

#[test]
fn a_line_left_out_stays_so_when_another_program_wrote_the_file_at_once() {
    let files = [("a.txt", "x one\na longer line, one\n"), ("b.txt", "one\n")];
    let place = folder("at-once", &files);
    let mut driven = Driven::new(&place);
    driven.fill("one", false, "1");
    driven.run(Command::ExcludeMatch);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::ReplaceAll);
    let writes = driven.platform.held.take().expect("the writes");
    let ended: Vec<_> = writes.into_iter().filter_map(|write| write()).collect();
    assert_files(&place, &[("a.txt", "x one\na longer line, 1\n")]);
    // The window does not know yet that its files are written.
    place.write("a.txt", "y\nx one");
    for event in ended {
        driven.send(&event);
    }
    assert_eq!(driven.going().left_out, [at("a.txt", 2)]);
}

/// Random texts, queries and replacements from `seed`, with some lines left
/// out: line by line to the end of the list Replace makes what Replace All
/// makes at once. On the way Undo leads back to the line, and Redo on.
fn random_replacings(seed: u64) {
    const PIECES: &[&str] = &["a", "b", "ab", " ", "\n", "\n", "c", "a\n", "\r\n"];
    const QUERIES: &[(&str, bool)] = &[
        ("a", false),
        ("ab", false),
        ("a", true),
        ("^", true),
        ("$", true),
        ("a$", true),
        ("a*$", true),
        ("^a", true),
        ("^a*", true),
        ("b*", true),
        ("\\n", true),
        ("a\\n", true),
        ("a\\n|b", true),
        ("\\s+", true),
        ("a|b", true),
        ("\\bab\\b", true),
        ("(a)(b)?", true),
    ];
    const NEW: &[&str] = &["", " ", "x", "a", "aa", "b", "ab", "b\nb", "\n", "xa", "ax"];
    const PATHS: [&str; 3] = ["a.txt", "b.txt", "c.txt"];
    let mut random = Random(seed);
    for round in 0..40 {
        let files = PATHS.map(|path| {
            let text: String = (0..random.below(9))
                .map(|_| PIECES[random.below(PIECES.len())])
                .collect();
            (path, text)
        });
        let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
        let (query, regex) = QUERIES[random.below(QUERIES.len())];
        let new = NEW[random.below(NEW.len())];
        let leaves_out = [(); 12].map(|()| random.below(3) == 0);
        let has_tab = random.below(2) == 0;
        let place = folder("random-lines", &files);
        let filled = || {
            for (path, text) in files {
                place.write(path, text);
            }
            let mut driven = Driven::new(&place);
            if has_tab {
                driven.open(&place, PATHS[0]);
            }
            driven.fill(query, regex, new);
            let results = &mut driven.workspace.panel.results;
            let lines: Vec<(usize, usize)> = (0..results.file_count())
                .flat_map(|file| (0..results.file(file).lines.len()).map(move |line| (file, line)))
                .collect();
            for ((file, line), _) in lines.iter().zip(leaves_out).filter(|(_, out)| *out) {
                results.toggle_excluded(*file, *line);
            }
            driven
        };
        let told = format!("{round}: {query:?} by {new:?} in {files:?} without {leaves_out:?}");
        let mut driven = filled();
        driven.run(Command::ReplaceAll);
        let all = driven.texts(&place, &PATHS);
        // The tab of the window before must not be saved over the files.
        drop(driven);
        let mut driven = filled();
        let state = |driven: &Driven| (driven.going(), driven.texts(&place, &PATHS));
        let mut presses = 0;
        while driven.workspace.panel.results.matches > 0 && !driven.going().ended {
            let before = state(&driven);
            driven.key(Key::Enter);
            let after = state(&driven);
            if before.1 != after.1 && random.below(3) == 0 {
                driven.run(Command::Undo);
                assert_eq!(state(&driven), before, "undo {told}");
                driven.run(Command::Redo);
                assert_eq!(state(&driven), after, "redo {told}");
            }
            presses += 1;
            assert!(presses < 60, "{told}");
        }
        // A new line ending is like most of the others in its file, and in one with both
        // kinds these can be others after the first line.
        let is_free = new.contains('\n');
        let alike = |text: String| {
            if is_free {
                text.replace("\r\n", "\n")
            } else {
                text
            }
        };
        let own = driven.texts(&place, &PATHS);
        let [own, all] = [own, all].map(|all| all.into_iter().map(alike).collect::<Vec<_>>());
        assert_eq!(own, all, "{told}");
        assert!(driven.platform.errors.is_empty(), "{told}");
    }
}

#[test]
fn line_by_line_replace_makes_what_replace_all_makes() {
    random_replacings(0x7E00_1234_5678_9ABC);
}

#[test]
fn line_by_line_replace_makes_what_replace_all_makes_second_part() {
    random_replacings(0x7E7E_7E7E_0000_0003);
}
