//! What the user asks of the search, and the search for it beside the window.
//!
//! Each thing asked for, such as the next match, is a [`Wish`] of the bar. The
//! bar does its wishes one after the other, as soon as it knows the matches
//! that they need. In a small text that is at once. In a large one a [`Hunt`]
//! looks for them on threads of its own, and the window goes on; an event says
//! when it has ended. What is asked for meanwhile waits in its turn, and is
//! given up once the user moves the cursor, changes the text or types another
//! query.

use std::ops::Range;

use super::Search;
use super::bar::{Bar, Focus, List, Note, is_large};
use crate::folder_search::workers;
use crate::frame::Viewport;
use crate::regex::Replacement;
use crate::replacements::Replacements;
use crate::searching::{Effort, Sought};
use crate::ui::{Event, Platform};
use crate::view::TextView;
use crate::work::Work;

/// What the user asked for.
#[derive(Clone, Debug)]
pub(super) enum Wish {
    /// To select the first match at or after the origin, else the first of
    /// all, as the search as you type does.
    Origin,
    /// To go to the next match or, `forward` false, to the previous one; `key`
    /// is the label of the key that goes on at the end.
    Step { forward: bool, key: Option<String> },
    /// To replace the current match and go to the next one.
    Replace {
        replacement: Replacement,
        key: Option<String>,
    },
    /// To replace all matches.
    ReplaceAll { replacement: Replacement },
    /// To leave the current match out of Replace All, or take it in again.
    Exclude { key: Option<String> },
}

/// Where the user was when a wish came up: the cursor, the selection and the
/// version of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stand(usize, Option<Range<usize>>, u64);

impl Stand {
    pub(super) fn of(view: &TextView) -> Self {
        Self(view.cursor, view.selected(), view.text_version())
    }
}

/// What a wish needs to know, and the marks of the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Goal {
    /// The matches that are listed.
    List,
    /// The first match behind them that starts at or after `at`, an empty one
    /// right there only with `empty_here`.
    Next { at: usize, empty_here: bool },
    /// The last one behind them that starts before `at`.
    Last { at: usize },
    /// The new texts of all matches but those of `excluded`.
    All {
        replacement: Replacement,
        excluded: Vec<Range<usize>>,
    },
}

/// What a search found.
#[derive(Debug)]
pub(super) enum Catch {
    List(List),
    Match(Option<Range<usize>>),
    All(Replacements),
}

/// The end of a search that an event waits for, which was typed ahead.
#[derive(Clone, Copy, Debug)]
pub(in crate::workspace) struct Awaited {
    /// How many wishes the bar has done by then.
    done: usize,
    /// Which field the event is for.
    focus: Focus,
}

/// A search that has begun.
#[derive(Debug)]
pub(super) struct Hunt {
    goal: Goal,
    work: Work<Catch>,
}

impl Goal {
    /// Looks for it with `sought`, in a text of `version` whose listed matches
    /// end at `listed`.
    fn reached(&self, sought: &Sought, version: u64, listed: usize, effort: Effort<'_>) -> Catch {
        // An empty match where the last one ended is none.
        let is_new = |found: &Range<usize>| !found.is_empty() || found.start != listed;
        match self {
            Self::List => Catch::List(List::find(sought, version, effort)),
            Self::Next { at, empty_here } => {
                // From the start of its line on, so that no part of a match
                // counts that `at` lies in, such as the rest of a word.
                let text = &sought.text;
                let line = text.line_to_byte(text.byte_to_line(*at));
                let fits = |found: &Range<usize>| starts_at(found, *at, *empty_here);
                let fits = |found: &Range<usize>| fits(found) && is_new(found);
                Catch::Match(sought.next(line.max(listed), &fits, effort))
            }
            Self::Last { at } => Catch::Match(sought.last(listed, *at, &is_new, effort)),
            Self::All {
                replacement,
                excluded,
            } => Catch::All(sought.replaced(replacement, excluded, effort)),
        }
    }
}

/// Whether `found` starts at or after `at`, an empty match right there only
/// with `empty_here`.
fn starts_at(found: &Range<usize>, at: usize, empty_here: bool) -> bool {
    found.start >= at && (empty_here || !found.is_empty() || found.start > at)
}

impl Bar {
    /// Notes what the user asks for; [`Self::pursue`] does it.
    pub(super) fn wish(&mut self, wish: Wish, view: &TextView) {
        // Another query is searched from the origin; what was asked for with
        // the one before is over.
        if matches!(wish, Wish::Origin) {
            self.wishes.clear();
            self.note = None;
        }
        if self.wishes.is_empty() {
            self.stand = Some(Stand::of(view));
        }
        self.wishes.push(wish);
    }

    /// Whether something that the user asked for is still to be done.
    pub(super) const fn has_wishes(&self) -> bool {
        !self.wishes.is_empty()
    }

    /// Whether a search beside the window looks for what the user asked for,
    /// and `event` would come before its end. The next character of a query
    /// can: with it the search begins anew, from where it began before.
    pub(super) fn holds_up(&self, event: &Event) -> bool {
        let types_on = self.focus == Focus::Query && matches!(event, Event::Text(_));
        let is_origin = |wish: &Wish| matches!(wish, Wish::Origin);
        let is_replaced = types_on && self.wishes.iter().all(is_origin);
        self.hunt.is_some() && self.has_wishes() && !is_replaced
    }

    /// What an event waits for that it holds up.
    pub(super) const fn awaited(&self) -> Awaited {
        Awaited {
            done: self.done + self.wishes.len(),
            focus: self.focus,
        }
    }

    /// Whether it has found what is `awaited`. It has not when the user gave
    /// that up; otherwise the field of then has the keys again.
    pub(super) const fn has_found(&mut self, awaited: Awaited) -> bool {
        let has_found = self.done >= awaited.done;
        if has_found {
            self.focus = awaited.focus;
        }
        has_found
    }

    /// Gives up what would change the text, because that is locked by now.
    pub(super) fn change_nothing(&mut self) {
        self.wishes
            .retain(|wish| !matches!(wish, Wish::Replace { .. } | Wish::ReplaceAll { .. }));
    }

    /// Does what the user asked for, as far as the matches for it are known,
    /// and looks for those that are not. Returns whether the bar or the text
    /// changed.
    pub(super) fn pursue(
        &mut self,
        view: &mut TextView,
        search: &Search,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let mut changed = self.has_faded();
        loop {
            self.refresh(view, search);
            changed |= self.take_in();
            if self.stand.as_ref() != Some(&Stand::of(view)) {
                self.wishes.clear();
            }
            let goal = if self.wishes.is_empty() {
                if !self.wants_list() {
                    return changed;
                }
                Goal::List
            } else {
                let wish = self.wishes.remove(0);
                match self.fulfil(&wish, view, search, viewport) {
                    Ok(did) => {
                        changed |= did;
                        self.done += 1;
                        self.answer = None;
                        self.stand = Some(Stand::of(view));
                        continue;
                    }
                    Err(goal) => {
                        self.wishes.insert(0, wish);
                        goal
                    }
                }
            };
            if !self.seek(goal, view, platform) {
                return changed;
            }
        }
    }

    /// Looks for `goal`, if that did not begin yet. Returns whether it is
    /// found.
    fn seek(&mut self, goal: Goal, view: &TextView, platform: &mut dyn Platform) -> bool {
        if self.hunt.as_ref().is_none_or(|hunt| hunt.goal != goal) {
            let Some(sought) = self.sought(view) else {
                return false;
            };
            if goal == Goal::List {
                self.due = None;
            }
            let last = self.list.as_ref().and_then(|list| list.matches.last());
            let listed = last.map_or(sought.range.start, |last| last.end);
            let version = view.text_version();
            let work = if is_large(view, self.pattern.options()) {
                let goal = goal.clone();
                let (work, task) = Work::prepared(0, move |progress| {
                    let effort = Effort {
                        threads: workers(),
                        stop: progress.stop(),
                    };
                    goal.reached(&sought, version, listed, effort)
                });
                platform.run_in_background(Box::new(move || {
                    task();
                    Some(Event::Tick)
                }));
                work
            } else {
                Work::done(goal.reached(&sought, version, listed, Effort::here()))
            };
            self.hunt = Some(Hunt { goal, work });
        }
        let has_ended = |hunt: &Hunt| hunt.work.has_ended();
        self.hunt.as_ref().is_some_and(has_ended)
    }

    /// Takes in what the search found, if it has ended. Returns whether that
    /// shows.
    fn take_in(&mut self) -> bool {
        let Some(Hunt { goal, work }) = self.hunt.take() else {
            return false;
        };
        match work.end() {
            Ok(Catch::List(list)) => {
                self.found(list);
                true
            }
            Ok(catch) => {
                self.answer = Some((goal, catch));
                false
            }
            Err(work) => {
                self.hunt = Some(Hunt { goal, work });
                false
            }
        }
    }

    /// Does `wish`. Returns whether the bar or the text changed.
    ///
    /// # Errors
    ///
    /// What has to be known first.
    fn fulfil(
        &mut self,
        wish: &Wish,
        view: &mut TextView,
        search: &Search,
        viewport: &Viewport,
    ) -> Result<bool, Goal> {
        match wish {
            Wish::Origin => self.search_from_origin(view, viewport),
            Wish::Step { forward, key } => self.step(*forward, key.as_ref(), view, viewport),
            Wish::Replace { replacement, key } => {
                self.replace_current(replacement, key.as_ref(), view, search, viewport)
            }
            Wish::ReplaceAll { replacement } => self.replace_all(replacement, view, search),
            Wish::Exclude { key } => self.toggle_excluded(key.as_ref(), view, viewport),
        }
    }

    /// The match that the last search found for `goal`.
    fn answer_to(&self, goal: Goal) -> Result<Option<Range<usize>>, Goal> {
        match &self.answer {
            Some((asked, Catch::Match(found))) if *asked == goal => Ok(found.clone()),
            _ => Err(goal),
        }
    }

    /// The new texts that the last search made for `goal`.
    pub(super) fn all_for(&mut self, goal: Goal) -> Result<Replacements, Goal> {
        match self.answer.take() {
            Some((asked, Catch::All(all))) if asked == goal => Ok(all),
            _ => Err(goal),
        }
    }

    /// Selects the first match at or after the origin, else the first of all;
    /// without a match the cursor goes back to the origin.
    fn search_from_origin(
        &mut self,
        view: &mut TextView,
        viewport: &Viewport,
    ) -> Result<bool, Goal> {
        let origin = self.origin(view);
        let exact = self.list.as_ref().filter(|list| !list.is_moved);
        let first = exact.ok_or(Goal::List)?.matches.first().cloned();
        match self.match_from(view, origin, true)?.or(first) {
            Some(found) => self.go_to(found, view, viewport),
            None => view.place_cursor(origin, viewport),
        }
        Ok(true)
    }

    /// Selects `found`, the match that the search goes to.
    pub(super) fn go_to(&mut self, found: Range<usize>, view: &mut TextView, viewport: &Viewport) {
        view.show_match(found.clone(), viewport);
        self.target = Some((found, view.text_version()));
    }

    /// Goes to the next or, `forward` false, the previous match from the
    /// primary selection. Where none lies further on, the first press only
    /// notes the end, with `key` as the key that goes on, and the next one
    /// starts from the other end.
    fn step(
        &mut self,
        forward: bool,
        key: Option<&String>,
        view: &mut TextView,
        viewport: &Viewport,
    ) -> Result<bool, Goal> {
        let wrap =
            matches!(&self.note, Some(Note::End { forward: noted, .. }) if *noted == forward);
        let target = self.neighbour(forward, wrap, view)?;
        let list = self.list.as_ref().ok_or(Goal::List)?;
        // Within the pause of a large text the matches only moved along with
        // what was typed; the one to go to must be a match now.
        let is_none = |found: &Range<usize>| !self.is_match(view, found);
        if list.is_moved && target.as_ref().is_none_or(is_none) {
            return Err(Goal::List);
        }
        if list.is_empty() {
            return Ok(false);
        }
        let Some(target) = target else {
            let key = key.cloned();
            self.note = Some(Note::End { forward, key });
            return Ok(true);
        };
        self.note = None;
        self.origin = (target.start, view.text_version());
        self.go_to(target, view, viewport);
        Ok(true)
    }

    /// The match after the primary selection or, `forward` false, the one
    /// before it; with `wrap` the one at the other end when there is none.
    fn neighbour(
        &self,
        forward: bool,
        wrap: bool,
        view: &TextView,
    ) -> Result<Option<Range<usize>>, Goal> {
        let selected = view.selected();
        let selection = selected.clone().unwrap_or(view.cursor..view.cursor);
        let found = if forward {
            self.match_from(view, selection.end, selected.is_some())?
        } else {
            self.match_before(selection.start)?
        };
        if found.is_some() || !wrap {
            return Ok(found);
        }
        if forward {
            let list = self.list.as_ref();
            Ok(list.and_then(|list| list.matches.first().cloned()))
        } else {
            self.match_before(usize::MAX)
        }
    }

    /// The first match that starts at or after `at`, an empty one right there
    /// only with `empty_here`. The matches listed answer it where they reach.
    fn match_from(
        &self,
        view: &TextView,
        at: usize,
        empty_here: bool,
    ) -> Result<Option<Range<usize>>, Goal> {
        let list = self.list.as_ref().ok_or(Goal::List)?;
        let matches = &list.matches;
        let index = matches.partition_point(|found| !starts_at(found, at, empty_here));
        if index < matches.len() || !list.more || at > self.range(view).end {
            return Ok(matches.get(index).cloned());
        }
        self.answer_to(Goal::Next { at, empty_here })
    }

    /// The last match that starts before `at`. The matches listed answer it
    /// where they reach.
    fn match_before(&self, at: usize) -> Result<Option<Range<usize>>, Goal> {
        let list = self.list.as_ref().ok_or(Goal::List)?;
        let matches = &list.matches;
        let index = matches.partition_point(|found| found.start < at);
        if index < matches.len() || !list.more {
            return Ok(index.checked_sub(1).map(|index| matches[index].clone()));
        }
        let beyond = self.answer_to(Goal::Last { at })?;
        Ok(beyond.or_else(|| matches.last().cloned()))
    }
}

#[cfg(test)]
#[path = "hunt_tests.rs"]
mod tests;
