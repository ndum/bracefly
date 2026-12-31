//! The tab bar: one row of tabs above the text, each with the icon and the name
//! of its file and a cross that closes it, in whose place a dot stands while the
//! file has unsaved changes. The row scrolls with the wheel over it and keeps
//! the active tab in view; a click activates a tab, a drag moves it to another
//! place or, as [`super::dragged`] says, to the other side of the text, and the
//! middle button closes one. A label is red while the file's changes cannot be
//! saved, amber while another program changed it under unsaved changes, and
//! struck through while another program removed it.

use std::time::{Duration, Instant};

use super::outside::Outside;
use super::overlay::beside_icon;
use super::pointer::{Held, Spot};
use super::sides::{Island, Side};
use super::{Keys, Workspace, label};
use crate::access::{Part, Role};
use crate::frame::{Frame, Glyph, Layer, Mark, Quad, Rect, Viewport};
use crate::ui::{Command, Platform, Wheel};

/// The cross that closes a tab, and the dot of one with unsaved changes, which
/// closes it, too.
const CLOSE: char = '\u{D7}';
const UNSAVED: char = '\u{25CF}';
/// How long a tab that is held beyond an end of the row stays in a place
/// before it goes on to the next one.
const PACE: Duration = Duration::from_millis(300);

/// The tab that the main button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct HeldTab {
    /// The number of the tab.
    pub(super) id: u64,
    /// While the pointer is beyond an end of the row: whether that is the
    /// right one, and when the tab goes on to the next place.
    beyond: Option<(bool, Instant)>,
    /// Where the button went down.
    from: (f32, f32),
    /// Where the pointer is while the tab would go to the other side there.
    pub(super) over: Option<(f32, f32)>,
}

impl HeldTab {
    /// How long it takes from `now` until the tab goes on by itself.
    pub(super) fn wait(self, now: Instant) -> Option<Duration> {
        self.beyond
            .map(|(_, due)| due.saturating_duration_since(now))
    }
}

impl Workspace {
    /// The height of the tab bar, in physical pixels.
    pub(super) fn bar_height(viewport: &Viewport) -> f32 {
        (viewport.interface.line_height * 1.75).round() + (viewport.chrome.air * 1.2).round()
    }

    /// The viewport of the text below a bar of height `bar`.
    pub(super) const fn text_viewport(viewport: &Viewport, bar: f32) -> Viewport {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a bar of a few dozen pixels"
        )]
        let bar = bar as u32;
        Viewport {
            height: viewport.height.saturating_sub(bar),
            ..*viewport
        }
    }

    /// The name on tab `index` in the title of the window: after an asterisk
    /// while the text has unsaved changes.
    pub(super) fn label(&self, index: usize) -> String {
        let tab = &self.tabs[index];
        let marker = if tab.doc().view.modified { "*" } else { "" };
        format!("{marker}{}", tab.name(self.language))
    }

    /// The left and right edges of the tabs of `island` in the unscrolled row,
    /// in physical pixels: a cell of space, the icon, the name, a cell, the
    /// cross and a cell of space.
    pub(super) fn tab_edges(&self, island: &Island) -> Vec<(f32, f32)> {
        let viewport = &island.viewport;
        let font = &viewport.interface;
        let between = (viewport.chrome.gap / 2.0).round();
        let mut left = viewport.chrome.gap;
        self.tabs[self.tabs.of(island.side)]
            .iter()
            .map(|tab| {
                let cells = label::width(font, &tab.name(self.language)) + 4.0;
                let width = (cells * font.cell_width).round() + beside_icon(viewport);
                let edges = (left, left + width);
                left += width + between;
                edges
            })
            .collect()
    }

    /// How much of its row the tabs of `island` have: all of it but what starts
    /// programs, where that stands beside them, and the buttons of a preview.
    fn tabs_width(&self, island: &Island) -> f32 {
        let buttons = self.preview_buttons(island);
        let left = buttons.map(|[(_, first), ..]| first.x);
        let left = left.or_else(|| Some(self.starter_beside_tabs(island)?.left()));
        left.map_or(island.area().width, |left| {
            (left - island.viewport.chrome.gap).max(0.0)
        })
    }

    /// The furthest the row can scroll in a window `width` pixels wide, with
    /// the room `gap` behind the last tab.
    fn tab_scroll_limit(edges: &[(f32, f32)], width: f32, gap: f32) -> f32 {
        edges
            .last()
            .map_or(0.0, |(_, right)| (right + gap - width).max(0.0))
    }

    /// Scrolls the row of `island`, whose tabs have these `edges`, so that the
    /// tab whose text shows is in sight when that was another one before, moved,
    /// or the row had another width, and no further than the row goes.
    fn settle_tabs(&mut self, island: &Island, edges: &[(f32, f32)]) {
        let (width, gap) = (self.tabs_width(island), island.viewport.chrome.gap);
        let start = self.tabs.of(island.side).start;
        let shown = self.tabs.shown(island.side);
        let shown = shown.and_then(|shown| edges.get(shown - start));
        let row = self.tabs.row_mut(island.side);
        #[expect(clippy::float_cmp, reason = "whole pixels that did not change")]
        let resized = std::mem::replace(&mut row.width, width) != width;
        if (std::mem::take(&mut row.reveals) || resized)
            && let Some(&(left, right)) = shown
        {
            if left - gap < row.scroll {
                row.scroll = left - gap;
            } else if right + gap > row.scroll + width {
                row.scroll = right + gap - width;
            }
        }
        let limit = Self::tab_scroll_limit(edges, width, gap);
        row.scroll = row.scroll.clamp(0.0, limit);
    }

    /// Draws the row of tabs of `island`, `bar` pixels high, into a layer of
    /// `frame`, which cuts off a tab that is partly out of sight, after
    /// scrolling the row so that a newly active tab shows.
    pub(super) fn draw_tabs(&mut self, island: &Island, bar: f32, frame: &mut Frame) {
        let viewport = &island.viewport;
        let font = viewport.interface;
        let width = self.tabs_width(island);
        let edges = self.tab_edges(island);
        self.settle_tabs(island, &edges);
        let scrolled = self.tabs_scrolled(island.side);
        let (start, shown) = (
            self.tabs.of(island.side).start,
            self.tabs.shown(island.side),
        );
        let palette = viewport.palette();
        let chrome = viewport.chrome;
        let cell = font.cell_width;
        let mut layer = Layer {
            clip: Some(Rect {
                x: 0.0,
                y: 0.0,
                width,
                height: bar,
            }),
            ..Layer::default()
        };
        let line = viewport.scale.round().max(1.0);
        let baseline = label::baseline_in(&font, 0.0, bar);
        // Of two sides the one with the keys has the stronger tab.
        let of_shown = if !self.tabs.has_two() {
            palette.tab
        } else if island.side == self.tabs.side() {
            palette.chosen
        } else {
            palette.chosen_unfocused
        };
        let mut told = viewport.describes.then(|| {
            let name = self.word("Open Files", "Geöffnete Dateien");
            let area = Rect {
                x: 0.0,
                y: 0.0,
                width,
                height: bar,
            };
            Part::new(Role::TabList, name, area)
        });
        for (place, &(left, right)) in edges.iter().enumerate() {
            let (left, right) = (left - scrolled, right - scrolled);
            if right <= 0.0 || left >= width {
                continue;
            }
            let index = start + place;
            let active = Some(index) == shown;
            let ground = if active {
                Some(of_shown)
            } else {
                let is_under_pointer = self.pointer.is_on(Spot::Tab(index));
                is_under_pointer.then_some(palette.hover)
            };
            if let Some(color) = ground {
                let area = Rect {
                    x: left,
                    y: (chrome.air / 2.0).round(),
                    width: right - left,
                    height: bar - 2.0 * (chrome.air / 2.0).round(),
                };
                layer.quads.push(Quad::round(area, color, chrome.corner));
            }
            let tab = &self.tabs[index];
            let (outside, failed, modified) = {
                let doc = tab.doc();
                (doc.outside, doc.is_stuck(), doc.view.modified)
            };
            if let Some(told) = &mut told {
                // What the colour of the name and the point beside it say.
                let (english, german) = match outside {
                    Some(Outside::Changed) => ("changed on disk", "auf dem Datenträger geändert"),
                    Some(Outside::Gone) => ("deleted", "gelöscht"),
                    None if failed => ("could not be saved", "konnte nicht gespeichert werden"),
                    None if modified => ("unsaved", "nicht gespeichert"),
                    None => ("", ""),
                };
                let area = Rect {
                    x: left,
                    y: 0.0,
                    width: right - left,
                    height: bar,
                };
                let cross = Rect {
                    x: right - 2.5 * cell,
                    width: 2.5 * cell,
                    ..area
                };
                let close = Part::new(Role::Button, self.word("Close", "Schließen"), cross);
                let close = close.unnamed(self.keys_of(Command::CloseTab));
                let own = Part::new(Role::Tab, tab.name(self.language), area);
                let own = own.keyed(tab.id).about(self.word(english, german));
                let own = own.placed(place, edges.len()).selected(active);
                told.parts.push(own.with([close]));
            }
            let color = match outside {
                Some(Outside::Changed) => palette.changed,
                Some(Outside::Gone) => palette.dim,
                None if failed => palette.failed,
                None if active => palette.name,
                None => palette.secondary,
            };
            let name = tab.name(self.language);
            layer.icons.push(Mark {
                icon: tab.icon(&name),
                x: (left + cell).round(),
                y: ((bar - chrome.icon) / 2.0).round(),
                size: chrome.icon,
                color,
            });
            let start = left + cell + beside_icon(viewport);
            if outside == Some(Outside::Gone) {
                let strike = Rect {
                    x: start,
                    y: (baseline - font.ascent + font.line_height / 2.0).round(),
                    width: label::width(&font, &name) * cell,
                    height: line,
                };
                layer.quads.push(Quad::new(strike, palette.dim));
            }
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                &name,
                start,
                baseline,
                color,
                f32::MAX,
            );
            layer.glyphs.push(Glyph {
                character: if modified { UNSAVED } else { CLOSE },
                x: right - 2.0 * cell,
                baseline,
                color: palette.dim,
            });
        }
        layer.parts.extend(told);
        frame.layers.push(layer);
        if let Some(starter) = self.starter_beside_tabs(island) {
            self.draw_starter(&starter, viewport, frame);
        }
        self.draw_preview_buttons(island, frame);
    }

    /// The tab at the point `(x, y)` of the window `viewport`.
    pub(super) fn tab_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<usize> {
        let island = self.island_at(x, viewport);
        if x < island.left || !(0.0..Self::bar_height(viewport)).contains(&y) {
            return None;
        }
        if x - island.left >= self.tabs_width(&island) {
            return None;
        }
        let x = x - island.left + self.tabs_scrolled(island.side);
        let edges = self.tab_edges(&island);
        let place = { edges.iter() }.position(|&(left, right)| (left..right).contains(&x));
        place.map(|place| self.tabs.of(island.side).start + place)
    }

    /// A press of the main button at the point `(x, y)` of the window
    /// `viewport`, over the tab bar: on a tab's cross it closes the tab,
    /// elsewhere on a tab it activates and holds it. Returns whether the
    /// window changed.
    pub(super) fn click_tabs(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if let Some((island, mode)) = self.preview_button_at((x, y), viewport) {
            let shown = self.tabs.shown(island.side);
            let changed = shown.is_some_and(|shown| shown != self.tabs.active_index());
            if let Some(shown) = shown {
                self.choose_tab(shown);
            }
            return self.show_mode(mode, viewport) | changed;
        }
        let Some(index) = self.tab_at(x, y, viewport) else {
            return false;
        };
        let island = self.island(self.tabs.side_of(index), viewport);
        let place = index - self.tabs.of(island.side).start;
        let (_, right) = self.tab_edges(&island)[place];
        let from_right = island.left + right - self.tabs_scrolled(island.side) - x;
        if from_right <= 2.5 * viewport.interface.cell_width {
            return self.close(index, platform);
        }
        let changed = index != self.tabs.active_index() || self.keys != Keys::Text;
        self.choose_tab(index);
        self.pointer.held = Some(Held::Tab(HeldTab {
            id: self.tabs[index].id,
            beyond: None,
            from: (x, y),
            over: None,
        }));
        changed
    }

    /// Moves the tab `held` with the pointer to the point `at` of the window: it
    /// changes places with each neighbour whose middle the pointer has passed,
    /// so that it never goes back and forth between two of different widths.
    /// Beyond an end of the row it goes on by itself. Over a place for it on
    /// the other side of the text the row stays as it is, and the name of the
    /// tab goes along with the pointer. Returns whether the window changed.
    pub(super) fn drag_tab(
        &mut self,
        held: HeldTab,
        at: (f32, f32),
        now: Instant,
        viewport: &Viewport,
    ) -> bool {
        let Some(index) = self.place_of_tab(held.id) else {
            return false;
        };
        // A press that slips a little takes no tab away.
        let way = f32::hypot(at.0 - held.from.0, at.1 - held.from.1);
        let is_away = way >= Self::bar_height(viewport) / 2.0;
        let lands = |at: &(f32, f32)| self.landing(index, *at, viewport).is_some();
        let over = Some(at).filter(|at| is_away && lands(at));
        let was_over = held.over.is_some();
        let held = HeldTab { over, ..held };
        if over.is_some() {
            let held = HeldTab {
                beyond: None,
                ..held
            };
            self.pointer.held = Some(Held::Tab(held));
            return true;
        }
        let (x, _) = at;
        let island = self.island(self.tabs.side_of(index), viewport);
        let width = self.tabs_width(&island);
        let x = x - island.left;
        let middle = |(left, right): (f32, f32)| f32::midpoint(left, right);
        let mut moved = was_over;
        for _ in self.tabs.of(island.side) {
            let edges = self.tab_edges(&island);
            self.settle_tabs(&island, &edges);
            let Some(index) = self.place_of_tab(held.id) else {
                break;
            };
            let place = index - self.tabs.of(island.side).start;
            let at = x.clamp(0.0, width) + self.tabs_scrolled(island.side);
            let next = edges.get(place + 1).copied().map(middle);
            let previous = place.checked_sub(1).map(|place| middle(edges[place]));
            let forward = if next.is_some_and(|next| at > next) {
                true
            } else if previous.is_some_and(|previous| at < previous) {
                false
            } else {
                break;
            };
            moved |= self.step_tab(held.id, forward);
        }
        // The outermost pixels are beyond the end, because in a window that
        // fills the screen the pointer goes no further.
        let forward = if x >= width - 1.0 {
            Some(true)
        } else {
            (x < 1.0).then_some(false)
        };
        let beyond = forward.map(|forward| match held.beyond {
            Some((before, due)) if before == forward => (forward, due),
            _ => (forward, now + PACE),
        });
        let held = HeldTab { beyond, ..held };
        self.pointer.held = Some(Held::Tab(held));
        // A timer can wait long behind the moves of the pointer.
        self.drag_tab_on(held, now) || moved
    }

    /// Has the tab `held`, whose pointer is beyond an end of the row, go on
    /// to the next place there when it is time; returns whether it did.
    pub(super) fn drag_tab_on(&mut self, held: HeldTab, now: Instant) -> bool {
        let Some((forward, _)) = held.beyond.filter(|(_, due)| *due <= now) else {
            return false;
        };
        let moved = self.step_tab(held.id, forward);
        // At the end of the row there is nothing left to wait for.
        let beyond = moved.then_some((forward, now + PACE));
        self.pointer.held = Some(Held::Tab(HeldTab { beyond, ..held }));
        moved
    }

    /// The place of the tab numbered `id` among all of them.
    pub(super) fn place_of_tab(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// How many tabs in the row of `island` lie left of `x` with their middles.
    pub(super) fn place_in_row(&self, island: &Island, x: f32) -> usize {
        let at = x - island.left + self.tabs_scrolled(island.side);
        let edges = self.tab_edges(island);
        let is_before = |(left, right): &&(f32, f32)| (left + right) / 2.0 < at;
        edges.iter().take_while(is_before).count()
    }

    /// Has the tab numbered `id` change places with its neighbour, the next
    /// one or, without `forward`, the one before; returns whether there is
    /// one.
    fn step_tab(&mut self, id: u64, forward: bool) -> bool {
        let Some(index) = self.place_of_tab(id) else {
            return false;
        };
        let other = if forward {
            Some(index + 1)
        } else {
            index.checked_sub(1)
        };
        let side = self.tabs.side_of(index);
        let row = self.tabs.of(side);
        let Some(other) = other.filter(|other| row.contains(other)) else {
            return false;
        };
        self.tabs.swap(index, other);
        self.tabs.row_mut(side).reveals = true;
        true
    }

    /// The middle button at the point `(x, y)` of the window: it closes the tab
    /// there, whichever is active. Returns whether it did.
    pub(super) fn close_tab_at(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.tab_at(x, y, viewport)
            .is_some_and(|index| self.close(index, platform))
    }

    /// How far the row of tabs of `side` is scrolled, in whole pixels, as it is
    /// drawn.
    const fn tabs_scrolled(&self, side: Side) -> f32 {
        self.tabs.row(side).scroll.round()
    }

    /// Scrolls the row of tabs of `island` by a turn of the wheel or a move of
    /// the fingers, down or to the right to its end, as far as the text would
    /// go. Returns whether it moved.
    pub(super) fn scroll_tabs(&mut self, wheel: &Wheel, island: &Island) -> bool {
        let width = self.tabs_width(island);
        let gap = island.viewport.chrome.gap;
        let limit = Self::tab_scroll_limit(&self.tab_edges(island), width, gap);
        let line = island.viewport.interface.line_height;
        let page = crate::scroll::count(width / line);
        let lines = wheel.rows(page, line) + wheel.sideways(page, line);
        let row = self.tabs.row_mut(island.side);
        let scroll = (row.scroll + lines * line).clamp(0.0, limit);
        let changed = scroll != row.scroll;
        row.scroll = scroll;
        changed
    }
}
