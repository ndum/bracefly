//! Replace in the file, after IntelliJ: Replace puts the replacement into the
//! place of the current match and goes to the next one, Replace All replaces
//! every match of the text or of the scope of In Selection as one step of undo,
//! and Exclude leaves the current match out of Replace All. With Regex on, the
//! replacement knows groups, escapes and changes of case ([`Replacement`]);
//! Preserve Case gives it the case of what it replaces.

use std::ops::Range;

use super::Search;
use super::bar::{Bar, Note, holds, in_order};
use super::hunt::{Goal, Wish};
use crate::frame::Viewport;
use crate::regex::{Haystack, Replacement, ReplacementError};
use crate::replacements::Replacements;
use crate::ui::{Command, Platform};
use crate::view::TextView;
use crate::workspace::{Keys, Workspace};

/// The replacings that Undo in a field of the bar takes back, as long as
/// nothing else happened: the field keeps the keys after Replace, and what
/// the user did last was to replace.
#[derive(Clone, Copy, Debug)]
pub(super) struct Taken {
    /// The steps of undo made, and those taken back since.
    done: usize,
    undone: usize,
    /// The version of the text after the last of them.
    version: u64,
    /// The edits that the fields had by then.
    edits: u64,
}

impl Taken {
    /// Whether nothing happened since to the text of `view`, but for what a
    /// save tidied in it, and to the fields of `search`.
    fn is_last(&self, view: &TextView, search: &Search) -> bool {
        view.is_as_of(self.version) && self.edits == search.edits
    }
}

impl Bar {
    /// The replacement for the matches of the query in `view`, or why its
    /// text is not valid.
    pub(super) fn replacement(
        &self,
        view: &TextView,
        search: &Search,
    ) -> Result<Replacement, ReplacementError> {
        let text = search.replacement.text();
        let replacement = match &self.pattern.regex {
            Some(regex) if search.options.regex => Replacement::parse(&text, regex, view.ending())?,
            _ => Replacement::literal(&text, view.ending()),
        };
        Ok(replacement.preserving_case(search.preserve_case))
    }

    /// Puts the new texts of `all` into the text of `view`, moves the bar's
    /// own places along exactly, remembers them for undo and redo, and notes
    /// the step for Undo in a field.
    fn replace(&mut self, all: &Replacements, view: &mut TextView, search: &Search) {
        // A save in between can have tidied the text.
        let taken = self.taken.filter(|taken| taken.is_last(view, search));
        self.follow(view);
        self.remember(view);
        view.replace_ranges(all);
        let version = view.text_version();
        self.scope = self
            .scope
            .take()
            .map(|(range, _)| (range.start..all.moved(range.end), version));
        let (excluded, since) = &mut self.excluded;
        for range in &mut *excluded {
            *range = all.moved_range(range);
        }
        in_order(excluded);
        *since = version;
        self.origin = (all.moved(self.origin.0), version);
        self.remember(view);
        self.taken = Some(Taken {
            done: taken.map_or(0, |taken| taken.done) + 1,
            undone: 0,
            version,
            edits: search.edits,
        });
    }

    /// Replace (Alt+P, Enter in the field of the replacement): puts
    /// `replacement` into the place of the current match, unless that is
    /// excluded, and goes to the next one; without a current match it only
    /// goes to the next one.
    pub(super) fn replace_current(
        &mut self,
        replacement: &Replacement,
        key: Option<&String>,
        view: &mut TextView,
        search: &Search,
        viewport: &Viewport,
    ) -> Result<bool, Goal> {
        let list = self.list.as_ref().ok_or(Goal::List)?;
        let current = self.current_match(view);
        // In a large text the list may only have moved along with what was
        // typed a moment ago; what is replaced must be a match now.
        let is_none = |found: &Range<usize>| !self.is_match(view, found);
        if list.is_moved && current.as_ref().is_some_and(is_none) {
            return Err(Goal::List);
        }
        let current = current.filter(|found| holds(&self.excluded.0, found).is_none());
        self.go_on(key);
        let (Some(found), Some(regex)) = (current, self.pattern.regex.clone()) else {
            return Ok(false);
        };
        let mut all = Replacements::default();
        let haystack = Haystack::around(&view.text, found.clone(), &[]);
        all.push(found.clone(), |out| {
            replacement.write(&regex, &mut regex.cache(), &haystack, &found, out);
        });
        // The match is gone from the list; in a large text the others move
        // along until the pause is over.
        if let Some(list) = &mut self.list
            && let Some(index) = holds(&list.matches, &found)
        {
            list.matches.remove(index);
        }
        self.replace(&all, view, search);
        // The next match is searched after the new text, not in it.
        view.place_cursor(all.moved(found.end), viewport);
        self.passed = Some((view.cursor, view.text_version()));
        self.note = None;
        Ok(true)
    }

    /// Replace All (Alt+A): puts `replacement` into the place of every match
    /// but the excluded ones as one step of undo and notes how many.
    pub(super) fn replace_all(
        &mut self,
        replacement: &Replacement,
        view: &mut TextView,
        search: &Search,
    ) -> Result<bool, Goal> {
        if self.pattern.regex.is_none() {
            return Ok(false);
        }
        let all = self.all_for(Goal::All {
            replacement: replacement.clone(),
            excluded: self.excluded.0.clone(),
        })?;
        if all.is_empty() {
            return Ok(false);
        }
        self.replace(&all, view, search);
        self.begin_anew(view);
        self.note = Some(Note::Replaced(all.len()));
        Ok(true)
    }

    /// Exclude (Alt+L): leaves the current match out of Replace All, or
    /// takes it in again, and goes to the next match.
    pub(super) fn toggle_excluded(
        &mut self,
        key: Option<&String>,
        view: &mut TextView,
        viewport: &Viewport,
    ) -> Result<bool, Goal> {
        self.list.as_ref().ok_or(Goal::List)?;
        let Some(found) = self.current_match(view) else {
            return Ok(false);
        };
        let excluded = &mut self.excluded.0;
        match holds(excluded, &found) {
            Some(index) => {
                excluded.remove(index);
            }
            None => {
                let index = excluded
                    .partition_point(|other| (other.start, other.end) < (found.start, found.end));
                excluded.insert(index, found.clone());
            }
        }
        // The remembered places know other exclusions.
        self.remembered.clear();
        // On from the match, also when only the cursor stood in it.
        view.show_match(found, viewport);
        self.go_on(key);
        Ok(true)
    }

    /// The next thing that the bar does is to go to the next match.
    fn go_on(&mut self, key: Option<&String>) {
        let step = Wish::Step {
            forward: true,
            key: key.cloned(),
        };
        self.wishes.insert(0, step);
    }

    /// Whether the current match is excluded.
    pub(super) fn current_is_excluded(&self, view: &TextView) -> bool {
        !self.excluded.0.is_empty()
            && self
                .current_match(view)
                .is_some_and(|found| holds(&self.excluded.0, &found).is_some())
    }
}

impl Workspace {
    /// The key of Replace (Ctrl+R, ⌘ R): opens the row of Replace, or, while
    /// it is open and one of the bar's fields has the keys, switches In
    /// Selection, as in IntelliJ.
    pub(super) fn replace_key(&mut self, viewport: &Viewport) -> bool {
        let in_row = self.keys == Keys::Text
            && self
                .tabs
                .active()
                .and_then(|tab| tab.bar.as_ref())
                .is_some_and(|bar| bar.replacing && bar.has_keys());
        if in_row {
            self.toggle_option(Command::ToggleInSelection, viewport)
        } else {
            self.open_search(true, viewport)
        }
    }

    /// Replace, Replace All or Exclude, from a key or a button.
    pub(super) fn replace_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &dyn Platform,
    ) -> bool {
        if command != Command::ExcludeMatch && self.refuses_changes() {
            return true;
        }
        // What is typed after this is a step of undo of its own.
        self.search.input.seal();
        self.search.replacement.seal();
        self.remember_search(command != Command::ExcludeMatch);
        let key = self.key_label(platform, Command::FindNext);
        self.with_bar(viewport, |bar, view, search, _| {
            bar.refresh(view, search);
            // What is typed in the field from now on is not meant.
            let replacement = bar.replacement(view, search);
            let wish = match (command, replacement) {
                (Command::ExcludeMatch, _) => Wish::Exclude { key },
                (_, Err(_)) => return false,
                (Command::ReplaceAll, Ok(replacement)) => Wish::ReplaceAll { replacement },
                (_, Ok(replacement)) => Wish::Replace { replacement, key },
            };
            bar.wish(wish, view);
            false
        })
        .unwrap_or(false)
    }

    /// Switches Preserve Case (Alt+E, ⌃ ⌥ E in the row of Replace).
    pub(super) const fn toggle_preserve_case(&mut self) -> bool {
        self.search.preserve_case = !self.search.preserve_case;
        true
    }

    /// Undo or Redo while a field of the bar has the keys: right after a
    /// replacing it takes that back in the text, or brings it back, unless the
    /// text is locked meanwhile. Returns whether it was meant for the text.
    pub(super) fn undo_replacing(&mut self, undo: bool, viewport: &Viewport) -> bool {
        let tab = self.tabs.active();
        let is_locked = tab.is_some_and(|tab| tab.doc().locked().is_some());
        let is_meant = self.with_bar(viewport, |bar, view, search, text_viewport| {
            let Some(mut taken) = bar.taken else {
                return false;
            };
            let is_last = taken.is_last(view, search);
            let (from, to) = if undo {
                (&mut taken.done, &mut taken.undone)
            } else {
                (&mut taken.undone, &mut taken.done)
            };
            if !is_last || *from == 0 {
                return false;
            }
            if is_locked {
                return true;
            }
            *from -= 1;
            *to += 1;
            view.undo_redo(undo, text_viewport);
            taken.version = view.text_version();
            bar.taken = Some(taken);
            bar.note = None;
            // Nobody types, so that nothing has to pause.
            bar.begin_anew(view);
            true
        });
        let is_meant = is_meant.unwrap_or(false);
        if is_meant && is_locked {
            self.refuses_changes();
        }
        is_meant
    }
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
