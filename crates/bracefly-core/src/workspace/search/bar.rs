//! What a tab keeps of its search while the bar is open: the query as a
//! pattern, the matches listed for it, where the search starts, the scope of
//! In Selection and the excluded matches, and how all that moves along with
//! the changes of the text.
//!
//! The matches of a text of up to a megabyte are found at once, those of an
//! expression only in a much smaller one. In a larger text they are found
//! beside the window ([`super::hunt`]): until they are
//! there, the old ones move along with what is typed in the text, and those
//! of the query before still show for a moment. Only then does the counter say
//! that the search goes on.

use std::mem::{Discriminant, discriminant};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::hunt::{Catch, Goal, Hunt, Stand, Wish};
use super::replace::Taken;
use super::{Options, Search, compile};
use crate::history::State;
use crate::regex::{self, Regex};
use crate::rope::Rope;
use crate::searching::{Effort, Sought, counts, match_right_at};
use crate::view::{Marks, TextView};

/// The most matches the bar marks and counts; beyond them it marks none and
/// counts "10000+".
pub(super) const LIMIT: usize = 10_000;
/// The most steps in which the matches of a large text move along with its
/// changes, one for each match and change: about a millisecond. After more of
/// them, as after a Replace All that was undone, they are looked for anew.
const MOVES: usize = 1 << 19;
/// The size from which a text's matches are looked for beside the window, and
/// after its changes only once the typing pauses: a search of a megabyte takes
/// at most about 2.5 ms.
pub(super) const LARGE_TEXT: usize = 1 << 20;
/// The same for an expression. Each of its matches can be looked for up to the
/// end of the text, so all of them together can take time with the square of
/// its size, such as those of `\{[^}]*\}|\{` in a text of open braces: about
/// 15 ms in one of this size.
pub(super) const LARGE_FOR_EXPRESSION: usize = 1 << 13;
/// The pause in the typing after which the matches of a large text are
/// found again. No test takes as long as its own.
pub(super) const PAUSE: Duration = if cfg!(test) {
    Duration::from_secs(1000)
} else {
    Duration::from_millis(100)
};
/// How long the matches of the query before still show, or nothing, while
/// those of the new one are looked for. In most texts they are there by then,
/// and marks that go and come back with every key are a flicker.
pub(super) const FADING: Duration = if cfg!(test) {
    Duration::from_secs(2000)
} else {
    Duration::from_millis(100)
};

/// Who has the keys while the bar is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::workspace) enum Focus {
    /// The text.
    #[default]
    Text,
    /// The field of the query.
    Query,
    /// The field of the replacement.
    Replacement,
}

/// The search bar of a tab while it is open.
#[derive(Debug, Default)]
pub(in crate::workspace) struct Bar {
    pub(super) focus: Focus,
    /// Whether the row of Replace is open.
    pub(in crate::workspace) replacing: bool,
    /// Where the search as you type starts, at a version of the text.
    pub(super) origin: (usize, u64),
    /// The scope of In Selection at a version of the text; the option is on
    /// while there is a scope.
    pub(super) scope: Option<(Range<usize>, u64)>,
    /// What the bar searches for.
    pub(super) pattern: Pattern,
    /// The version of the text that the bar has followed so far.
    version: Option<u64>,
    /// The matches; `None` while they are not known.
    pub(super) list: Option<List>,
    /// What shows at first while the matches are not known.
    pub(super) fading: Option<Fading>,
    /// When the matches of a large text are to be found again after a change.
    pub(super) due: Option<Instant>,
    /// The search that runs beside the window.
    pub(super) hunt: Option<Hunt>,
    /// What the last one found that a wish needs.
    pub(super) answer: Option<(Goal, Catch)>,
    /// What the user asked for and the bar still has to do, in their order.
    pub(super) wishes: Vec<Wish>,
    /// How many wishes it has done.
    pub(super) done: usize,
    /// Where the user was then.
    pub(super) stand: Option<Stand>,
    /// What the bar says after its buttons.
    pub(super) note: Option<Note>,
    /// The matches that Replace All leaves out, in the order of the text at a
    /// version of it.
    pub(super) excluded: (Vec<Range<usize>>, u64),
    /// The replacings that Undo in a field takes back.
    pub(super) taken: Option<Taken>,
    /// The match that the search went to last, at a version of the text.
    pub(super) target: Option<(Range<usize>, u64)>,
    /// Where the cursor stands behind the text that Replace put in last, at
    /// a version of the text: an empty match there is not the next one.
    pub(super) passed: Option<(usize, u64)>,
    /// Where the places of the bar were in the texts before and after its
    /// replacings, so that undo and redo bring them back as they were.
    pub(super) remembered: Vec<((u64, State), Places)>,
}

/// The field of a bar that has the keys, and which note it shows.
pub(in crate::workspace) type Look = (Focus, Option<Discriminant<Note>>);

/// The places of a bar in a text: the scope of In Selection, the excluded
/// matches and the start of the search as you type.
#[derive(Clone, Debug)]
pub(super) struct Places {
    scope: Option<Range<usize>>,
    excluded: Vec<Range<usize>>,
    origin: usize,
}

/// How many texts a bar remembers its places in.
const REMEMBERED: usize = 200;

/// The query as the search takes it.
#[derive(Debug, Default)]
pub(super) struct Pattern {
    query: String,
    options: Options,
    /// `None` for an empty query or one with an error.
    pub(super) regex: Option<Arc<Regex>>,
    /// Why the query is not a valid pattern.
    pub(super) error: Option<regex::Error>,
}

impl Pattern {
    fn of(search: &Search) -> Self {
        let (query, options) = search.query();
        let compiled = (!query.is_empty()).then(|| compile(&query, options));
        let (regex, error) = match compiled {
            None => (None, None),
            Some(Ok(regex)) => (Some(Arc::new(regex)), None),
            Some(Err(error)) => (None, Some(error)),
        };
        Self {
            query,
            options,
            regex,
            error,
        }
    }

    /// How the query is read.
    pub(super) const fn options(&self) -> Options {
        self.options
    }

    fn is_that_of(&self, search: &Search) -> bool {
        self.options == search.options && self.query == search.input.text()
    }
}

/// The matches of a pattern in a text, or in the scope of In Selection.
#[derive(Debug, Default)]
pub(super) struct List {
    /// The version of the text that they lie in.
    version: u64,
    /// The first [`LIMIT`] matches, in the order of the text.
    pub(super) matches: Vec<Range<usize>>,
    /// Whether there are more than those.
    pub(super) more: bool,
    /// Whether the text changed since they were found, and they only moved
    /// along with it.
    pub(super) is_moved: bool,
}

impl List {
    /// The matches of `sought`, whose text has `version`.
    pub(super) fn find(sought: &Sought, version: u64, effort: Effort<'_>) -> Self {
        let (matches, more) = sought.first(LIMIT, effort);
        Self {
            version,
            matches,
            more,
            is_moved: false,
        }
    }

    /// Whether there is no match at all.
    pub(super) const fn is_empty(&self) -> bool {
        self.matches.is_empty() && !self.more
    }

    /// The matches moved along with the changes of `view`'s text; `None` when
    /// there are too many of them or the record no longer has them all.
    fn following(self, view: &TextView) -> Option<Self> {
        let changes = view.text_version().checked_sub(self.version)?;
        let changes = usize::try_from(changes).ok()?;
        if self.matches.len().checked_mul(changes)? > MOVES {
            return None;
        }
        let mut matches = Vec::with_capacity(self.matches.len());
        for found in &self.matches {
            let now = view.range_since(found, self.version)?;
            if found.is_empty() || !now.is_empty() {
                matches.push(now);
            }
        }
        Some(Self {
            version: view.text_version(),
            matches,
            more: self.more,
            is_moved: true,
        })
    }
}

/// What shows for a moment while the matches are looked for.
#[derive(Debug)]
pub(super) struct Fading {
    /// The matches of the query before with the current one, where the text
    /// is still theirs.
    before: Option<(List, Option<Range<usize>>)>,
    pub(super) until: Instant,
}

/// What the bar says after its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Note {
    /// No match lies further on; the next press in the same direction starts
    /// from the other end. `key` is the label of the key that does it.
    End { forward: bool, key: Option<String> },
    /// In Selection was asked for without a selection.
    NoSelection,
    /// Replace All replaced this many matches.
    Replaced(usize),
}

/// Whether the matches in the text of `view` are looked for beside the window,
/// with `options`.
pub(super) fn is_large(view: &TextView, options: Options) -> bool {
    let limit = if options.regex {
        LARGE_FOR_EXPRESSION
    } else {
        LARGE_TEXT
    };
    view.text.len_bytes() >= limit
}

/// `at`, or the character boundary of `text` before it.
fn boundary(text: &Rope, at: usize) -> usize {
    text.floor_char_boundary(at.min(text.len_bytes()))
}

impl Bar {
    /// Whether one of its fields has the keys, when the text does not.
    pub(in crate::workspace) fn has_keys(&self) -> bool {
        self.focus != Focus::Text
    }

    /// Whether the search stays in what was selected.
    pub(in crate::workspace) const fn has_scope(&self) -> bool {
        self.scope.is_some()
    }

    /// What shows of the bar besides the search itself.
    pub(in crate::workspace) fn look(&self) -> Look {
        (self.focus, self.note.as_ref().map(discriminant))
    }

    /// What Find Next goes on with once the bar has closed: the matches in the
    /// whole of a large text. Those of a small one are found at once.
    pub(super) fn closed(mut self, view: &TextView) -> Option<Self> {
        let list = self.list.take().filter(|_| self.scope.is_none());
        (is_large(view, self.pattern.options) && list.is_some()).then(|| Self {
            pattern: self.pattern,
            version: self.version,
            list,
            due: self.due,
            ..Self::default()
        })
    }

    /// Starts the search as you type at the primary selection of `view`.
    pub(super) fn set_origin(&mut self, view: &TextView) {
        let at = view.selected().map_or(view.cursor, |range| range.start);
        self.origin = (at, view.text_version());
    }

    /// Where the search as you type starts, in the text as it is now.
    pub(super) fn origin(&self, view: &TextView) -> usize {
        let at = view
            .position_since(self.origin.0, self.origin.1)
            .unwrap_or(0);
        boundary(&view.text, at)
    }

    /// Makes `scope` that of In Selection, or ends it with `None`.
    pub(super) fn set_scope(&mut self, scope: Option<Range<usize>>, view: &TextView) {
        self.scope = scope.map(|range| (range, view.text_version()));
        // The remembered places know another scope.
        self.remembered.clear();
        self.forget(view);
    }

    /// Moves the scope of In Selection, the excluded matches and the origin
    /// along with the changes of the text since they were noted. In a text
    /// that one of the bar's replacings began with or left, as after an
    /// undo, they are where they were then. The scope ends, and an excluded
    /// match is one again, when the record of changes no longer reaches back
    /// to them.
    pub(super) fn follow(&mut self, view: &TextView) {
        let version = view.text_version();
        if self.excluded.1 == version && self.origin.1 == version {
            return;
        }
        let state = view.state_of_text();
        let known = self.remembered.iter().rev().find(|(of, _)| *of == state);
        if let Some((_, places)) = known {
            self.scope = places.scope.clone().map(|range| (range, version));
            self.excluded = (places.excluded.clone(), version);
            self.origin = (places.origin, version);
            return;
        }
        self.origin = (self.origin(view), version);
        self.scope = self.scope.take().and_then(|(range, since)| {
            let start = view.position_since(range.start, since)?;
            let end = view.position_since(range.end, since)?;
            let start = boundary(&view.text, start);
            Some((start..boundary(&view.text, end).max(start), version))
        });
        let (excluded, since) = &mut self.excluded;
        // One whose text is gone is no match any more.
        *excluded = excluded
            .iter()
            .filter_map(|range| {
                view.range_since(range, *since)
                    .filter(|now| range.is_empty() || !now.is_empty())
            })
            .collect();
        in_order(excluded);
        *since = version;
    }

    /// Remembers the places of the bar in the text of `view` as it is now.
    pub(super) fn remember(&mut self, view: &TextView) {
        if self.remembered.len() >= REMEMBERED {
            self.remembered.drain(..REMEMBERED / 2);
        }
        let places = Places {
            scope: self.scope.as_ref().map(|(range, _)| range.clone()),
            excluded: self.excluded.0.clone(),
            origin: self.origin(view),
        };
        self.remembered.push((view.state_of_text(), places));
    }

    /// The part of the text that the search looks at: the scope of In
    /// Selection or the whole text.
    pub(super) fn range(&self, view: &TextView) -> Range<usize> {
        self.scope
            .as_ref()
            .map_or(0..view.text.len_bytes(), |(range, _)| range.clone())
    }

    /// What a search for the matches looks for; `None` without a valid query.
    pub(super) fn sought(&self, view: &TextView) -> Option<Sought> {
        let regex = self.pattern.regex.as_ref()?;
        Some(Sought {
            regex: Arc::clone(regex),
            text: view.text.clone(),
            range: self.range(view),
        })
    }

    /// Brings the bar up to the text of `view` and the query of `search`. The
    /// matches of a small text are found at once. Those of a large one move
    /// along with its changes until [`Self::pursue`] has found them again.
    pub(super) fn refresh(&mut self, view: &TextView, search: &Search) {
        self.follow(view);
        let is_large = is_large(view, search.options);
        let version = view.text_version();
        if self.version != Some(version) {
            let was_open = self.version.replace(version).is_some();
            self.hunt = None;
            self.answer = None;
            let old = self.list.take().filter(|_| is_large);
            let was_known = old.is_some();
            self.list = old.and_then(|list| list.following(view));
            if self.list.is_none() && (was_known || !was_open) {
                self.fade(None);
            }
            // Each change starts the pause anew. It is over at once in a bar
            // that opens, to which its query is a new one.
            self.due = is_large.then(|| Instant::now() + PAUSE);
        }
        if !self.pattern.is_that_of(search) {
            self.forget(view);
            self.pattern = Pattern::of(search);
        }
        if self.pattern.regex.is_some() && (self.list.is_some() || is_large) {
            return;
        }
        let sought = self.sought(view);
        let list = sought.map(|sought| List::find(&sought, version, Effort::here()));
        self.found(list.unwrap_or_default());
    }

    /// Takes in the matches that a search found.
    pub(super) fn found(&mut self, list: List) {
        self.list = Some(list);
        self.fading = None;
        self.due = None;
        self.target = None;
    }

    /// The matches are not known from now on; those `before` still show for a
    /// moment.
    fn fade(&mut self, before: Option<(List, Option<Range<usize>>)>) {
        let until = Instant::now() + FADING;
        self.fading = Some(Fading { before, until });
    }

    /// Gives up the matches, because something else is looked for from now on.
    pub(super) fn forget(&mut self, view: &TextView) {
        let current = self.current_match(view);
        if let Some(list) = self.list.take() {
            // The empty list of a bar without a query is of no text and does
            // not show.
            self.fade(Some((list, current)));
        }
        self.hunt = None;
        self.answer = None;
        self.due = None;
        self.target = None;
    }

    /// Whether the moment for what showed before is over by now, and was not
    /// the last time.
    pub(super) fn has_faded(&mut self) -> bool {
        let is_over = |fading: &mut Fading| fading.until <= Instant::now();
        self.fading.take_if(is_over).is_some()
    }

    /// How long until the bar has something to do without an event. The end of
    /// a search beside the window is one.
    pub(super) fn wait(&self) -> Option<Duration> {
        let due = self.due.filter(|_| self.hunt.is_none());
        let fading = self.fading.as_ref().map(|fading| fading.until);
        let until = [due, fading].into_iter().flatten().min()?;
        Some(until.saturating_duration_since(Instant::now()))
    }

    /// Find Next goes on without the bar. The matches that were found before
    /// count as long as `view` has the text they were found in.
    pub(super) fn go_on_in(&mut self, view: &TextView) {
        if self.version != Some(view.text_version()) || !self.has_exact_list() {
            self.begin_anew(view);
        }
    }

    /// Whether the matches listed are those of the text as it is now.
    pub(super) fn has_exact_list(&self) -> bool {
        self.list.as_ref().is_some_and(|list| !list.is_moved)
    }

    /// The matches are looked for anew, and that at once: the text changed
    /// all over, or before anybody asked for them.
    pub(super) fn begin_anew(&mut self, view: &TextView) {
        self.version = Some(view.text_version());
        self.list = None;
        self.fade(None);
        self.due = None;
        self.hunt = None;
        self.answer = None;
    }

    /// Whether the matches are to be looked for now: they are not known, or
    /// the text changed and the typing has paused since.
    pub(super) fn wants_list(&self) -> bool {
        !self.has_exact_list() && self.due.is_none_or(|due| due <= Instant::now())
    }

    /// The match that the search went to last, while `view` still shows it
    /// as its selection or, an empty one, at its cursor.
    fn target_in(&self, view: &TextView) -> Option<&Range<usize>> {
        let (target, version) = self.target.as_ref()?;
        let selection = view.selected().unwrap_or(view.cursor..view.cursor);
        (*version == view.text_version() && view.settled(target.clone()) == selection)
            .then_some(target)
    }

    /// The current match: the one that the search went to or the primary
    /// selection of `view` holds, or without a selection the one that the
    /// cursor is in, as in IntelliJ. Beyond the matches listed, and while they
    /// are not known, a selection tells it.
    pub(super) fn current_match(&self, view: &TextView) -> Option<Range<usize>> {
        if let Some(target) = self.target_in(view) {
            return Some(target.clone());
        }
        if let Some(list) = &self.list {
            let listed = self.listed_match(list, view);
            if listed.is_some() || !list.more {
                return listed;
            }
        }
        let selection = view.selected()?;
        // The selection of a match that starts inside a CRLF starts a byte
        // earlier.
        let second = Some(selection.start + 1).filter(|&at| view.text.is_inside_crlf(at));
        [Some(selection.start), second]
            .into_iter()
            .flatten()
            .find_map(|start| {
                self.match_right_at(view, &(start..selection.end))
                    .filter(|found| view.settled(found.clone()) == selection)
            })
    }

    /// The current match among those of `list`, where the selection or the
    /// cursor tells it.
    fn listed_match(&self, list: &List, view: &TextView) -> Option<Range<usize>> {
        let matches = &list.matches;
        let Some(selection) = view.selected() else {
            let at = view.cursor;
            let last = matches.partition_point(|found| found.start <= at);
            let found = matches.get(last.checked_sub(1)?)?;
            let is_passed = || {
                self.passed.is_some_and(|(passed, since)| {
                    view.is_as_of(since) && view.position_since(passed, since) == Some(at)
                })
            };
            let is_in = found.contains(&at) || *found == (at..at) && !is_passed();
            return is_in.then(|| found.clone());
        };
        let index = matches.partition_point(|found| found.start < selection.start);
        // The selection of a match that ends inside a CRLF reaches over it,
        // and one that starts there starts a byte earlier.
        [index.wrapping_sub(1), index, index + 1]
            .into_iter()
            .filter_map(|candidate| matches.get(candidate))
            .find(|&found| view.settled(found.clone()) == selection)
            .cloned()
    }

    /// The match that starts right where `place` does.
    fn match_right_at(&self, view: &TextView, place: &Range<usize>) -> Option<Range<usize>> {
        let regex = self.pattern.regex.as_deref()?;
        self.match_with(regex, &mut regex.cache(), view, place)
    }

    /// The same with the `cache` for `regex`, that of the pattern.
    fn match_with(
        &self,
        regex: &Regex,
        cache: &mut regex::Cache,
        view: &TextView,
        place: &Range<usize>,
    ) -> Option<Range<usize>> {
        let range = self.range(view);
        match_right_at(regex, cache, &view.text, place, &range)
            .filter(|found| counts(&view.text, found, &range))
    }

    /// Whether `place` is a match of the query in the text as it is now.
    pub(super) fn is_match(&self, view: &TextView, place: &Range<usize>) -> bool {
        self.match_right_at(view, place).as_ref() == Some(place)
    }

    /// The matches that show in `view`, with the current one: those listed or,
    /// until they are known, for a moment those of the query before.
    pub(super) fn shown(&self, view: &TextView) -> Option<(&List, Option<Range<usize>>)> {
        if let Some(list) = &self.list {
            return Some((list, self.current_match(view)));
        }
        let (list, current) = self.fading.as_ref()?.before.as_ref()?;
        (list.version == view.text_version()).then(|| (list, current.clone()))
    }

    /// The line of the current match in `view`, without the blanks around it and
    /// at most a few hundred characters of it.
    pub(super) fn current_line(&self, view: &TextView) -> Option<String> {
        const MOST: usize = 300;
        let current = self.current_match(view)?;
        let line = view.text.line_range(view.text.byte_to_line(current.start));
        let end = view
            .text
            .floor_char_boundary(line.end.min(line.start + MOST));
        let line = view.text.slice_to_string(line.start..end);
        Some(line.trim().to_owned())
    }

    /// The marks of the search in `view`: the matches unless there are more
    /// than [`LIMIT`], those excluded, the current match and the scope.
    pub(super) fn marks(&self, view: &TextView) -> Marks<'_> {
        let (list, current) = match self.shown(view) {
            Some((list, current)) => (Some(list), current),
            None => (None, self.current_match(view)),
        };
        let matches = list.filter(|list| !list.more);
        Marks {
            matches: matches.map_or(&[], |list| &list.matches),
            excluded: self.excluded_matches(view),
            current: current.map(|found| view.settled(found)),
            scope: self.scope.as_ref().map(|(range, _)| range.clone()),
        }
    }

    /// The excluded matches that are matches of the query as it is now;
    /// those of another query come back with it, as in IntelliJ.
    fn excluded_matches(&self, view: &TextView) -> Vec<Range<usize>> {
        let excluded = &self.excluded.0;
        let is_whole = self.list.as_ref().is_some_and(|list| !list.more);
        let mut lookup = self
            .pattern
            .regex
            .as_deref()
            .filter(|_| !is_whole && !excluded.is_empty())
            .map(|regex| (regex, regex.cache()));
        let is_listed = |place: &Range<usize>| {
            let list = self.list.as_ref();
            list.is_some_and(|list| holds(&list.matches, place).is_some())
        };
        excluded
            .iter()
            .filter(|&place| {
                is_listed(place)
                    || lookup.as_mut().is_some_and(|(regex, cache)| {
                        self.match_with(regex, cache, view, place).as_ref() == Some(place)
                    })
            })
            .cloned()
            .collect()
    }
}

/// Puts `ranges` in the order that [`holds`] looks them up in: changes of
/// the text can bring the starts of overlapping ones together.
pub(super) fn in_order(ranges: &mut [Range<usize>]) {
    ranges.sort_unstable_by_key(|range| (range.start, range.end));
}

/// The index of `range` in `matches`, which are in the order of the text.
pub(super) fn holds(matches: &[Range<usize>], range: &Range<usize>) -> Option<usize> {
    matches
        .binary_search_by_key(&(range.start, range.end), |found| (found.start, found.end))
        .ok()
}
