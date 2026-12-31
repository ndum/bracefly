//! Several cursors. The view keeps the primary cursor in its fields `cursor`,
//! `anchor` and `goal_column`, and the others in a list in the order of the
//! text. An action on the cursors runs once for each of them, from the last in
//! the text to the first, with that cursor in the fields, as the IntelliJ
//! Platform runs an action for each caret. Every change of the text moves the
//! other cursors along, and the changes of one action are one step of undo.
//! Afterwards cursors that met are merged, so that no two are ever in the same
//! place or select the same character between two events, and the view follows
//! the primary cursor, the one added last.

use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

use super::TextView;
use super::followers::Acted;
use super::rows::Rows;
use crate::frame::Viewport;
use crate::history::{Caret, Carets, Change, EditKind};

/// A cursor with the other end of its selection and the cell of its row that
/// Up and Down keep for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cursor {
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    pub(super) goal_column: Option<usize>,
    /// The order in which the cursors were added; the primary cursor is the
    /// one added last.
    pub(super) stamp: u64,
}

impl Cursor {
    /// A cursor at `cursor` selecting from `anchor`, stamped `stamp`.
    pub(super) const fn at(cursor: usize, anchor: Option<usize>, stamp: u64) -> Self {
        Self {
            cursor,
            anchor,
            goal_column: None,
            stamp,
        }
    }

    /// The start of the selection, or the cursor without one.
    pub(super) fn start(&self) -> usize {
        self.anchor
            .map_or(self.cursor, |anchor| anchor.min(self.cursor))
    }

    /// The end of the selection, or the cursor without one.
    pub(super) fn end(&self) -> usize {
        self.anchor
            .map_or(self.cursor, |anchor| anchor.max(self.cursor))
    }

    /// The selected range, when at least one character is selected.
    pub(super) fn selection(&self) -> Option<Range<usize>> {
        (self.start() < self.end()).then(|| self.start()..self.end())
    }

    /// What puts the cursors in the order of the text, and those that met in
    /// the same place in the order of their age.
    fn order(&self) -> (usize, usize, u64) {
        (self.start(), self.end(), self.stamp)
    }

    /// The cursor with its places moved by `by`, which wraps around.
    pub(super) fn moved_by(self, by: usize) -> Self {
        Self {
            cursor: self.cursor.wrapping_add(by),
            anchor: self.anchor.map(|anchor| anchor.wrapping_add(by)),
            ..self
        }
    }

    /// The cursor after a change elsewhere that replaced `range` by
    /// `inserted` bytes: what lay after the range moves by the difference,
    /// and a place inside it goes to its start. What comes in right behind a
    /// selection does not join it.
    pub(super) fn shifted(self, range: &Range<usize>, inserted: usize) -> Self {
        if range.is_empty() && self.start() < self.end() && self.end() == range.start {
            return self;
        }
        let shift = |at: usize| {
            if at >= range.end {
                at - range.len() + inserted
            } else {
                at.min(range.start)
            }
        };
        Self {
            cursor: shift(self.cursor),
            anchor: self.anchor.map(shift),
            ..self
        }
    }

    /// The cursor as the history keeps it.
    fn caret(&self) -> Caret {
        Caret {
            cursor: self.cursor,
            anchor: self.anchor.filter(|anchor| *anchor != self.cursor),
        }
    }

    /// Whether this cursor and `other` are at the same place or select
    /// overlapping ranges.
    fn meets(&self, other: &Self) -> bool {
        self.cursor == other.cursor || (self.start() < other.end() && other.start() < self.end())
    }

    /// One cursor in place of this one and `other`, which starts no
    /// earlier, selecting what both select. As in the IntelliJ Platform this
    /// one stays when the other's cursor lies in its selection, otherwise the
    /// other; the cursor that stays keeps its end of the selection, and it is
    /// the primary cursor when either was.
    fn merged(self, other: Self, primary: u64) -> Self {
        let stays = if (self.start()..=self.end()).contains(&other.cursor) {
            self
        } else {
            other
        };
        let (start, end) = (self.start().min(other.start()), self.end().max(other.end()));
        let backward = stays.anchor.is_some_and(|anchor| anchor > stays.cursor);
        let (cursor, anchor) = if start == end {
            (start, None)
        } else if backward {
            (start, Some(end))
        } else {
            (end, Some(start))
        };
        let stamp = if self.stamp == primary || other.stamp == primary {
            primary
        } else {
            stays.stamp
        };
        Self::at(cursor, anchor, stamp)
    }
}

/// The changes of an edit, collected until they are recorded as one step.
#[derive(Clone, Debug, Default)]
pub(super) struct Pending {
    kind: Option<EditKind>,
    changes: Vec<Change>,
}

impl Pending {
    /// Adds a change of `kind`; an edit whose changes differ in kind is of
    /// the kind `Other`.
    pub(super) fn push(&mut self, kind: EditKind, change: Change) {
        self.kind = Some(match self.kind {
            Some(old) if old != kind => EditKind::Other,
            _ => kind,
        });
        self.changes.push(change);
    }
}

impl TextView {
    /// The cursor in the view's fields.
    pub(super) const fn current(&self) -> Cursor {
        Cursor {
            cursor: self.cursor,
            anchor: self.anchor,
            goal_column: self.goal_column,
            stamp: self.stamp,
        }
    }

    /// Puts `cursor` into the view's fields.
    pub(super) const fn set_current(&mut self, cursor: Cursor) {
        self.cursor = cursor.cursor;
        self.anchor = cursor.anchor;
        self.goal_column = cursor.goal_column;
        self.stamp = cursor.stamp;
    }

    /// A stamp later than every one given before.
    pub(super) const fn next_stamp(&mut self) -> u64 {
        self.stamps += 1;
        self.stamps
    }

    /// How many cursors there are, the primary one included.
    pub(crate) const fn cursor_count(&self) -> usize {
        self.others.len() + 1
    }

    /// Every cursor, the primary one included, in the order of the text.
    pub(super) fn all_cursors(&self) -> Vec<Cursor> {
        let mut all = Vec::with_capacity(self.others.len() + 1);
        all.extend_from_slice(&self.others);
        all.push(self.current());
        all.sort_unstable_by_key(Cursor::order);
        all
    }

    /// The cursors that `bytes` touch, in the order of the text, without a
    /// look at the others.
    pub(super) fn cursors_in(&self, bytes: &RangeInclusive<usize>) -> Vec<Cursor> {
        let touches =
            |cursor: &Cursor| cursor.end() >= *bytes.start() && cursor.start() <= *bytes.end();
        let first = self
            .others
            .partition_point(|cursor| cursor.end() < *bytes.start());
        let others = self.others[first..]
            .iter()
            .take_while(|other| touches(other));
        let mut near: Vec<Cursor> = others.copied().collect();
        near.extend(Some(self.current()).filter(touches));
        near.sort_unstable_by_key(Cursor::order);
        near
    }

    /// Makes `all` the cursors, the one stamped `primary` the primary one.
    fn set_cursors(&mut self, mut all: Vec<Cursor>, primary: u64) {
        all.sort_unstable_by_key(Cursor::order);
        let position = all.iter().position(|cursor| cursor.stamp == primary);
        let position = position.unwrap_or(all.len() - 1);
        let primary = all.remove(position);
        self.others = all;
        self.set_current(primary);
    }

    /// The cursors as the history keeps them: the primary cursor first, then
    /// the others in the order of the text.
    pub(super) fn carets(&self) -> Carets {
        let mut carets = Vec::with_capacity(self.others.len() + 1);
        carets.push(self.current().caret());
        carets.extend(self.others.iter().map(Cursor::caret));
        carets
    }

    /// Puts back the cursors that the history kept, the first as the primary
    /// one.
    pub(super) fn set_carets(&mut self, carets: &[Caret]) {
        let mut others: Vec<Cursor> = carets
            .iter()
            .skip(1)
            .map(|caret| Cursor::at(caret.cursor, caret.anchor, 0))
            .collect();
        for other in &mut others {
            other.stamp = self.next_stamp();
        }
        others.sort_unstable_by_key(Cursor::order);
        self.others = others;
        let first = carets.first().copied().unwrap_or_default();
        let stamp = self.next_stamp();
        self.set_current(Cursor::at(first.cursor, first.anchor, stamp));
    }

    /// Starts an edit whose changes become one step of undo, unless one is
    /// already open; returns the cursors before it for [`Self::end_edit`].
    pub(super) fn begin_edit(&mut self) -> Option<Carets> {
        if self.pending.is_some() {
            return None;
        }
        self.pending = Some(Pending::default());
        self.changes.begin_edit();
        Some(self.carets())
    }

    /// Records the changes since [`Self::begin_edit`] returned `before` as
    /// one step of undo.
    pub(super) fn end_edit(&mut self, before: Option<Carets>) {
        let Some(before) = before else {
            return;
        };
        let Some(pending) = self.pending.take() else {
            return;
        };
        if let Some(kind) = pending.kind {
            // A drag of the mouse began in the text before the change; its
            // places mean nothing in the new one.
            self.drag = None;
            self.gesture = None;
            self.leave_endings();
            let after = self.carets();
            self.history.record(kind, pending.changes, before, after);
            self.update_modified();
        }
    }

    /// Puts every cursor that stands between a CR and an LF before the two: what was between
    /// them can be gone, and they are one line ending now.
    fn leave_endings(&mut self) {
        let text = &self.text;
        let settle = |at: usize| at - usize::from(text.is_inside_crlf(at));
        let settled = |cursor: usize, anchor: Option<usize>| {
            let cursor = settle(cursor);
            (
                cursor,
                anchor.map(settle).filter(|anchor| *anchor != cursor),
            )
        };
        let mut has_moved = false;
        for other in &mut self.others {
            let place = settled(other.cursor, other.anchor);
            has_moved |= place.0 != other.cursor;
            (other.cursor, other.anchor) = place;
        }
        (self.cursor, self.anchor) = settled(self.cursor, self.anchor);
        if has_moved {
            self.merge_cursors();
        }
    }

    /// Moves the other cursors and the inserted closing brackets along with
    /// a change that replaced `range` by `inserted` bytes.
    pub(super) fn shift_followers(&mut self, range: &Range<usize>, inserted: usize) {
        self.acted.shift(range, inserted);
        // Those that are still to act lie before the one that acts now, and
        // nearly all of them before its change.
        for other in self.others.iter_mut().rev() {
            if other.end() < range.start {
                break;
            }
            *other = other.shifted(range, inserted);
        }
        self.auto_closers.shift(range, inserted);
    }

    /// Puts every cursor among those that are still to act. Returns the stamp
    /// of the primary one for [`Self::join_cursors`].
    pub(super) fn part_cursors(&mut self) -> u64 {
        let current = self.current();
        self.others.push(current);
        self.others.sort_unstable_by_key(Cursor::order);
        self.stamp
    }

    /// Brings those that have acted and those that have not together again,
    /// with the one stamped `primary` in the view's fields.
    pub(super) fn join_cursors(&mut self, primary: u64) {
        let mut all = std::mem::take(&mut self.others);
        while let Some(cursor) = self.acted.pop() {
            all.push(cursor);
        }
        self.acted = Acted::default();
        self.set_cursors(all, primary);
    }

    /// Runs `action` once for every cursor, from the last in the text to the
    /// first, with that cursor in the view's fields and its index in the order
    /// of the text; the changes it makes are one step of undo. Afterwards
    /// cursors that met are merged and the view shows the primary cursor.
    /// Returns whether any call of `action` returned true.
    pub(super) fn for_each_cursor(
        &mut self,
        viewport: &Viewport,
        mut action: impl FnMut(&mut Self, usize) -> bool,
    ) -> bool {
        let before = self.begin_edit();
        // The window follows the primary cursor, once all have acted.
        let still = std::mem::replace(&mut self.still, true);
        let changed = if self.others.is_empty() {
            action(self, 0)
        } else {
            let primary = self.part_cursors();
            let mut changed = false;
            while let Some(next) = self.others.pop() {
                self.set_current(next);
                changed |= action(self, self.others.len());
                self.acted.push(self.current());
            }
            self.join_cursors(primary);
            self.merge_cursors();
            changed
        };
        self.end_edit(before);
        self.still = still;
        self.reveal(viewport);
        changed
    }

    /// Merges the cursors that are at the same place or whose selections
    /// overlap, and puts the others in the order of the text.
    pub(super) fn merge_cursors(&mut self) {
        if self.others.is_empty() {
            return;
        }
        let primary = self.stamp;
        let mut merged: Vec<Cursor> = Vec::with_capacity(self.others.len() + 1);
        for cursor in self.all_cursors() {
            match merged.last_mut() {
                Some(last) if last.meets(&cursor) => *last = last.merged(cursor, primary),
                _ => merged.push(cursor),
            }
        }
        self.set_cursors(merged, primary);
    }

    /// Takes away the cursors that the primary one meets, whose selection
    /// takes their place.
    pub(super) fn drop_met_cursors(&mut self) {
        let current = self.current();
        self.others.retain(|other| !other.meets(&current));
    }

    /// Forgets the cells that Up and Down keep.
    pub(super) fn forget_goals(&mut self) {
        self.goal_column = None;
        for other in &mut self.others {
            other.goal_column = None;
        }
    }

    /// Keeps only the primary cursor; returns whether there were others.
    pub(super) fn single_cursor(&mut self) -> bool {
        let had_others = !self.others.is_empty();
        self.others.clear();
        had_others
    }

    /// Adds a cursor at `cursor`, selecting from `anchor`, as the new
    /// primary cursor.
    pub(super) fn add_cursor(&mut self, cursor: usize, anchor: Option<usize>) {
        let old = self.current();
        self.others.push(old);
        let stamp = self.next_stamp();
        self.set_current(Cursor::at(cursor, anchor, stamp));
        self.merge_cursors();
    }

    /// Removes the primary cursor when there are others; the one added last
    /// among them becomes the primary cursor. Returns whether it did.
    pub(super) fn remove_primary(&mut self) -> bool {
        let Some(position) = self
            .others
            .iter()
            .enumerate()
            .max_by_key(|(_, cursor)| cursor.stamp)
            .map(|(position, _)| position)
        else {
            return false;
        };
        let next = self.others.remove(position);
        self.set_current(next);
        true
    }

    /// Adds a cursor at `index` as the new primary one, or removes the cursor
    /// there when it is not the only one. Returns whether the cursors changed.
    pub(super) fn toggle_cursor(&mut self, index: usize) -> bool {
        if let Some(position) = self.others.iter().position(|other| other.cursor == index) {
            self.others.remove(position);
            return true;
        }
        if self.cursor == index {
            return self.remove_primary();
        }
        self.add_cursor(index, None);
        true
    }

    /// Escape, as the IntelliJ Platform's code does it: of several cursors
    /// only the oldest stays, and the selection goes, in one press. Returns
    /// whether anything changed.
    pub(super) fn escape(&mut self) -> bool {
        self.history.seal();
        self.gesture = None;
        let mut changed = false;
        if let Some(oldest) = self
            .others
            .iter()
            .copied()
            .min_by_key(|cursor| cursor.stamp)
            .filter(|oldest| oldest.stamp < self.stamp)
        {
            self.set_current(oldest);
            changed = true;
        }
        changed |= self.single_cursor();
        if self.selection().is_some() {
            self.anchor = None;
            changed = true;
        }
        changed
    }

    /// Adds a cursor on the row above or below, as the IntelliJ Platform clones
    /// carets. The first press clones every cursor; further presses in the same
    /// direction clone the cursors the last press added, and a press in the
    /// other direction takes those away again. A clone keeps the cell where its
    /// chain started, at the end of a shorter row; a cursor with a selection
    /// inside one row gives a clone with a selection between the same cells, on
    /// the next row long enough for it. A clone onto a cursor or a selection is
    /// not added. Returns whether the cursors changed.
    pub(super) fn clone_cursors(&mut self, up: bool, viewport: &Viewport) -> bool {
        self.history.seal();
        self.auto_closers.clear();
        let mut cloning = self.cloning.take().unwrap_or_default();
        let changed = if cloning.up != up
            && let Some(last) = cloning.layers.pop()
        {
            // The other direction takes back the last press.
            self.remove_clones(&last)
        } else {
            cloning.up = up;
            let layer = self.add_clones(&cloning, viewport);
            let is_any = !layer.is_empty();
            cloning.layers.extend(is_any.then_some(layer));
            is_any
        };
        self.cloning = Some(cloning).filter(|cloning| !cloning.layers.is_empty());
        self.reveal(viewport);
        changed
    }

    /// Takes away the cursors that a press added, but for the only one there
    /// is; returns whether there was any.
    fn remove_clones(&mut self, layer: &[Cloned]) -> bool {
        let count = self.cursor_count();
        self.others
            .retain(|other| Cloned::of(other, layer).is_none());
        if Cloned::of(&self.current(), layer).is_some() {
            self.remove_primary();
        }
        self.cursor_count() < count
    }

    /// Clones the cursors of the last press of `cloning`, or at the first
    /// press every cursor; returns the clones in the order they were added.
    fn add_clones(&mut self, cloning: &Cloning, viewport: &Viewport) -> Vec<Cloned> {
        let mut all = self.all_cursors();
        let rows = self.rows(viewport);
        let cell_of = |at: usize| rows.cell_of(&rows.at(at), at);
        let cells_of = |cursor: &Cursor| match cloning.layers.last() {
            Some(layer) => Cloned::of(cursor, layer),
            None => Some(Cloned {
                stamp: cursor.stamp,
                cell: cursor.goal_column.unwrap_or_else(|| cell_of(cursor.cursor)),
                anchor: cursor.selection().and(cursor.anchor).map(cell_of),
            }),
        };
        let clone_of = |source: &Cursor| {
            let cells = cells_of(source)?;
            Some((cells, clone_target(&rows, source, cells, cloning.up)?))
        };
        let mut found: Vec<(Cloned, Cursor)> = all.iter().filter_map(clone_of).collect();
        // From the nearest to the farthest in the direction of the press, so
        // that the farthest clone is added last and becomes primary.
        if cloning.up {
            found.reverse();
        }
        let mut layer = Vec::with_capacity(found.len());
        let mut clones: BTreeMap<(usize, usize, u64), Cursor> = BTreeMap::new();
        for (cells, clone) in found {
            // Among cursors that do not meet, only those next to its place
            // can meet the clone.
            let place = clone.order();
            let next = all.partition_point(|cursor| cursor.order() < place);
            let mut around = all[next.saturating_sub(1)..].iter().take(2);
            let mut before = clones.range(..place).rev().take(1);
            let mut after = clones.range(place..).take(1);
            if around.any(|other| other.meets(&clone))
                || before.any(|(_, other)| other.meets(&clone))
                || after.any(|(_, other)| other.meets(&clone))
            {
                continue;
            }
            let stamp = self.next_stamp();
            let goal_column = Some(cells.cell);
            clones.insert(
                place,
                Cursor {
                    goal_column,
                    stamp,
                    ..clone
                },
            );
            layer.push(Cloned { stamp, ..cells });
        }
        if let Some(last) = layer.last() {
            all.extend(clones.into_values());
            self.set_cursors(all, last.stamp);
        }
        layer
    }

    /// Selects the rectangle from the cell where the drag with Alt or Option
    /// began to the cell at the point `x`, `y`: a cursor on each of its rows,
    /// selecting from the cell where the drag began to the cell under the
    /// pointer, at most to the end of the row. When some row holds a selected
    /// character, the rows without one get no cursor. The cursor on the
    /// pointer's row is the primary one. Returns whether the cursors changed.
    pub(super) fn drag_rectangle(&mut self, x: f32, y: f32, viewport: &Viewport) -> bool {
        let (Some(start), Some((row, cell))) = (self.gesture, self.cell_at(x, y, viewport)) else {
            return false;
        };
        let before = (self.carets(), self.scroll);
        let rows = self.rows(viewport);
        let first = rows.at(start.row);
        let up = row.is_above(&first);
        let (top, bottom) = if up { (row, first) } else { (first, row) };
        let mut cursors: Vec<(usize, usize)> = rows
            .from(&top)
            .take_while(|row| !bottom.is_above(row))
            .map(|row| {
                (
                    rows.place_near(&row, cell),
                    rows.place_near(&row, start.cell),
                )
            })
            .collect();
        if up {
            cursors.reverse();
        }
        if cursors.iter().any(|(cursor, anchor)| cursor != anchor) {
            cursors.retain(|(cursor, anchor)| cursor != anchor);
        }
        // The rows run from the start of the drag to the pointer, so the last
        // cursor is on the pointer's row.
        let Some(&(cursor, anchor)) = cursors.last() else {
            return false;
        };
        self.others = cursors[..cursors.len() - 1]
            .iter()
            .map(|&(cursor, anchor)| Cursor::at(cursor, Some(anchor), 0))
            .collect();
        for index in 0..self.others.len() {
            self.others[index].stamp = self.next_stamp();
        }
        self.others.sort_unstable_by_key(Cursor::order);
        let stamp = self.next_stamp();
        self.set_current(Cursor::at(cursor, Some(anchor), stamp));
        self.follow_drag(x, y, viewport);
        (self.carets(), self.scroll) != before
    }
}

/// The clone of `source` in `cells`, above or below it; `None` when it would
/// leave the text, or when `source` selects across rows.
fn clone_target(rows: &Rows<'_>, source: &Cursor, cells: Cloned, up: bool) -> Option<Cursor> {
    let mut row = rows.at(source.cursor);
    if let Some(selection) = source.selection()
        && rows.at(selection.start) != rows.at(selection.end)
    {
        return None;
    }
    loop {
        let next = if up {
            rows.up(&row, 1)
        } else {
            rows.down(&row, 1)
        };
        if next == row {
            return None;
        }
        row = next;
        let cursor = rows.place_near(&row, cells.cell);
        let anchor = cells.anchor.map(|cell| rows.place_near(&row, cell));
        // A row too short for the selection is passed over.
        if anchor != Some(cursor) {
            return Some(Cursor::at(cursor, anchor, 0));
        }
    }
}

/// The cursors that the presses of Add Cursor Above or Below added, a layer per
/// press; the first press decides the direction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Cloning {
    pub(super) up: bool,
    pub(super) layers: Vec<Vec<Cloned>>,
}

/// A cursor that a press of Add Cursor Above or Below added, with the cells of
/// the cursor its chain started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cloned {
    stamp: u64,
    /// The cell of the cursor in its row.
    cell: usize,
    /// That of the other end of the selection, if any.
    anchor: Option<usize>,
}

impl Cloned {
    /// The one of `layer` that `cursor` is, if any: a press gives its clones
    /// later and later stamps.
    fn of(cursor: &Cursor, layer: &[Self]) -> Option<Self> {
        let index = layer.binary_search_by_key(&cursor.stamp, |clone| clone.stamp);
        index.ok().map(|index| layer[index])
    }
}
