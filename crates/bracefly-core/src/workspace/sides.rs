//! The open files of a window, and the one or two sides on which they show.
//! Each side has a row of tabs of its own and the text of one of them below it.
//! Of two texts one has the keys: its tab is what everything else in the window
//! calls the active one.
//!
//! The tabs of both sides stand in one list, those of the left side first.
//! Whoever is about all files of a window, such as a save, goes over that list
//! and asks for no side. It changes only through the functions of [`Tabs`],
//! which see to it that both sides have a tab and that the one that shows on
//! each is one of its own.

use std::ops::{Deref, DerefMut, Range};
use std::rc::Rc;

use super::document::{Shared, Tab};
use super::edges::Edge;
use super::fields::contains;
use super::{Keys, Workspace};
use crate::frame::{Rect, Viewport};
use crate::ui::{Command, Event, MenuEntry, MouseAction};

/// What each side keeps at least, in cells, as long as there is that much: the
/// width that the bar of the search needs for its field and its buttons.
const LEAST: f32 = 38.0;
/// The share of the left side is kept in parts of this many, so that a drag
/// finds every pixel of a wide window.
pub(super) const WHOLE: f32 = 10_000.0;

/// A side of the text. A window with a single one has the left one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Side {
    #[default]
    Left,
    Right,
}

impl Side {
    pub(super) const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// How far the row of tabs of a side is scrolled.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Row {
    /// How far to the left, in physical pixels.
    pub(super) scroll: f32,
    /// Whether the next frame scrolls it so that the tab shows whose text does.
    pub(super) reveals: bool,
    /// The width for which it was scrolled last.
    pub(super) width: f32,
}

/// The second side of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Second {
    /// Where the tabs of the right side begin.
    right: usize,
    /// The tab that shows on the side without the keys.
    shown: usize,
}

/// The open files of a window; see the module's description.
#[derive(Debug, Default)]
pub(super) struct Tabs {
    all: Vec<Tab>,
    /// The active tab, when there is one.
    active: usize,
    second: Option<Second>,
    rows: [Row; 2],
}

/// The tabs themselves can be changed by everybody, their order by nobody.
impl Deref for Tabs {
    type Target = [Tab];

    fn deref(&self) -> &[Tab] {
        &self.all
    }
}

impl DerefMut for Tabs {
    fn deref_mut(&mut self) -> &mut [Tab] {
        &mut self.all
    }
}

impl Tabs {
    /// The place of the active tab in the list; zero without tabs.
    pub(super) const fn active_index(&self) -> usize {
        self.active
    }

    pub(super) fn active(&self) -> Option<&Tab> {
        self.all.get(self.active)
    }

    pub(super) fn active_mut(&mut self) -> Option<&mut Tab> {
        self.all.get_mut(self.active)
    }

    /// Whether the window has two sides.
    pub(super) const fn has_two(&self) -> bool {
        self.second.is_some()
    }

    /// The sides that the window has, from the left.
    pub(super) const fn sides(&self) -> &'static [Side] {
        if self.has_two() {
            &[Side::Left, Side::Right]
        } else {
            &[Side::Left]
        }
    }

    /// The side on which tab `index` stands.
    pub(super) const fn side_of(&self, index: usize) -> Side {
        match self.second {
            Some(second) if index >= second.right => Side::Right,
            _ => Side::Left,
        }
    }

    /// The side of the active tab.
    pub(super) const fn side(&self) -> Side {
        self.side_of(self.active)
    }

    /// The places that the tabs of `side` have in the list.
    pub(super) fn of(&self, side: Side) -> Range<usize> {
        let right = self.second.map_or(self.all.len(), |second| second.right);
        match side {
            Side::Left => 0..right,
            Side::Right => right..self.all.len(),
        }
    }

    /// The tab whose text shows on `side`.
    pub(super) fn shown(&self, side: Side) -> Option<usize> {
        if side == self.side() {
            (!self.all.is_empty()).then_some(self.active)
        } else {
            self.second.map(|second| second.shown)
        }
    }

    /// Whether the text of tab `index` shows.
    pub(super) fn is_shown(&self, index: usize) -> bool {
        let is_beside = self.second.is_some_and(|second| second.shown == index);
        is_beside || index == self.active && index < self.all.len()
    }

    pub(super) const fn row(&self, side: Side) -> &Row {
        &self.rows[side as usize]
    }

    pub(super) const fn row_mut(&mut self, side: Side) -> &mut Row {
        &mut self.rows[side as usize]
    }

    /// Makes tab `index` the active one; the side on which it stands has the
    /// keys then.
    pub(super) fn choose(&mut self, index: usize) {
        let is_beside = self.side_of(index) != self.side();
        if let Some(second) = self.second.as_mut().filter(|_| is_beside) {
            second.shown = self.active;
        }
        self.active = index;
    }

    /// Puts `tab` on `side`, `place` tabs behind the first one of that side,
    /// or at the end of a shorter row. The first tab at the right makes that
    /// side and shows there; otherwise every side goes on showing what it did.
    /// Returns where the tab is in the list.
    pub(super) fn insert(&mut self, side: Side, place: usize, tab: Tab) -> usize {
        if self.all.is_empty() {
            self.all.push(tab);
            self.active = 0;
            return 0;
        }
        let row = self.of(side);
        let index = (row.start + place).min(row.end);
        self.all.insert(index, tab);
        self.active += usize::from(index <= self.active);
        match &mut self.second {
            Some(second) => {
                second.right += usize::from(side == Side::Left);
                second.shown += usize::from(index <= second.shown);
            }
            None if side == Side::Right => {
                self.second = Some(Second {
                    right: index,
                    shown: index,
                });
                *self.row_mut(Side::Right) = Row::default();
            }
            None => {}
        }
        index
    }

    /// Takes tab `index` out. Where its text showed, that of the tab shows
    /// that was used last on that side. The last tab of a side takes the side
    /// with it, and the keys go to the other one if they were there.
    pub(super) fn remove(&mut self, index: usize) -> Tab {
        let side = self.side_of(index);
        let (had_keys, was_shown) = (side == self.side(), self.is_shown(index));
        let tab = self.all.remove(index);
        self.active -= usize::from(index < self.active);
        if let Some(second) = &mut self.second {
            second.right -= usize::from(side == Side::Left);
            second.shown -= usize::from(index < second.shown);
        }
        let row = self.of(side);
        if row.is_empty() {
            if let Some(second) = self.second.take().filter(|_| had_keys) {
                self.active = second.shown;
            }
            if side == Side::Left {
                self.rows.swap(0, 1);
            }
        } else if was_shown {
            let used = row.clone().max_by_key(|&index| self.all[index].used);
            let last = used.unwrap_or(row.start);
            match &mut self.second {
                Some(second) if !had_keys => second.shown = last,
                _ => self.active = last,
            }
            self.row_mut(side).reveals = true;
        }
        tab
    }

    /// Has the tabs `one` and `other` of one side change their places. What
    /// shows on it stays.
    pub(super) fn swap(&mut self, one: usize, other: usize) {
        self.all.swap(one, other);
        let follow = |index: &mut usize| {
            if *index == one {
                *index = other;
            } else if *index == other {
                *index = one;
            }
        };
        follow(&mut self.active);
        if let Some(second) = &mut self.second {
            follow(&mut second.shown);
        }
    }

    /// Has the tabs from `right` on stand on the right side, in a window with
    /// one; without a tab on either side it keeps that one.
    pub(super) fn part(&mut self, right: usize) {
        if self.has_two() || right == 0 || right >= self.all.len() {
            return;
        }
        let row = if self.active < right {
            right..self.all.len()
        } else {
            0..right
        };
        let used = row.clone().max_by_key(|&index| self.all[index].used);
        self.second = Some(Second {
            right,
            shown: used.unwrap_or(row.start),
        });
        *self.row_mut(Side::Right) = Row::default();
    }

    /// Takes all of them out.
    pub(super) fn take_all(&mut self) -> Vec<Tab> {
        std::mem::take(self).all
    }
}

/// The island of a side: its row of tabs, and below that the bars and the text.
#[derive(Clone, Copy, Debug)]
pub(super) struct Island {
    pub(super) side: Side,
    /// Its left edge in the window, in physical pixels.
    pub(super) left: f32,
    /// Its part of the window.
    pub(super) viewport: Viewport,
}

impl Island {
    pub(super) const fn area(&self) -> Rect {
        Rect {
            x: self.left,
            ..self.viewport.area()
        }
    }
}

impl Workspace {
    /// The tab whose text shows on `side`.
    pub(super) fn tab_on(&self, side: Side) -> Option<&Tab> {
        self.tabs.get(self.tabs.shown(side)?)
    }

    /// The same when there is a text in it.
    pub(super) fn text_on(&self, side: Side) -> Option<&Tab> {
        let tab = self.tab_on(side)?;
        tab.doc().is_text().then_some(tab)
    }

    /// The island of `side` in the window `viewport`.
    pub(super) fn island(&self, side: Side, viewport: &Viewport) -> Island {
        let whole = self.right_viewport(viewport);
        let left = self.beside_tree(viewport);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "narrower than the window"
        )]
        let part = |from: f32, width: f32| Island {
            side,
            left: left + from,
            viewport: Viewport {
                width: width as u32,
                ..whole
            },
        };
        let width = whole.area().width;
        if !self.tabs.has_two() {
            return part(0.0, width);
        }
        let first = self.width_of_left(viewport);
        let behind = first + viewport.chrome.gap;
        match side {
            Side::Left => part(0.0, first),
            Side::Right => part(behind, (width - behind).max(0.0)),
        }
    }

    /// The room that two sides share, without the gap between them.
    pub(super) fn room_for_sides(&self, viewport: &Viewport) -> f32 {
        let whole = self.right_viewport(viewport).area().width;
        (whole - viewport.chrome.gap).max(0.0)
    }

    /// The width of the left one of two sides: the share that the user chose,
    /// or half. Each side keeps a fifth of the room and [`LEAST`] cells.
    pub(super) fn width_of_left(&self, viewport: &Viewport) -> f32 {
        let room = self.room_for_sides(viewport);
        let least = (room / 5.0).max(LEAST * viewport.interface.cell_width);
        let least = least.min(room / 2.0);
        let wished = self.sizes.chosen(Edge::Sides, room / WHOLE);
        let wished = wished.unwrap_or(room / 2.0);
        wished.clamp(least, room - least).round()
    }

    /// That of the active tab.
    pub(super) fn active_island(&self, viewport: &Viewport) -> Island {
        self.island(self.tabs.side(), viewport)
    }

    /// All of them, from the left.
    pub(super) fn text_islands(&self, viewport: &Viewport) -> impl Iterator<Item = Island> {
        let sides = self.tabs.sides().iter();
        sides.map(|side| self.island(*side, viewport))
    }

    /// The one that a point so far to the right belongs to, of those beside the
    /// tree.
    pub(super) fn island_at(&self, x: f32, viewport: &Viewport) -> Island {
        let right = self.island(Side::Right, viewport);
        if self.tabs.has_two() && x >= right.left {
            right
        } else {
            self.island(Side::Left, viewport)
        }
    }
}

impl Workspace {
    /// The tab on `side` that shows the text `doc`.
    fn tab_with(&self, doc: &Shared, side: Side) -> Option<usize> {
        let mut row = self.tabs.of(side);
        row.find(|index| Rc::ptr_eq(&self.tabs[*index].doc, doc))
    }

    /// The first tab that `is_it` says yes to, one on the side with the keys
    /// before one on the other.
    pub(super) fn tab_where(&self, is_it: impl Fn(&Tab) -> bool) -> Option<usize> {
        let side = self.tabs.side();
        let mut tabs = self.tabs.of(side).chain(self.tabs.of(side.other()));
        tabs.find(|index| is_it(&self.tabs[*index]))
    }

    /// The tab on the other side with the same text as tab `index`.
    pub(super) fn twin(&self, index: usize) -> Option<usize> {
        self.tab_with(&self.tabs[index].doc, self.tabs.side_of(index).other())
    }

    /// Whether tab `index` is the one for what is done to a text once: of two
    /// with the same text that is the one with the keys, or else the first one.
    pub(super) fn stands_for_text(&self, index: usize) -> bool {
        let active = self.tabs.active_index();
        let twin = self.twin(index);
        twin.is_none_or(|twin| index == active || twin != active && index < twin)
    }

    /// Does `act` for each side as if that one had the keys, and says whether it
    /// has them; they stay where they are. It opens and closes no tab. Returns
    /// what came of it on the side with the keys and on the other one.
    pub(super) fn on_each_side<T>(
        &mut self,
        mut act: impl FnMut(&mut Self, bool) -> T,
    ) -> (T, Option<T>) {
        let active = self.tabs.active_index();
        let own = act(self, true);
        let other = self.tabs.shown(self.tabs.side().other());
        let other = other.map(|other| {
            self.tabs.choose(other);
            let done = act(self, false);
            self.tabs.choose(active);
            done
        });
        (own, other)
    }

    /// The place on `side` behind the tab whose text shows there.
    pub(super) fn behind_shown(&self, side: Side) -> usize {
        let start = self.tabs.of(side).start;
        let shown = self.tabs.shown(side);
        shown.map_or(0, |shown| shown + 1 - start)
    }

    /// Whether the active tab can show on the other side as well. The page of
    /// the settings has a single tab.
    pub(super) fn can_open_beside(&self) -> bool {
        self.tabs.active().is_some_and(|tab| tab.page.is_none())
    }

    /// Open on Other Side: the text of the active tab gets one there, which
    /// stands at the same place and has the keys. Where it has one already,
    /// that one stays as it is. Returns whether the window changed.
    pub(super) fn open_beside(&mut self) -> bool {
        let Some(tab) = self.tabs.active().filter(|_| self.can_open_beside()) else {
            return false;
        };
        let to = self.tabs.side().other();
        let (doc, place) = (Rc::clone(&tab.doc), tab.place());
        if let Some(there) = self.tab_with(&doc, to) {
            self.choose_tab(there);
        } else {
            self.add_at((to, self.behind_shown(to)), doc);
            self.place_as(&place);
            self.keys = Keys::Text;
        }
        true
    }

    /// Move Tab to Other Side: the active tab goes behind the one that shows
    /// there. Returns whether the window changed.
    pub(super) fn move_active(&mut self) -> bool {
        let place = self.behind_shown(self.tabs.side().other());
        self.move_tab(self.tabs.active_index(), place)
    }

    /// Moves tab `index` to the other side, `place` tabs behind the first one
    /// there, and gives it the keys. Another tab there with the same text gives
    /// way to it. The only tab of a window stays, and its text shows on both
    /// sides. Returns whether the window changed.
    pub(super) fn move_tab(&mut self, index: usize, place: usize) -> bool {
        if self.tabs.len() < 2 {
            return self.open_beside();
        }
        let to = self.tabs.side_of(index).other();
        let same = self.twin(index).map(|same| self.tabs[same].id);
        let had_two = self.tabs.has_two();
        let tab = self.tabs.remove(index);
        // As the last one of its side it took that with it.
        let is_alone = had_two && !self.tabs.has_two();
        let to = if is_alone { Side::Left } else { to };
        let index = self.tabs.insert(to, place, tab);
        self.choose_tab(index);
        if let Some(same) = same.and_then(|id| self.place_of_tab(id)) {
            self.remove(same, false);
        }
        true
    }

    /// Go to Other Side; returns whether there is one.
    pub(super) fn go_to_other_side(&mut self) -> bool {
        let shown = self.tabs.shown(self.tabs.side().other());
        if let Some(index) = shown {
            self.choose_tab(index);
        }
        shown.is_some()
    }

    /// A press on the other side of the text gives that the keys, and is for
    /// what lies there then. One on its tabs says by itself what it does, and
    /// its scroll bars work without the keys.
    pub(super) fn follow_press(&mut self, event: &Event, viewport: &Viewport) {
        let Event::Mouse {
            action: MouseAction::Press { .. },
            x,
            y,
            ..
        } = *event
        else {
            return;
        };
        let island = self.island_at(x, viewport);
        let is_below_tabs = y >= Self::bar_height(viewport) && contains(&island.area(), x, y);
        let shown = self.tabs.shown(island.side);
        if is_below_tabs
            && island.side != self.tabs.side()
            && let Some(index) = shown
        {
            self.leave_search();
            self.choose_tab(index);
        }
    }

    /// What the menu of the active tab offers for the other side, which has a
    /// name there.
    pub(super) fn entries_for_sides(&self) -> Vec<MenuEntry> {
        let is_right = self.tabs.side().other() == Side::Right;
        let names = if is_right {
            [
                ("Move Right", "Nach rechts verschieben"),
                ("Split Right", "Rechts teilen"),
            ]
        } else {
            [
                ("Move Left", "Nach links verschieben"),
                ("Split Left", "Links teilen"),
            ]
        };
        let mut commands = Vec::new();
        for (command, (english, german)) in [Command::MoveTab, Command::OpenBeside]
            .into_iter()
            .zip(names)
        {
            if self.can_run(command) {
                let mut entries = self.entries(&[command]);
                if let Some(MenuEntry::Command { name, .. }) = entries.first_mut() {
                    *name = self.language.pick(english, german).into_owned();
                }
                commands.append(&mut entries);
            }
        }
        commands
    }
}

#[cfg(test)]
mod tests;
