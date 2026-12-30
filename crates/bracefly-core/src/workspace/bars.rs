//! The scroll bars: thin ones that lie over the edge of what they scroll and take no room
//! from it. The text, the tree, what lies below the text and the lists have one at the
//! right, and the text has one at the bottom when a line is wider than the window. They
//! show while the pointer is over what they scroll, and for a second after it was
//! scrolled or left. A thumb can be dragged, and a press beside it brings it there;
//! nothing else happens with such a press, so the keys, the cursor and an open list stay
//! as they are.
//!
//! Drawing a bar, finding it under the pointer and dragging its thumb go by
//! the same numbers: the strip where it lies and its [`Extent`].

use std::time::{Duration, Instant};

use super::Workspace;
use super::fields::contains;
use super::page::{Page, Way};
use super::pointer::Held;
use super::preview::Mode;
use super::sides::{Island, Side};
use crate::frame::{Layer, Quad, Rect, Viewport};
use crate::scroll::{Extent, Offset};
use crate::view::Scroll;

/// How long a bar still shows after its part was scrolled or left.
#[cfg(not(test))]
const LINGER: Duration = Duration::from_secs(1);
/// Longer under test than a test runs, so that a bar goes only where the test
/// has its time run out, however busy the machine is.
#[cfg(test)]
const LINGER: Duration = Duration::from_hours(1);
/// The width of the strip where a press is for the bar, that of the thumb,
/// its distance from the edge and its least length, in pixels at 100 %.
const STRIP: f32 = 12.0;
const THUMB: f32 = 6.0;
const GAP: f32 = 3.0;
const LEAST: f32 = 24.0;

/// A scroll bar, named after what it scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bar {
    /// The list of the box at the top.
    Chooser,
    /// The list of the open dialog.
    Dialog,
    /// The list of what a search field had before.
    Recall,
    /// The list of the words that complete what is typed.
    Completion,
    /// The list of what lies below the text.
    Lower,
    /// The file tree.
    Tree,
    /// The files and the commits in the view of the changes.
    Changes,
    Commits,
    /// The text of a side, up and down.
    Down(Side),
    /// The same sideways.
    Across(Side),
    /// The list at the left edge of a page on a side.
    Beside(Side),
    /// The preview of a text on a side.
    Preview(Side),
}

/// How many bars there are.
const COUNT: usize = 16;

impl Bar {
    /// Its place among all of them.
    const fn index(self) -> usize {
        match self {
            Self::Chooser => 0,
            Self::Recall => 1,
            Self::Completion => 2,
            Self::Lower => 3,
            Self::Tree => 4,
            Self::Down(side) => 5 + side as usize,
            Self::Across(side) => 7 + side as usize,
            Self::Beside(side) => 9 + side as usize,
            Self::Preview(side) => 11 + side as usize,
            Self::Changes => 13,
            Self::Commits => 14,
            Self::Dialog => 15,
        }
    }

    /// The part of the window that it scrolls.
    pub(super) const fn part(self) -> Part {
        match self {
            Self::Chooser => Part::Chooser,
            Self::Dialog => Part::Dialog,
            Self::Recall => Part::Recall,
            Self::Completion => Part::Completion,
            Self::Lower => Part::Lower,
            Self::Tree => Part::Tree,
            Self::Changes | Self::Commits => Part::Changes,
            Self::Down(side) | Self::Across(side) => Part::Text(side),
            Self::Beside(side) => Part::Beside(side),
            Self::Preview(side) => Part::Preview(side),
        }
    }
}

/// A part of the window that has bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Chooser,
    Dialog,
    Recall,
    Completion,
    Lower,
    Tree,
    Changes,
    Text(Side),
    Beside(Side),
    Preview(Side),
}

impl Part {
    /// Its bars.
    const fn bars(self) -> &'static [Bar] {
        match self {
            Self::Chooser => &[Bar::Chooser],
            Self::Dialog => &[Bar::Dialog],
            Self::Recall => &[Bar::Recall],
            Self::Completion => &[Bar::Completion],
            Self::Lower => &[Bar::Lower],
            Self::Tree => &[Bar::Tree],
            Self::Changes => &[Bar::Changes, Bar::Commits],
            Self::Text(Side::Left) => &[Bar::Down(Side::Left), Bar::Across(Side::Left)],
            Self::Text(Side::Right) => &[Bar::Down(Side::Right), Bar::Across(Side::Right)],
            Self::Beside(Side::Left) => &[Bar::Beside(Side::Left)],
            Self::Beside(Side::Right) => &[Bar::Beside(Side::Right)],
            Self::Preview(Side::Left) => &[Bar::Preview(Side::Left)],
            Self::Preview(Side::Right) => &[Bar::Preview(Side::Right)],
        }
    }
}

/// How far each part is scrolled, in the order of [`Bar::index`] and a list as
/// a text of as many lines, with a number that tells one text from another;
/// `None` where a part does not show.
pub(super) type Scrolled = [Option<(u64, Scroll)>; COUNT];

/// Which bars show.
#[derive(Debug, Default)]
pub(super) struct Bars {
    /// The part under the pointer.
    over: Option<Part>,
    /// The bar under the pointer.
    on: Option<Bar>,
    /// Until when each bar shows without the pointer, in the order of
    /// [`Bar::index`].
    until: [Option<Instant>; COUNT],
}

impl Bars {
    /// Notes that the pointer is over the part `over` and the bar `on` now.
    /// The bars of the part that it left show for a while longer. Returns
    /// whether anything changed.
    pub(super) fn enter(&mut self, over: Option<Part>, on: Option<Bar>, now: Instant) -> bool {
        if (over, on) == (self.over, self.on) {
            return false;
        }
        if let Some(left) = self.over.filter(|left| Some(*left) != over) {
            for bar in left.bars() {
                self.until[bar.index()] = Some(now + LINGER);
            }
        }
        (self.over, self.on) = (over, on);
        true
    }

    /// Has the bars show whose parts were scrolled between `before` and
    /// `after`; another text is not a scrolled one.
    pub(super) fn scrolled(&mut self, before: &Scrolled, after: &Scrolled, now: Instant) {
        for ((before, after), until) in before.iter().zip(after).zip(&mut self.until) {
            if let (Some((old, from)), Some((new, to))) = (before, after)
                && old == new
                && from != to
            {
                *until = Some(now + LINGER);
            }
        }
    }

    /// Hides the bars whose time has run out; returns whether there were
    /// any.
    pub(super) fn expire(&mut self, now: Instant) -> bool {
        let mut any = false;
        for until in &mut self.until {
            if until.is_some_and(|until| until <= now) {
                *until = None;
                any = true;
            }
        }
        any
    }

    /// How long it takes from `now` until the time of a bar runs out.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        let ends = self.until.iter().flatten();
        ends.min().map(|end| end.saturating_duration_since(now))
    }

    /// Whether `bar` shows.
    fn shows(&self, bar: Bar) -> bool {
        self.over == Some(bar.part()) || self.until[bar.index()].is_some()
    }

    /// Lets the time of every bar run out.
    #[cfg(test)]
    pub(super) fn run_out(&mut self) {
        for until in self.until.iter_mut().flatten() {
            *until = Instant::now();
        }
    }
}

/// Where a bar lies in the window and what it shows.
#[derive(Clone, Copy, Debug)]
struct Track {
    /// The strip along the edge, in physical pixels.
    strip: Rect,
    /// Whether it lies at the bottom and scrolls sideways.
    across: bool,
    extent: Extent,
    scale: f32,
}

impl Track {
    /// `pixels` at 100 % on this screen.
    fn scaled(&self, pixels: f32) -> f32 {
        (pixels * self.scale).round()
    }

    /// Where the way of the thumb starts and how long it is; a small gap at
    /// both ends of the strip stays free.
    fn way(&self) -> (f32, f32) {
        let gap = self.scaled(GAP);
        let (start, length) = if self.across {
            (self.strip.x, self.strip.width)
        } else {
            (self.strip.y, self.strip.height)
        };
        (start + gap, (length - 2.0 * gap).max(0.0))
    }

    /// Where the thumb starts and how long it is, along the bar.
    fn thumb(&self) -> (f32, f32) {
        let (start, length) = self.way();
        let (from, size) = self.extent.thumb(length, self.scaled(LEAST));
        (start + from, size)
    }

    /// The thumb in the window.
    fn thumb_rect(&self) -> Rect {
        let (start, size) = self.thumb();
        let (thick, gap) = (self.scaled(THUMB).max(1.0), self.scaled(GAP));
        if self.across {
            Rect {
                x: start,
                y: self.strip.y + self.strip.height - gap - thick,
                width: size,
                height: thick,
            }
        } else {
            Rect {
                x: self.strip.x + self.strip.width - gap - thick,
                y: start,
                width: thick,
                height: size,
            }
        }
    }
}

/// The thumb that the main button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Thumb {
    pub(super) bar: Bar,
    /// Where the pointer took it, in physical pixels along the bar.
    from: f32,
    /// Where it stood then.
    start: f64,
    /// Where it stands now, which can lie between two rows of a list.
    place: f64,
    /// How far it can go. This stays as it was when the thumb was taken, so
    /// that the thumb follows the pointer while the list grows.
    last: f64,
    /// How far a pixel of its way scrolls.
    per_pixel: f64,
}

/// A list with a bar: where its rows lie in the window and how far it is
/// scrolled.
pub(super) struct List {
    pub(super) rows: Rect,
    pub(super) extent: Option<Extent>,
}

/// The room that the bar takes from the rows of the boxes over the window,
/// whose texts reach the edge.
pub(super) fn strip_width(viewport: &Viewport) -> f32 {
    (STRIP * viewport.scale).round()
}

/// The part of a page that `bar` scrolls, and the side of that page.
const fn way_of(bar: Bar) -> Option<(Way, Side)> {
    match bar {
        Bar::Down(side) => Some((Way::Down, side)),
        Bar::Across(side) => Some((Way::Across, side)),
        Bar::Beside(side) => Some((Way::Beside, side)),
        _ => None,
    }
}

impl Workspace {
    /// How far each part is scrolled.
    pub(super) fn scrolled(&self) -> Scrolled {
        let row = |first: usize| (0, Scroll::at(first, 0));
        let text = |side| {
            let tab = self.tab_on(side)?;
            let scroll = match &tab.page {
                Some(Page::Settings(page)) => Scroll::of(page.scrolled().0, Offset::default()),
                Some(page @ (Page::Earlier(_) | Page::Request(_))) => {
                    let page = match page {
                        Page::Request(own) => own.files(),
                        Page::Earlier(own) => own,
                        Page::Settings(_) | Page::News(_) => return None,
                    };
                    let (down, across, _) = page.scrolled();
                    Scroll::of(down, across)
                }
                // Its preview has a bar of its own.
                Some(Page::News(_)) => return None,
                None => tab.doc_mut().view_of(tab.id).scrolled(),
            };
            Some([(tab.id, scroll.down()), (tab.id, scroll.across())])
        };
        let beside = |side| {
            let tab = self.tab_on(side)?;
            let place = match tab.page.as_ref()? {
                Page::Settings(page) => page.scrolled().1,
                Page::Earlier(page) => Offset::at(page.scrolled().2),
                Page::Request(page) => Offset::to(f64::from(page.scrolled()), usize::MAX),
                Page::News(_) => return None,
            };
            Some((tab.id, Scroll::of(place, Offset::default())))
        };
        let [left, right] = [Side::Left, Side::Right].map(text);
        let [files, commits] = self.changes_scrolled();
        [
            self.chooser_first().map(row),
            self.recall_first().map(row),
            self.completion_first().map(row),
            self.lower_scroll(),
            self.tree
                .as_ref()
                .filter(|_| self.shows_files())
                .map(|tree| row(tree.first)),
            left.map(|[down, _]| down),
            right.map(|[down, _]| down),
            left.map(|[_, across]| across),
            right.map(|[_, across]| across),
            beside(Side::Left),
            beside(Side::Right),
            self.preview_scrolled(Side::Left),
            self.preview_scrolled(Side::Right),
            files,
            commits,
            self.dialog_first().map(row),
        ]
    }

    /// Where the active text lies in the window, and its own viewport; `None`
    /// without a tab or for a file that is not text.
    pub(super) fn text_area(&self, viewport: &Viewport) -> Option<(Rect, Viewport)> {
        self.text_area_on(&self.active_island(viewport))
    }

    /// The same for the text on `island`.
    pub(super) fn text_area_on(&self, island: &Island) -> Option<(Rect, Viewport)> {
        self.text_on(island.side)?;
        Some(self.parts_of(island).text)
    }

    /// Where the tab on `island` shows its text, or its page, in the window,
    /// and the viewport of that.
    pub(super) fn area_below_bars(&self, island: &Island) -> (Rect, Viewport) {
        let top = self.text_top(island);
        let text = Self::text_viewport(&island.viewport, top);
        let area = Rect {
            x: island.left,
            y: top,
            ..text.area()
        };
        (area, text)
    }

    /// The part of the window with bars at a point, that of the open box
    /// alone while there is one, because everything else waits behind it.
    pub(super) fn part_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Part> {
        if self.dialog.is_some() {
            let list = self.dialog_list(viewport)?;
            return contains(&list.rows, x, y).then_some(Part::Dialog);
        }
        if let Some(area) = self.chooser_area(viewport) {
            return contains(&area, x, y).then_some(Part::Chooser);
        }
        let island = self.island_at(x, viewport);
        let text = self.text_area_on(&island);
        let text = text.or_else(|| self.page_area_on(&island));
        let beside = self.page_part(Way::Beside, &island);
        let beside = beside.filter(|(_, extent)| extent.is_some());
        let areas = [
            (self.recall_area(viewport), Part::Recall),
            (self.completion_area(viewport), Part::Completion),
            (self.lower_area(viewport), Part::Lower),
            (
                self.tree_area(viewport),
                if self.changes.is_open {
                    Part::Changes
                } else {
                    Part::Tree
                },
            ),
            (beside.map(|(area, _)| area), Part::Beside(island.side)),
            (
                self.preview_area_on(&island).map(|(area, _)| area),
                Part::Preview(island.side),
            ),
            (text.map(|(area, _)| area), Part::Text(island.side)),
        ];
        areas
            .into_iter()
            .find(|(area, _)| area.is_some_and(|area| contains(&area, x, y)))
            .map(|(_, part)| part)
    }

    /// The bar at a point of the window; the edges of the tree and the panel
    /// go before those that end there.
    pub(super) fn bar_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Bar> {
        if self.edge_at(x, y, viewport).is_some() {
            return None;
        }
        let bars = self.part_at(x, y, viewport)?.bars();
        // What a bar scrolls is worth measuring only over its strip.
        bars.iter().copied().find(|bar| {
            self.strip(*bar, viewport)
                .is_some_and(|strip| contains(&strip, x, y))
                && self.extent(*bar, viewport).is_some()
        })
    }

    /// The list that `bar` scrolls; `None` for the text.
    fn list(&self, bar: Bar, viewport: &Viewport) -> Option<List> {
        match bar {
            Bar::Chooser => self.chooser_list(viewport),
            Bar::Dialog => self.dialog_list(viewport),
            Bar::Recall => self.recall_list(viewport),
            Bar::Completion => self.completion_list(viewport),
            Bar::Lower => self.lower_list(viewport),
            Bar::Tree => self.tree_list(viewport),
            Bar::Changes => self.changes_list(false, viewport),
            Bar::Commits => self.changes_list(true, viewport),
            Bar::Down(_) | Bar::Across(_) | Bar::Beside(_) | Bar::Preview(_) => None,
        }
    }

    /// Where the part of a page that `bar` scrolls lies, and how far it is; `None`
    /// without such a page.
    fn page_part_of(&self, bar: Bar, viewport: &Viewport) -> Option<(Rect, Option<Extent>)> {
        let (way, side) = way_of(bar)?;
        self.page_part(way, &self.island(side, viewport))
    }

    /// The strip where `bar` lies when there is anything to scroll.
    fn strip(&self, bar: Bar, viewport: &Viewport) -> Option<Rect> {
        let width = strip_width(viewport);
        if let Some((area, _)) = self.page_part_of(bar, viewport) {
            return Some(if matches!(bar, Bar::Across(_)) {
                Rect {
                    y: area.y + area.height - width,
                    width: (area.width - width).max(0.0),
                    height: width,
                    ..area
                }
            } else {
                Rect {
                    x: area.x + area.width - width,
                    width,
                    ..area
                }
            });
        }
        let rows = match bar {
            Bar::Chooser
            | Bar::Dialog
            | Bar::Recall
            | Bar::Completion
            | Bar::Lower
            | Bar::Tree
            | Bar::Changes
            | Bar::Commits => self.list(bar, viewport)?.rows,
            // A text that does not show has none.
            Bar::Down(side) | Bar::Across(side) if self.mode_on(side) == Mode::Preview => {
                return None;
            }
            Bar::Down(side) => self.text_area_on(&self.island(side, viewport))?.0,
            Bar::Preview(side) => self.preview_extent(side, viewport)?.0,
            Bar::Beside(_) => return None,
            Bar::Across(side) => {
                let (area, text) = self.text_area_on(&self.island(side, viewport))?;
                let tab = self.tab_on(side)?;
                let mut doc = tab.doc_mut();
                let view = doc.view_of(tab.id);
                // It starts with the text and leaves the corner to the bar
                // at the right.
                let left = view.text_left(&text);
                let corner = view.extent_down(&text).map_or(0.0, |_| width);
                return Some(Rect {
                    x: area.x + left,
                    y: area.y + area.height - width,
                    width: (area.width - left - corner).max(0.0),
                    height: width,
                });
            }
        };
        Some(Rect {
            x: rows.x + rows.width - width,
            width,
            ..rows
        })
    }

    /// What `bar` shows; `None` when nothing is out of sight.
    fn extent(&self, bar: Bar, viewport: &Viewport) -> Option<Extent> {
        if let Some((_, extent)) = self.page_part_of(bar, viewport) {
            return extent;
        }
        match bar {
            Bar::Chooser
            | Bar::Dialog
            | Bar::Recall
            | Bar::Completion
            | Bar::Lower
            | Bar::Tree
            | Bar::Changes
            | Bar::Commits => self.list(bar, viewport)?.extent,
            Bar::Beside(_) => None,
            Bar::Preview(side) => self.preview_extent(side, viewport)?.1,
            Bar::Down(side) | Bar::Across(side) => {
                let (_, text) = self.text_area_on(&self.island(side, viewport))?;
                let tab = self.tab_on(side)?;
                let mut doc = tab.doc_mut();
                let view = doc.view_of(tab.id);
                if bar == Bar::Down(side) {
                    view.extent_down(&text)
                } else {
                    view.extent_across(&text)
                }
            }
        }
    }

    /// Where `bar` lies and what it shows; `None` when nothing is out of
    /// sight.
    fn track(&self, bar: Bar, viewport: &Viewport) -> Option<Track> {
        let strip = self.strip(bar, viewport)?;
        let mut extent = self.extent(bar, viewport)?;
        if let Some(Held::Thumb(thumb)) = self.pointer.held
            && thumb.bar == bar
        {
            extent.last = thumb.last;
            extent.place = thumb.place;
        }
        Some(Track {
            strip,
            across: matches!(bar, Bar::Across(_)),
            extent,
            scale: viewport.scale,
        })
    }

    /// Takes the thumb of `bar` with a press at `x`, `y`; beside it, the
    /// thumb first comes to the pointer with its middle. Returns whether
    /// anything moved.
    pub(super) fn take_thumb(&mut self, bar: Bar, x: f32, y: f32, viewport: &Viewport) -> bool {
        let Some(track) = self.track(bar, viewport) else {
            return false;
        };
        let from = if track.across { x } else { y };
        let (start, length) = track.way();
        let (thumb, size) = track.thumb();
        let Extent { place, last, .. } = track.extent;
        let per_pixel = track.extent.per_pixel(length, track.scaled(LEAST));
        let place = if (thumb..thumb + size).contains(&from) {
            place
        } else {
            (f64::from(from - size / 2.0 - start) * per_pixel).clamp(0.0, last)
        };
        let thumb = Thumb {
            bar,
            from,
            start: place,
            place,
            last,
            per_pixel,
        };
        self.scroll_to_thumb(thumb, viewport)
    }

    /// Moves the held `thumb` with the pointer to `x`, `y`; returns whether
    /// anything moved.
    pub(super) fn drag_thumb(
        &mut self,
        thumb: Thumb,
        (x, y): (f32, f32),
        viewport: &Viewport,
    ) -> bool {
        let to = if matches!(thumb.bar, Bar::Across(_)) {
            x
        } else {
            y
        };
        let way = f64::from(to - thumb.from) * thumb.per_pixel;
        let place = (thumb.start + way).clamp(0.0, thumb.last);
        self.scroll_to_thumb(Thumb { place, ..thumb }, viewport)
    }

    /// Holds `thumb` where it stands and scrolls its part there. Where a
    /// pixel stands for a row or a cell or more, the text goes by whole ones,
    /// so that none is cut off for no reason.
    fn scroll_to_thumb(&mut self, thumb: Thumb, viewport: &Viewport) -> bool {
        let before = self.pointer.held.replace(Held::Thumb(thumb));
        let (place, whole) = (thumb.place, thumb.per_pixel >= 1.0);
        if let Some((way, side)) = way_of(thumb.bar)
            && let Some((_, view)) = self.page_area_on(&self.island(side, viewport))
        {
            let place = if whole { place.round() } else { place };
            let scrolled = self.scroll_page_to(way, place, side, &view);
            return scrolled || before != self.pointer.held;
        }
        let scrolled = match thumb.bar {
            Bar::Beside(_) => false,
            Bar::Preview(side) => self.scroll_preview_bar(side, place, viewport),
            Bar::Chooser => self.scroll_chooser_to(place, viewport),
            Bar::Dialog => self.scroll_dialog_to(place, viewport),
            Bar::Recall => self.scroll_recall_to(place, viewport),
            Bar::Completion => self.scroll_completion_to(place, viewport),
            Bar::Lower => self.scroll_lower_to(place, viewport),
            Bar::Tree => self.scroll_tree_to(place, viewport),
            Bar::Changes => self.scroll_changes_to(false, place, viewport),
            Bar::Commits => self.scroll_changes_to(true, place, viewport),
            Bar::Down(side) | Bar::Across(side) => {
                let text = self.text_area_on(&self.island(side, viewport));
                let text = text.map(|(_, text)| text);
                let tab = self.tab_on(side);
                text.zip(tab).is_some_and(|(text, tab)| {
                    let mut doc = tab.doc_mut();
                    let view = doc.view_of(tab.id);
                    if thumb.bar == Bar::Down(side) {
                        view.scroll_down_to(place, whole, &text)
                    } else {
                        let place = if whole { place.round() } else { place };
                        view.scroll_across_to(place, &text)
                    }
                })
            }
        };
        scrolled || before != self.pointer.held
    }

    /// Draws the thumb of `bar` into `layer`, while it shows.
    pub(super) fn draw_bar(&self, bar: Bar, viewport: &Viewport, layer: &mut Layer) {
        if !self.bars.shows(bar) {
            return;
        }
        let Some(track) = self.track(bar, viewport) else {
            return;
        };
        // The terminals can have a ground of their own.
        let palette = if bar == Bar::Lower && self.shows_terminal() {
            self.scheme(viewport).appearance().palette()
        } else {
            viewport.palette()
        };
        let rect = track.thumb_rect();
        let color = if self.bars.on == Some(bar) {
            palette.thumb_held
        } else {
            palette.thumb
        };
        let radius = rect.width.min(rect.height) / 2.0;
        layer.quads.push(Quad::round(rect, color, radius));
    }
}

#[cfg(test)]
mod tests;
