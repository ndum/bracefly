//! Tests of the search beside the window: what shows until the
//! matches of a large text are known, and what comes of the keys that were
//! pressed meanwhile.

use std::ops::Range;
use std::time::Instant;

use super::super::bar::{FADING, LARGE_FOR_EXPRESSION, LARGE_TEXT, LIMIT, PAUSE};
use super::super::tests::{
    bar_open, counter, note, place, quads, select, selection, text, window, with_texts,
};
use super::super::{Focus, Note};
use crate::testing::TestPlatform;
use crate::ui::{App, Command, Event, Key, Modifiers, Task};
use crate::workspace::Workspace;
use crate::workspace::driven::{Driven, folder};

const MATCH: crate::frame::Color = crate::theme::DARK.search_match;

/// The words of [`large`] and where they stand.
const FIRST: Range<usize> = 0..2;
const SECOND: Range<usize> = 5..7;
const BEHIND: usize = 9 + LARGE_TEXT;
const THIRD: Range<usize> = BEHIND..BEHIND + 2;

/// A text of just over a megabyte with "ab" three times, twice in its first
/// lines and once in its last.
fn large() -> String {
    format!("ab\n  ab\n{}\nab \n", "x".repeat(LARGE_TEXT))
}

/// A window whose tasks in the background wait until the test runs them.
struct Slow {
    workspace: Workspace,
    platform: TestPlatform,
}

impl Slow {
    fn new(text: &str) -> Self {
        let platform = TestPlatform {
            held: Some(Vec::new()),
            ..TestPlatform::default()
        };
        Self {
            workspace: with_texts(&[text]),
            platform,
        }
    }

    /// A window that searches a large text for "ab" and knows its matches.
    fn searching() -> Self {
        let mut slow = Self::new(&large());
        slow.run(Command::Find);
        slow.typed("ab");
        slow.goes_on();
        assert_eq!(slow.counter(), "1/3");
        slow
    }

    fn send(&mut self, event: &Event) -> bool {
        self.workspace.handle(event, &window(), &mut self.platform)
    }

    fn run(&mut self, command: Command) -> bool {
        self.send(&Event::Command(command))
    }

    fn key(&mut self, key: Key) -> bool {
        let modifiers = Modifiers::default();
        self.send(&Event::Key { key, modifiers })
    }

    fn typed(&mut self, text: &str) {
        for character in text.chars() {
            self.send(&Event::Text(character.to_string()));
        }
    }

    /// The tasks that wait by now.
    fn tasks(&mut self) -> Vec<Task> {
        self.platform.held.replace(Vec::new()).expect("held tasks")
    }

    /// Runs the tasks that wait and hands on what they report, until nothing
    /// is left; returns how many there were.
    fn goes_on(&mut self) -> usize {
        for count in 0..100 {
            let tasks = self.tasks();
            if tasks.is_empty() {
                return count;
            }
            for event in tasks.into_iter().filter_map(|task| task()) {
                self.send(&event);
            }
        }
        panic!("the search never ends");
    }

    fn counter(&mut self) -> String {
        counter(&mut self.workspace)
    }

    /// How many matches are marked in the rows that show.
    fn marks(&mut self) -> usize {
        quads(&mut self.workspace, MATCH).len()
    }

    fn selection(&self) -> Range<usize> {
        selection(&self.workspace)
    }

    /// Lets the time pass in which the marks of the query before show.
    fn fades(&mut self) -> bool {
        let bar = self.workspace.tabs[0].bar.as_mut().expect("an open bar");
        let fading = bar.fading.as_mut().expect("what fades");
        fading.until = Instant::now();
        self.send(&Event::Tick)
    }
}

#[test]
fn a_large_text_is_searched_beside_the_window() {
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    assert_eq!(slow.goes_on(), 0, "nothing to look for yet");
    slow.typed("ab");
    // The window goes on; it neither says that there is nothing nor moves.
    // After a moment the counter says that the search takes longer.
    assert_eq!(slow.counter(), "");
    assert_eq!((slow.marks(), slow.selection()), (0, 0..0));
    assert!(!slow.send(&Event::Tick));
    assert!(slow.fades());
    assert_eq!(slow.counter(), "\u{2026}");
    assert_eq!((slow.marks(), slow.selection()), (0, 0..0));
    assert!(!slow.send(&Event::Tick));
    // The search for "a" is over, and that for "ab" has not ended.
    let mut tasks = slow.tasks();
    assert_eq!(tasks.len(), 2);
    let last = tasks.pop().expect("two of them");
    for event in tasks.into_iter().filter_map(|task| task()) {
        assert!(!slow.send(&event));
    }
    assert_eq!(slow.counter(), "\u{2026}");
    let event = last().expect("an event at its end");
    assert!(slow.send(&event));
    assert_eq!(slow.counter(), "1/3");
    assert_eq!((slow.marks(), slow.selection()), (2, FIRST));
    // Nothing is left to do, and the steps need no search.
    slow.key(Key::Enter);
    assert_eq!((slow.goes_on(), slow.selection()), (0, SECOND));
    assert_eq!(slow.workspace.search_wait(), None);
}

#[test]
fn the_marks_of_the_query_before_show_for_a_moment() {
    let mut slow = Slow::searching();
    slow.typed(" ");
    assert_eq!(slow.counter(), "1/3");
    assert_eq!((slow.marks(), slow.selection()), (2, FIRST));
    let wait = slow.workspace.search_wait().expect("a wake");
    assert!(wait <= FADING && wait > PAUSE);
    // A second key does not make the moment longer.
    let until = |slow: &Slow| {
        let bar = slow.workspace.tabs[0].bar.as_ref().expect("an open bar");
        bar.fading.as_ref().map(|fading| fading.until)
    };
    let before = until(&slow);
    slow.typed(" ");
    slow.key(Key::Backspace);
    assert_eq!(until(&slow), before);
    // Then nothing old is left, also when the search takes longer.
    assert!(slow.fades());
    assert_eq!((slow.counter(), slow.marks()), ("\u{2026}".to_owned(), 0));
    assert_eq!(slow.workspace.search_wait(), None);
    slow.goes_on();
    assert_eq!(slow.counter(), "1/1");
    assert_eq!(slow.selection(), BEHIND..BEHIND + 3);
    // In a text that changed meanwhile the old places mean nothing.
    slow.key(Key::Backspace);
    assert_eq!(slow.counter(), "1/1");
    let tab = &slow.workspace.tabs[0];
    let typed = Event::Text("y".to_owned());
    let mut platform = TestPlatform::default();
    tab.doc_mut()
        .view_of(tab.id)
        .handle(&typed, &window(), &mut platform);
    assert_eq!((slow.counter(), slow.marks()), (String::new(), 0));
    assert!(slow.fades());
    assert_eq!(slow.counter(), "\u{2026}");
    // And the counter goes on saying so while the text changes.
    slow.workspace.leave_search();
    slow.typed("z");
    assert_eq!(slow.counter(), "\u{2026}");
}

#[test]
fn the_steps_wait_for_the_matches_in_their_order() {
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    slow.typed("ab");
    slow.key(Key::Enter);
    slow.key(Key::Enter);
    assert_eq!(slow.selection(), 0..0);
    slow.goes_on();
    // The first one by the query, and two steps on from it.
    assert_eq!(
        (slow.selection(), slow.counter()),
        (THIRD, "3/3".to_owned())
    );
    assert_eq!(note(&slow.workspace), None);
    // Another query and back: the search goes on from where the steps were,
    // notes the end first, and starts anew with the next press.
    slow.typed("b");
    slow.key(Key::Backspace);
    slow.key(Key::Enter);
    slow.goes_on();
    let end = |note: Option<Note>| matches!(note, Some(Note::End { forward: true, .. }));
    assert!(end(note(&slow.workspace)));
    assert_eq!(slow.selection(), THIRD);
    slow.key(Key::Enter);
    assert_eq!((note(&slow.workspace), slow.selection()), (None, FIRST));
}

#[test]
fn another_query_gives_up_the_steps_of_the_one_before() {
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    slow.typed("a");
    slow.key(Key::Enter);
    slow.typed("b");
    slow.goes_on();
    assert_eq!(
        (slow.selection(), slow.counter()),
        (FIRST, "1/3".to_owned())
    );
}

#[test]
fn what_waits_is_given_up_when_the_user_goes_elsewhere() {
    // The cursor moves.
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    slow.typed("ab");
    slow.key(Key::Enter);
    place(&mut slow.workspace, 4);
    slow.goes_on();
    assert_eq!(slow.selection(), 4..4);
    assert_eq!(slow.counter(), "3 matches");
    // The text changes.
    let mut slow = Slow::searching();
    slow.workspace.leave_search();
    slow.run(Command::FindNext);
    assert_eq!(slow.selection(), SECOND);
    slow.run(Command::ToggleMatchCase);
    slow.run(Command::FindNext);
    slow.typed("ab");
    assert_eq!(slow.selection(), SECOND.end..SECOND.end);
    slow.goes_on();
    assert_eq!(slow.selection(), SECOND.end..SECOND.end);
    // The bar closes.
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    slow.typed("ab");
    slow.key(Key::Escape);
    slow.goes_on();
    assert_eq!((slow.selection(), bar_open(&slow.workspace)), (0..0, false));
}

#[test]
fn find_next_without_the_bar_goes_on_beside_the_window() {
    let mut slow = Slow::searching();
    slow.key(Key::Escape);
    // The matches are known, and the bar stays closed.
    slow.run(Command::FindNext);
    assert_eq!((slow.goes_on(), slow.selection()), (0, SECOND));
    assert!(!bar_open(&slow.workspace));
    // Another text has other matches, also right behind the cursor.
    place(&mut slow.workspace, 0);
    slow.typed("ab ab ");
    assert!(slow.tasks().is_empty(), "nobody asks for them yet");
    slow.key(Key::Home);
    slow.run(Command::FindNext);
    slow.run(Command::FindNext);
    assert_eq!(slow.selection(), 0..0);
    slow.goes_on();
    assert_eq!(slow.selection(), 3..5);
    assert!(!bar_open(&slow.workspace));
    // The matches of a scope are not all there are.
    let mut scoped = Slow::searching();
    select(&mut scoped.workspace, 3..8);
    scoped.run(Command::ToggleInSelection);
    scoped.goes_on();
    assert_eq!(
        (scoped.counter(), scoped.selection()),
        ("1/1".to_owned(), SECOND)
    );
    scoped.key(Key::Escape);
    scoped.run(Command::FindNext);
    scoped.goes_on();
    assert_eq!(
        (bar_open(&scoped.workspace), scoped.selection()),
        (false, THIRD)
    );
    // At the end the bar opens to say so, with the keys left to the text.
    let last = text(&slow.workspace).len() - 4;
    select(&mut slow.workspace, last..last + 2);
    slow.run(Command::FindNext);
    assert_eq!(slow.goes_on(), 0);
    let bar = slow.workspace.tabs[0].bar.as_ref().expect("an open bar");
    assert!(matches!(bar.note, Some(Note::End { forward: true, .. })));
    assert_eq!((bar.focus, slow.selection()), (Focus::Text, last..last + 2));
    slow.run(Command::FindNext);
    assert_eq!((slow.goes_on(), slow.selection()), (0, 0..2));
    // Find takes over what was found without the bar.
    slow.key(Key::Escape);
    slow.run(Command::FindNext);
    slow.run(Command::Find);
    assert_eq!(slow.counter(), "2/5");
    assert_eq!(slow.goes_on(), 0);
}

#[test]
fn replacing_waits_for_the_matches() {
    let replacing = || {
        let mut slow = Slow::new(&large());
        slow.run(Command::Replace);
        slow.key(Key::Tab);
        slow.typed("Z");
        slow.key(Key::Tab);
        slow.typed("ab");
        slow
    };
    // What waits takes the replacement that stood in the field then.
    let mut slow = replacing();
    slow.run(Command::ReplaceMatch);
    slow.key(Key::Tab);
    slow.typed("Z");
    slow.goes_on();
    assert!(text(&slow.workspace).starts_with("Z\n  ab\n"));
    assert_eq!(slow.selection(), 4..6);
    // Exclude, then all but that one.
    let mut slow = replacing();
    slow.run(Command::ExcludeMatch);
    slow.run(Command::ReplaceAll);
    slow.goes_on();
    let now = text(&slow.workspace);
    assert!(now.starts_with("ab\n  Z\n") && now.ends_with("x\nZ \n"));
    assert_eq!(note(&slow.workspace), Some(Note::Replaced(2)));
    assert_eq!(slow.counter(), "1 match");
    // Nobody types after a replacing or its undo, so that nothing pauses, and
    // what was found in the other text does not show.
    slow.run(Command::Undo);
    assert_eq!(text(&slow.workspace), large());
    assert_eq!((slow.counter(), slow.marks()), (String::new(), 0));
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(
        (slow.counter(), slow.selection()),
        ("2/3".to_owned(), SECOND)
    );
    // A replacing that was given up changes nothing.
    let mut slow = replacing();
    slow.run(Command::ReplaceAll);
    slow.key(Key::Escape);
    slow.goes_on();
    assert_eq!(text(&slow.workspace), large());
    // The match that was replaced is none at once, also an empty one, which
    // the change only moves along.
    let mut slow = replacing();
    slow.goes_on();
    slow.run(Command::ReplaceMatch);
    assert!(slow.tasks().is_empty(), "the pause is not over");
    assert!(text(&slow.workspace).starts_with("Z\n  ab\n"));
    assert_eq!((slow.counter(), slow.selection()), ("1/2".to_owned(), 4..6));
    let mut slow = Slow::new(&large());
    slow.run(Command::Replace);
    slow.run(Command::ToggleRegex);
    slow.typed("^");
    slow.workspace.search.replacement.set("Z");
    slow.goes_on();
    let count = |slow: &mut Slow| {
        let counter = slow.counter();
        let (current, count) = counter.split_once('/').expect("a match");
        (
            current.to_owned(),
            count.parse::<usize>().expect("a number"),
        )
    };
    let (first, before) = count(&mut slow);
    slow.run(Command::ReplaceMatch);
    assert!(text(&slow.workspace).starts_with("Zab\n  ab\n"));
    assert_eq!(count(&mut slow), (first, before - 1));
    assert_eq!(slow.selection(), 4..4);
    // Nor do the new texts that were made for it come in with another one.
    let mut slow = replacing();
    slow.goes_on();
    slow.run(Command::ReplaceAll);
    place(&mut slow.workspace, 3);
    slow.goes_on();
    assert_eq!(text(&slow.workspace), large());
    slow.workspace.search.replacement.set("Y");
    slow.run(Command::ReplaceAll);
    slow.goes_on();
    assert!(text(&slow.workspace).starts_with("Y\n  Y\n"));
    // An undo does not wait for the matches of the replaced text, which are
    // not those of the text that comes back.
    let mut slow = replacing();
    slow.goes_on();
    slow.run(Command::ReplaceAll);
    for event in slow.tasks().into_iter().filter_map(|task| task()) {
        slow.send(&event);
    }
    assert!(text(&slow.workspace).starts_with("Z\n  Z\n"));
    // Those of the text before do not move along with that many changes.
    assert_eq!((slow.counter(), slow.marks()), (String::new(), 0));
    slow.run(Command::Undo);
    assert_eq!(text(&slow.workspace), large());
    slow.goes_on();
    assert_eq!((slow.counter(), slow.marks()), ("1/3".to_owned(), 2));
}

#[test]
fn a_text_that_was_locked_meanwhile_is_not_replaced() {
    let mut slow = Slow::new(&large());
    slow.run(Command::Replace);
    slow.typed("ab");
    slow.run(Command::ReplaceAll);
    slow.workspace.tabs[0]
        .doc_mut()
        .relock(Some(crate::file::Lock::Own));
    slow.key(Key::Enter);
    slow.goes_on();
    assert_eq!(text(&slow.workspace), large());
    assert_eq!(slow.selection(), SECOND);
}

#[test]
fn a_change_of_the_text_moves_its_matches_along_until_they_are_found_again() {
    let mut slow = Slow::searching();
    slow.workspace.leave_search();
    place(&mut slow.workspace, 0);
    slow.typed("ab ");
    assert!(slow.tasks().is_empty(), "the typing has not paused yet");
    // The cursor stands before the first one, and the new one is not known.
    assert_eq!((slow.counter(), slow.marks()), ("1/3".to_owned(), 2));
    // A step to a match that still is one need not wait.
    slow.run(Command::FindNext);
    assert_eq!((slow.goes_on(), slow.selection()), (0, 3..5));
    // The pause is over.
    let passes = |slow: &mut Slow| {
        let bar = slow.workspace.tabs[0].bar.as_mut().expect("an open bar");
        assert!(bar.due.take().is_some());
        slow.send(&Event::Tick);
    };
    passes(&mut slow);
    assert_eq!(slow.workspace.search_wait(), None);
    assert_eq!(slow.counter(), "1/3");
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(slow.counter(), "2/4");
    // Where the next match is none any more, a step waits for the search,
    // which then begins at once.
    slow.workspace.leave_search();
    select(&mut slow.workspace, 1..2);
    slow.key(Key::Backspace);
    slow.run(Command::FindPrevious);
    assert_eq!(slow.selection(), 1..1);
    assert_eq!(slow.goes_on(), 1);
    assert!(matches!(
        note(&slow.workspace),
        Some(Note::End { forward: false, .. })
    ));
}

#[test]
fn a_query_that_comes_once_more_goes_to_a_match_of_the_text_as_it_is() {
    let mut slow = Slow::searching();
    // The first one is none any more, but moved along.
    slow.workspace.leave_search();
    select(&mut slow.workspace, 1..2);
    slow.typed("x");
    assert!(text(&slow.workspace).starts_with("ax\n  ab\n"));
    assert!(slow.tasks().is_empty(), "the typing has not paused yet");
    assert_eq!(slow.counter(), "3 matches");
    // The same query, pasted over itself.
    slow.platform.clipboard = Some("ab".to_owned());
    slow.run(Command::Find);
    slow.run(Command::Paste);
    assert_eq!(slow.selection(), 2..2);
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(
        (slow.counter(), slow.selection()),
        ("1/2".to_owned(), SECOND)
    );
}

#[test]
fn a_match_typed_behind_the_last_one_is_not_passed_over() {
    let mut slow = Slow::searching();
    slow.workspace.leave_search();
    let end = text(&slow.workspace).len();
    place(&mut slow.workspace, end);
    slow.typed("ab");
    place(&mut slow.workspace, THIRD.end);
    // The matches that moved along end there, which says nothing yet.
    slow.run(Command::FindNext);
    assert_eq!(note(&slow.workspace), None);
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(
        (slow.counter(), slow.selection()),
        ("4/4".to_owned(), end..end + 2)
    );
    assert_eq!(note(&slow.workspace), None);
}

#[test]
fn what_was_found_in_the_text_before_a_change_says_nothing() {
    let mut slow = Slow::new(&large());
    slow.run(Command::Find);
    slow.typed("ab");
    slow.workspace.leave_search();
    slow.typed("x");
    assert_eq!(slow.goes_on(), 1);
    assert_eq!((slow.counter(), slow.marks()), (String::new(), 0));
    let bar = slow.workspace.tabs[0].bar.as_mut().expect("an open bar");
    assert!(bar.due.take().is_some());
    slow.send(&Event::Tick);
    assert_eq!(slow.goes_on(), 1);
    assert_eq!((slow.counter(), slow.marks()), ("1/3".to_owned(), 2));
}

#[test]
fn a_match_whose_text_is_gone_is_none_at_once() {
    let mut slow = Slow::searching();
    slow.workspace.leave_search();
    select(&mut slow.workspace, FIRST);
    slow.key(Key::Delete);
    assert!(slow.tasks().is_empty(), "the typing has not paused yet");
    assert_eq!((slow.counter(), slow.marks()), ("2 matches".to_owned(), 1));
}

/// Every match would move along with every change, which are 700 times 800
/// steps here and 40 million after a Replace All in 20 MB.
#[test]
fn many_matches_do_not_move_along_with_many_changes() {
    for (count, is_known) in [(700, true), (800, false)] {
        let mut slow = Slow::new(&format!("{}{}", "ab-\n".repeat(count), large()));
        slow.run(Command::Replace);
        slow.typed("-");
        slow.key(Key::Tab);
        slow.typed("+");
        slow.run(Command::ReplaceAll);
        slow.goes_on();
        slow.run(Command::Find);
        slow.typed("ab");
        slow.goes_on();
        let all = (count + 3).to_string();
        assert!(slow.counter().contains(&all));
        // An undo with the keys in the text waits for a pause as typing does.
        slow.workspace.leave_search();
        slow.run(Command::Undo);
        assert!(text(&slow.workspace).starts_with("ab-\nab-\n"));
        assert!(slow.tasks().is_empty(), "the pause is not over");
        assert_eq!(slow.counter().contains(&all), is_known);
        assert_eq!(slow.marks() > 0, is_known);
        let bar = slow.workspace.tabs[0].bar.as_mut().expect("an open bar");
        assert!(bar.due.take().is_some());
        slow.send(&Event::Tick);
        assert_eq!(slow.goes_on(), 1);
        assert!(slow.counter().contains(&all) && slow.marks() > 0);
    }
}

#[test]
fn a_tidied_text_is_searched_again() {
    for trims in [true, false] {
        let config = format!("root = true\n[*]\ntrim_trailing_whitespace = {trims}\n");
        let files = [("a.txt", &*large()), (".editorconfig", &*config)];
        let place = folder("search-tidied", &files);
        let mut driven = Driven::new(&place);
        driven.open(&place, "a.txt");
        driven.run(Command::Find);
        driven.typed("ab");
        driven.workspace.leave_search();
        driven.key(Key::End);
        driven.typed("  ");
        driven.key(Key::Down);
        // The matches are found again before the save, which takes the two
        // spaces.
        let bar = driven.workspace.tabs[0].bar.as_mut().expect("an open bar");
        assert!(bar.due.take().is_some());
        driven.send(&Event::Tick);
        driven.a_second_passes();
        assert_eq!(driven.whole_text().starts_with("ab\n"), trims);
        let bar = driven.workspace.tabs[0].bar.as_ref().expect("an open bar");
        assert_eq!(bar.due.is_some(), trims);
    }
}

#[test]
fn back_returns_from_a_step_that_came_later() {
    let lines = "\n".repeat(200);
    let mut slow = Slow::new(&format!("{lines}{}", large()));
    slow.run(Command::Find);
    slow.typed("ab");
    slow.goes_on();
    slow.key(Key::Escape);
    place(&mut slow.workspace, 0);
    slow.typed("y");
    slow.run(Command::FindNext);
    assert_eq!(slow.selection(), 1..1);
    // Something else happens before the search has ended.
    slow.send(&Event::Focus(false));
    slow.goes_on();
    assert_eq!(slow.selection(), 201..203);
    slow.run(Command::Back);
    assert_eq!(slow.selection(), 1..1);
}

#[test]
fn the_note_at_an_end_counts_for_its_direction() {
    let mut slow = Slow::new("ab");
    slow.run(Command::Find);
    slow.typed("ab");
    let steps = [Command::FindPrevious, Command::FindNext];
    for forward in [true, false, true] {
        slow.run(steps[usize::from(forward)]);
        let Some(Note::End { forward: noted, .. }) = note(&slow.workspace) else {
            panic!("no note");
        };
        assert_eq!((noted, slow.selection()), (forward, 0..2));
    }
    slow.run(Command::FindNext);
    assert_eq!((note(&slow.workspace), slow.selection()), (None, 0..2));
}

#[test]
fn an_empty_match_right_behind_the_last_one_listed_is_none() {
    // An empty one at the start, then an "a" and an empty one in each line:
    // the list ends with an "a".
    let mut slow = Slow::new(&format!("b{}", "ab\n".repeat(LIMIT)));
    slow.run(Command::Find);
    slow.run(Command::ToggleRegex);
    slow.typed("a*");
    slow.goes_on();
    assert_eq!(slow.counter(), format!("{LIMIT}+"));
    let last = 1 + 3 * (LIMIT / 2 - 1);
    let list = slow.workspace.tabs[0].bar.as_ref().expect("an open bar");
    let matches = &list.list.as_ref().expect("the matches").matches;
    assert_eq!(matches[..3], [0..0, 1..2, 3..3]);
    assert_eq!(matches.last(), Some(&(last..last + 1)));
    select(&mut slow.workspace, last..last + 1);
    slow.run(Command::FindNext);
    slow.goes_on();
    assert_eq!(slow.selection(), last + 2..last + 2);
    slow.run(Command::FindPrevious);
    slow.goes_on();
    assert_eq!(slow.selection(), last..last + 1);
}

/// All matches of an expression together can take time with the square of the
/// text, so they are looked for beside the window much sooner than those of a
/// word.
#[test]
fn the_matches_of_an_expression_are_looked_for_beside_the_window() {
    let lines = LARGE_FOR_EXPRESSION / 4;
    for (is_expression, lines, is_beside) in [
        (false, lines, false),
        (true, lines - 1, false),
        (true, lines, true),
    ] {
        let mut slow = Slow::new(&"{ x\n".repeat(lines));
        slow.run(Command::Find);
        let query = if is_expression {
            slow.run(Command::ToggleRegex);
            r"\{[^}]*\}|\{"
        } else {
            "{"
        };
        slow.typed(query);
        let counter = format!("1/{lines}");
        assert_eq!(slow.counter() == counter, !is_beside, "{lines}");
        slow.goes_on();
        assert_eq!(slow.counter(), counter);
    }
}

#[test]
fn a_match_that_is_selected_beyond_the_list_is_replaced() {
    let mut slow = Slow::new(&"word\n".repeat(LIMIT + 10));
    slow.run(Command::Replace);
    slow.typed("word");
    slow.workspace.search.replacement.set("Z");
    let at = 5 * (LIMIT + 5);
    select(&mut slow.workspace, at..at + 4);
    slow.run(Command::ReplaceMatch);
    assert_eq!(text(&slow.workspace)[at - 5..at + 7], *"word\nZ\nword\n");
    assert_eq!(slow.selection(), at + 2..at + 6);
    // One that is excluded there shows as that.
    slow.run(Command::ExcludeMatch);
    let tab = &slow.workspace.tabs[0];
    let bar = tab.bar.as_ref().expect("an open bar");
    let excluded = bar.marks(&tab.doc().view).excluded;
    assert_eq!((excluded.len(), &excluded[0]), (1, &(at + 2..at + 6)));
}

#[test]
fn the_matches_beyond_the_list_are_looked_for_from_the_cursor() {
    let count = LIMIT + 200_000;
    let mut slow = Slow::new(&"word\n".repeat(count));
    slow.run(Command::Find);
    slow.typed("word");
    slow.goes_on();
    assert_eq!((slow.counter(), slow.marks()), (format!("{LIMIT}+"), 0));
    assert_eq!(slow.selection(), 0..4);
    // Back from the first one goes to the last after the note.
    slow.run(Command::FindPrevious);
    assert_eq!((slow.goes_on(), slow.selection()), (0, 0..4));
    slow.run(Command::FindPrevious);
    assert_eq!(slow.selection(), 0..4);
    assert_eq!(slow.goes_on(), 1);
    let last = 5 * (count - 1);
    assert_eq!(slow.selection(), last..last + 4);
    slow.run(Command::FindPrevious);
    slow.run(Command::FindPrevious);
    slow.goes_on();
    assert_eq!(slow.selection(), last - 10..last - 6);
    slow.run(Command::FindNext);
    slow.goes_on();
    assert_eq!(slow.selection(), last - 5..last - 1);
    // What was found for a step that was given up is no answer to one from
    // another place.
    slow.workspace.leave_search();
    slow.run(Command::FindPrevious);
    place(&mut slow.workspace, last - 50);
    assert_eq!(
        (slow.goes_on(), slow.selection()),
        (1, last - 50..last - 50)
    );
    slow.run(Command::FindPrevious);
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(slow.selection(), last - 55..last - 51);
    place(&mut slow.workspace, last);
    // Nor is what was found in the text before a change.
    let at = last - 100;
    place(&mut slow.workspace, at);
    slow.run(Command::FindPrevious);
    place(&mut slow.workspace, 0);
    assert_eq!((slow.goes_on(), slow.selection()), (1, 0..0));
    select(&mut slow.workspace, at - 5..at - 4);
    slow.typed("v");
    place(&mut slow.workspace, at);
    slow.run(Command::FindPrevious);
    assert!(slow.goes_on() > 0);
    assert_eq!(slow.selection(), at - 10..at - 6);
    place(&mut slow.workspace, last);
    // After a change the window wakes up at the end of the pause, but not
    // while a search runs, whose end it is told.
    slow.typed(" ");
    assert!(slow.workspace.search_wait().is_some());
    slow.run(Command::FindPrevious);
    assert_eq!(slow.workspace.search_wait(), None);
    assert_eq!(slow.goes_on(), 1);
    assert_eq!(slow.selection(), last - 5..last - 1);
    assert!(slow.workspace.search_wait().is_some());
}
