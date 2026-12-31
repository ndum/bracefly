//! The picture of a window: its islands with what lies on them, one after the other from the
//! ground up.

use super::bars::Bar;
use super::document::Tab;
use super::preview::Mode;
use super::sides::{Island, Side};
use crate::frame::{Caret, Fill, Frame, Glyph, Layer, Mark, Print, Quad, Rect, Viewport};
use crate::view::{Changes, Extras};

use super::Workspace;
/// The cells from the left edge to the text of a page that shows in the
/// place of a file's text.
pub(super) const INDENT: f32 = 4.0;

/// The corner of the islands in the window `window`, from which all places on
/// them count: right of the rail, and below the title bar or, without one of
/// the editor's own, with a gap to the edge.
pub(super) fn origin(window: &Viewport) -> (f32, f32) {
    let chrome = &window.chrome;
    let top = if chrome.title > 0.0 {
        chrome.title
    } else {
        chrome.gap
    };
    (chrome.rail, top)
}

/// Moves everything in `frame` right by `x` and down by `y` pixels.
pub(super) fn shift(frame: &mut Frame, x: f32, y: f32) {
    if (x, y) == (0.0, 0.0) {
        return;
    }
    let shift_rect = |rect: &mut Rect| {
        rect.x += x;
        rect.y += y;
    };
    let shift_caret = |caret: &mut Caret| {
        shift_rect(&mut caret.rect);
        caret.composed.iter_mut().for_each(shift_rect);
    };
    let shift_all =
        |quads: &mut [Quad], glyphs: &mut [Glyph], icons: &mut [Mark], prints: &mut [Print]| {
            for quad in quads {
                shift_rect(&mut quad.rect);
            }
            for glyph in glyphs {
                glyph.x += x;
                glyph.baseline += y;
            }
            for mark in icons {
                mark.x += x;
                mark.y += y;
            }
            for print in prints {
                print.x += x;
                print.y += y;
            }
        };
    for layer in frame.layers.iter_mut().chain([&mut frame.overlay]) {
        layer.clip.iter_mut().for_each(shift_rect);
        layer.caret.iter_mut().for_each(shift_caret);
        shift_all(
            &mut layer.quads,
            &mut layer.glyphs,
            &mut layer.icons,
            &mut layer.prints,
        );
        layer.parts.iter_mut().for_each(|part| part.shift((x, y)));
    }
    frame.parts.iter_mut().for_each(|part| part.shift((x, y)));
    frame.caret.iter_mut().for_each(shift_caret);
    shift_all(
        &mut frame.quads,
        &mut frame.glyphs,
        &mut frame.icons,
        &mut frame.prints,
    );
}

impl Workspace {
    /// Everything that the window shows.
    pub(super) fn frame_of(&mut self, window: &Viewport) -> Frame {
        let viewport = &self.islands(window);
        // The first frame comes before the first event.
        self.follow_readings();
        self.follow_wanted(viewport);
        self.follow_rows(viewport);
        self.settle_tree(viewport);
        self.follow_page(viewport);
        self.follow_previews(viewport, None);
        let islands: Vec<Island> = self.text_islands(viewport).collect();
        // Of two sides none draws over the other one.
        let is_cut = self.tabs.has_two();
        // The parts of the window are read in the order of these numbers.
        let [top, beside, left, right, below, status] = [1, 2, 3, 4, 5, 6];
        let mut parts: Vec<(Frame, Option<Rect>)> = { islands.iter() }
            .map(|island| {
                let mut part = self.draw_island(island);
                let is_left = island.side == Side::Left;
                part.rank_parts(if is_left { left } else { right });
                (part, is_cut.then(|| island.area()))
            })
            .collect();
        let mut lower = Frame::default();
        self.draw_lower(viewport, &mut lower);
        lower.rank_parts(below);
        shift(&mut lower, self.beside_tree(viewport), 0.0);
        parts.push((lower, None));
        // The grounds of the islands lie below everything on them, and their
        // corners are taken off at the end.
        let palette = viewport.palette();
        let areas = self.island_areas(viewport);
        let grounds = areas
            .iter()
            .map(|area| Quad::new(*area, palette.background));
        let mut frame = Frame {
            background: palette.frame,
            layers: vec![Layer {
                quads: grounds.collect(),
                ..Layer::default()
            }],
            ..Frame::default()
        };
        if self.changes.is_open {
            self.draw_changes(viewport, &mut frame);
        } else {
            self.draw_tree(viewport, &mut frame);
        }
        frame.rank_parts(beside);
        for (part, clip) in parts {
            frame.join(part, clip);
        }
        let corners = areas.into_iter().map(|area| {
            Quad::round(area, palette.frame, viewport.chrome.radius).filled(Fill::Corners)
        });
        frame.quads.extend(corners);
        self.draw_title(viewport, &mut frame);
        self.draw_rail(viewport, &mut frame);
        frame.rank_parts(top);
        self.draw_status(window, viewport, &mut frame);
        frame.rank_parts(status);
        self.draw_gap(viewport, &mut frame.overlay);
        // The bars lie above what they scroll, and those of the boxes above
        // the boxes.
        for Island { side, .. } in islands {
            for bar in [
                Bar::Down(side),
                Bar::Across(side),
                Bar::Beside(side),
                Bar::Preview(side),
            ] {
                self.draw_bar(bar, viewport, &mut frame.overlay);
            }
        }
        for bar in [Bar::Lower, Bar::Tree, Bar::Changes, Bar::Commits] {
            self.draw_bar(bar, viewport, &mut frame.overlay);
        }
        self.draw_parameters(viewport, &mut frame);
        self.draw_completion(viewport, &mut frame);
        self.draw_bar(Bar::Completion, viewport, &mut frame.overlay);
        self.draw_recall(viewport, &mut frame.overlay);
        self.draw_bar(Bar::Recall, viewport, &mut frame.overlay);
        self.draw_held_tab(viewport, &mut frame.overlay);
        self.draw_chooser(viewport, &mut frame.overlay);
        self.draw_bar(Bar::Chooser, viewport, &mut frame.overlay);
        self.draw_dialog(window, viewport, &mut frame);
        self.draw_bar(Bar::Dialog, viewport, &mut frame.overlay);
        self.draw_tip(window, viewport, &mut frame.overlay);
        let (x, y) = origin(window);
        shift(&mut frame, x, y);
        frame
    }

    /// Where the islands lie: the tree, what shows below the text, and the sides
    /// of the text.
    fn island_areas(&self, viewport: &Viewport) -> Vec<Rect> {
        let texts = self.text_islands(viewport).map(|island| island.area());
        let others = [self.tree_area(viewport), self.lower_area(viewport)];
        others.into_iter().flatten().chain(texts).collect()
    }

    /// Draws `island`: its tabs, the bars and the text or the page below them,
    /// which shows the marks of the search while its bar is open.
    fn draw_island(&mut self, island: &Island) -> Frame {
        let side = island.side;
        let bar = Self::bar_height(&island.viewport);
        let top = self.text_top(island);
        let whole = Self::text_viewport(&island.viewport, top);
        let page = self.draw_page(side, &whole);
        let page = page.or_else(|| self.missing_page(side, &whole));
        let (_, text) = self.parts_of(island).text;
        let is_hidden = self.mode_on(side) == Mode::Preview;
        // What a debugger adds to the lines of the text.
        let beside = self.beside(side);
        let index = self.tabs.shown(side);
        let is_quiet = side != self.tabs.side();
        let is_typed_in = !is_quiet && self.types_in_text();
        let composed = self.composition.clone().filter(|_| is_typed_in);
        let mut part = match (page, index.map(|index| &mut self.tabs[index])) {
            (Some(page), _) => page,
            (None, Some(_)) if is_hidden => Frame::default(),
            (None, Some(tab)) => {
                let Tab {
                    id,
                    doc,
                    bar: search_bar,
                    ..
                } = tab;
                let mut doc = doc.borrow_mut();
                let is_locked = doc.locked().is_some();
                let mut base = std::mem::take(&mut doc.base);
                let view = doc.view_of(*id);
                let marks = Self::search_marks(search_bar, view, &self.search);
                let changes = Changes {
                    places: base.places(&view.text),
                    hovered: self.pointer.change_on(side),
                };
                let extras = Extras {
                    marks: marks.as_ref(),
                    beside: beside.as_ref(),
                    changes: Some(changes),
                    is_quiet,
                    composed: composed.as_ref().filter(|_| !is_locked),
                };
                let mut frame =
                    view.frame_with(&text, extras, self.spare.pop().unwrap_or_default());
                doc.base = base;
                drop(doc);
                if let Some(mut part) = frame.parts.pop() {
                    part.name = tab.name(self.language);
                    let text = part.text.iter_mut();
                    text.for_each(|text| text.is_fixed = is_locked);
                    // The keys go to another part when another tab shows.
                    let part = part.keyed(("text", tab.id)).focused(is_typed_in);
                    frame.parts.push(part);
                }
                frame
            }
            (None, None) => Frame::default(),
        };
        if self.tabs.is_empty() {
            self.draw_start(&whole, &mut part);
        }
        self.draw_preview(island, &mut part);
        // Of two cursors only the one of the terminal takes the typing.
        if self.has_terminal_keys() {
            let palette = text.palette();
            let quads = part.layers.iter_mut().flat_map(|layer| &mut layer.quads);
            for quad in quads.filter(|quad| quad.color == palette.cursor) {
                quad.color = palette.dim;
            }
        }
        shift(&mut part, 0.0, top);
        self.draw_tabs(island, bar, &mut part);
        self.draw_notice(island, &mut part);
        self.draw_search(island, &mut part);
        shift(&mut part, island.left, 0.0);
        part
    }

    /// The part of the window `viewport` that the text has with its tabs and
    /// bars: right of the tree and above what lies below it.
    pub(super) fn right_viewport(&self, viewport: &Viewport) -> Viewport {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a tree narrower than the window"
        )]
        let left = self.beside_tree(viewport) as u32;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "lower than the window"
        )]
        let below = match self.lower_height(viewport) {
            height if height > 0.0 => (height + viewport.chrome.gap).ceil() as u32,
            _ => 0,
        };
        Viewport {
            width: viewport.width.saturating_sub(left),
            height: viewport.height.saturating_sub(below),
            ..*viewport
        }
    }
}
