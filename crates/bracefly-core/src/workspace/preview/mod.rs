//! The preview of a text in Markdown: what the text says, laid out on a page in the
//! place of the text or beside it.
//!
//! It goes by the text and not by the file, so it follows every key. After each event
//! [`Workspace::follow_previews`] looks whether the text, the room for the page or the
//! look of the window is another one: a short text is read and laid out at once, a long
//! one on a thread, which leaves the window free. Where the text and the page stand
//! beside each other, the line at the top of the one stands at the top of the other,
//! whichever is scrolled.
//!
//! The description of a request and what is new with each version are pages that show in
//! this way alone.
//!
//! The page takes nothing from a network. An address opens in the browser, but only
//! when somebody presses it, and a way to a file opens that in a tab.

mod buttons;
mod draw;
mod layout;
mod shelf;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use self::layout::{Fonts, Laid};
use self::shelf::{Base, Shelf};
use super::document::{Shared, Tab};
use super::fields::contains;
use super::page::Page;
use super::pointer::Spot;
use super::sides::{Island, Side};
use super::slot::Slot;
use super::{Keys, Workspace};
use crate::frame::{Frame, Quad, Rect, Viewport};
use crate::lang;
use crate::markdown::{self, Block, Target};
use crate::pictures;
use crate::rope::Rope;
use crate::scroll::{Extent, Offset};
use crate::theme::Appearance;
use crate::ui::{Command, Event, Key, Language, MouseAction, Platform, Wheel};
use crate::view::Scroll;

/// The longest text that is read and laid out at once, which takes a millisecond or
/// two, the longest one that is laid out anew in a frame, for which there is no thread,
/// and the longest one that has a preview at all, in bytes.
const SHORT: usize = if cfg!(test) { 2 * 1024 } else { 64 * 1024 };
const IN_A_FRAME: usize = 1024 * 1024;
const LONGEST: usize = 4 * 1024 * 1024;
/// How wide text and preview are together at least when they stand beside each other,
/// in pixels at 100 %; otherwise the preview stands below the text.
const BESIDE: f32 = 620.0;
/// The height of a line of the page and the room that the page keeps around what it
/// brings into sight, in pixels of its measures.
const LINE: f32 = 24.0;
const AROUND: f32 = 12.0;
/// How many lines an arrow key scrolls.
const STEP: f32 = 2.0;

/// What shows of a text in Markdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    /// The text, as of every other file.
    #[default]
    Text,
    /// Both.
    Both,
    /// Its preview alone.
    Preview,
}

impl Mode {
    /// The one that the key brings next.
    const fn next(self) -> Self {
        match self {
            Self::Text => Self::Both,
            Self::Both => Self::Preview,
            Self::Preview => Self::Text,
        }
    }

    /// Its name in the session; none for the usual one.
    pub(super) const fn id(self) -> Option<&'static str> {
        match self {
            Self::Text => None,
            Self::Both => Some("both"),
            Self::Preview => Some("preview"),
        }
    }

    pub(super) fn from_id(id: &str) -> Self {
        let all = [Self::Both, Self::Preview];
        let mut all = all.into_iter();
        all.find(|mode| mode.id() == Some(id)).unwrap_or_default()
    }
}

/// What a page is laid out for.
#[derive(Clone, Debug)]
struct Wish {
    text: Rope,
    width: f32,
    fonts: Fonts,
    language: Language,
    is_dark: bool,
    /// Whether it is the page with what is new, which has cards.
    is_news: bool,
    /// The revision of what is known of the pictures, and that of the languages that
    /// the user describes, which code can be in.
    sizes: usize,
    languages: u64,
}

impl PartialEq for Wish {
    fn eq(&self, other: &Self) -> bool {
        let look = |own: &Self| {
            (
                own.width.to_bits(),
                own.language,
                (own.is_dark, own.is_news),
                own.sizes,
                own.languages,
            )
        };
        self.text.is_same(&other.text) && look(self) == look(other) && self.fonts == other.fonts
    }
}

/// A place that the page is to go to once it is laid out.
#[derive(Clone, Debug, PartialEq)]
enum Wanted {
    /// Where the line at the top of the text stands.
    Text,
    /// Where this line of the text stands, in lines and parts of one.
    Line(f64),
    /// What has this name.
    Name(String),
}

/// What the page went by when it was scrolled last: the place of the text in its
/// window and its cursor, and how large both are.
type Seen = (Scroll, usize, (u32, u32), (u32, u32));

/// The blocks of a text and their places.
type Made = (Arc<Vec<Block>>, Laid);

/// The preview of the text in a tab.
#[derive(Debug, Default)]
pub(super) struct Preview {
    pub(super) mode: Mode,
    /// The blocks, with the text that they are of.
    blocks: Option<(Rope, Arc<Vec<Block>>)>,
    laid: Option<(Wish, Laid)>,
    /// The page that a thread lays out.
    work: Option<(Wish, Slot<Made>)>,
    /// How far the page is scrolled, in whole physical pixels, and the part of one that
    /// it would be further: fingers can turn by less than a pixel at a time.
    scroll: f32,
    rest: f32,
    wanted: Option<Wanted>,
    seen: Option<Seen>,
    /// The text and its cursor while the preview shows alone: when only the cursor is
    /// another one, somebody went to a place in the text.
    alone: Option<(Rope, usize)>,
    /// The link that the keys are at.
    chosen: Option<usize>,
    pictures: Shelf,
}

/// Reads `text`, unless its `blocks` are known, and lays it out.
fn made(wish: &Wish, blocks: Option<Arc<Vec<Block>>>, sizes: &layout::Sizes) -> Made {
    let blocks = blocks.unwrap_or_else(|| {
        let text = wish.text.slice_to_string(0..wish.text.len_bytes());
        Arc::new(markdown::read(&text))
    });
    let look = (wish.language, wish.is_dark);
    let of = if wish.is_news {
        Laid::of_news
    } else {
        Laid::of
    };
    let laid = of(&blocks, wish.fonts, wish.width, sizes, look);
    (blocks, laid)
}

/// Where the page `laid` of `wish` has what links call `name`: a heading, a tag of HTML
/// with that name, or its start.
fn place_named(name: &str, wish: &Wish, laid: &Laid) -> Option<f32> {
    if name.is_empty() {
        return Some(0.0);
    }
    let tag = || {
        let text = wish.text.slice_to_string(0..wish.text.len_bytes());
        #[expect(clippy::cast_precision_loss, reason = "far below 2^52")]
        let line = markdown::line_of(&text, name)? as f64;
        Some(laid.height_of(line))
    };
    let start = || name.eq_ignore_ascii_case("top").then_some(0.0);
    laid.heading(name).or_else(tag).or_else(start)
}

impl Preview {
    /// The place of the text at the top while the preview shows alone, in lines and
    /// parts of one.
    fn line_at_top(&self) -> Option<f64> {
        let laid = self.laid.as_ref().filter(|_| self.mode == Mode::Preview);
        laid.map(|(_, laid)| laid.line_at(self.scroll))
    }

    /// The line at the top while the preview shows alone.
    pub(super) fn first_line(&self) -> Option<usize> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a line of a text"
        )]
        self.line_at_top().map(|line| line as usize)
    }

    /// Whether it holds anything that takes memory.
    const fn holds(&self) -> bool {
        self.laid.is_some() || self.blocks.is_some() || self.work.is_some()
    }

    /// Lets go of all but what shows.
    fn let_go(&mut self) {
        *self = Self {
            mode: self.mode,
            wanted: self.wanted.take(),
            ..Self::default()
        };
    }

    /// Shows `mode` from now on. The page goes to where the text stands.
    fn set(&mut self, mode: Mode) {
        self.mode = mode;
        self.seen = None;
        self.alone = None;
        self.chosen = None;
    }

    /// Whether a look at the files of its pictures was begun.
    #[cfg(test)]
    pub(super) fn looked_for_pictures(&self) -> bool {
        self.pictures.has_looked()
    }

    /// How far a page in a window `height` pixels high can be scrolled.
    fn last(&self, height: f32) -> f32 {
        let laid = self.laid.as_ref();
        laid.map_or(0.0, |(_, laid)| (laid.height - height).max(0.0))
    }

    /// Scrolls to `place`, as far as the page goes; returns whether it moved.
    fn scroll_to(&mut self, place: f32, height: f32) -> bool {
        let place = place.clamp(0.0, self.last(height));
        let whole = place.round();
        let moved = (whole - self.scroll).abs() > 0.0;
        (self.scroll, self.rest) = (whole, place - whole);
        moved
    }

    /// Goes by `wish` with what is known of the pictures; returns whether the page is
    /// another one. A long text goes to a thread where there is a `platform`.
    fn follow(&mut self, wish: &Wish, platform: Option<&mut (dyn Platform + '_)>) -> bool {
        let mut changed = false;
        if let Some(made) = self.work.as_ref().and_then(|(_, slot)| slot.take())
            && let Some((wish, _)) = self.work.take()
        {
            self.keep(wish, made);
            changed = true;
        }
        if self.laid.as_ref().is_some_and(|(own, _)| own == wish) {
            return changed;
        }
        let known = self.blocks.as_ref();
        let known = known.filter(|(text, _)| text.is_same(&wish.text));
        let blocks = known.map(|(_, blocks)| Arc::clone(blocks));
        let length = wish.text.len_bytes();
        let most = match (&blocks, &platform) {
            (Some(_), None) => IN_A_FRAME,
            // Only laying it out takes half as long.
            (Some(_), Some(_)) => 2 * SHORT,
            (None, _) => SHORT,
        };
        if length <= most {
            let made = made(wish, blocks, &self.pictures.sizes);
            self.work = None;
            self.keep(wish.clone(), made);
            return true;
        }
        if let Some(platform) = platform
            && self.work.is_none()
        {
            let (own, sizes) = (wish.clone(), self.pictures.sizes.clone());
            let work = move || made(&own, blocks, &sizes);
            let slot = Slot::of(Event::Previewed, platform, work);
            self.work = Some((wish.clone(), slot));
        }
        changed
    }

    /// Shows what was `made` for `wish`, with the same line of the text at the top.
    fn keep(&mut self, wish: Wish, (blocks, laid): Made) {
        if let Some((_, before)) = &self.laid
            && self.wanted.is_none()
            && self.scroll > 0.0
        {
            self.wanted = Some(Wanted::Line(before.line_at(self.scroll)));
        }
        if laid.links.len() <= self.chosen.unwrap_or(0) {
            self.chosen = None;
        }
        self.pictures.page_changed(&laid);
        self.blocks = Some((wish.text.clone(), blocks));
        self.laid = Some((wish, laid));
        self.seen = None;
    }
}

impl Workspace {
    /// Whether the text of tab `index` can show as a preview.
    pub(super) fn can_preview(&self, index: usize) -> bool {
        let Some(tab) = self.tabs.get(index).filter(|tab| tab.page.is_none()) else {
            return false;
        };
        let doc = tab.doc();
        doc.view.language() == lang::Language::Markdown && doc.view.text.len_bytes() <= LONGEST
    }

    /// What shows of the tab on `side`. A page with a text shows as a preview and in no
    /// other way.
    pub(super) fn mode_on(&self, side: Side) -> Mode {
        if self.text_of_page_on(side).is_some() {
            return Mode::Preview;
        }
        let index = self.tabs.shown(side);
        let index = index.filter(|index| self.can_preview(*index));
        index.map_or(Mode::Text, |index| self.tabs[index].preview.mode)
    }

    /// The text that the page on `side` shows: the description of a request, or what is
    /// new.
    fn text_of_page_on(&self, side: Side) -> Option<&Shared> {
        match self.page_on(side)? {
            Page::Request(page) => page.shown_text(),
            Page::News(text) => Some(text),
            Page::Settings(_) | Page::Earlier(_) => None,
        }
    }

    /// Whether the active tab shows its preview alone, so that nothing goes to its
    /// text.
    pub(super) fn is_text_hidden(&self) -> bool {
        self.mode_on(self.tabs.side()) == Mode::Preview
    }

    /// The parts that the text and its preview have of the island `island`, each with
    /// its own viewport, and the line between them. A preview alone has all of it, and
    /// so has the text then for whatever asks for its place.
    pub(super) fn parts_of(&self, island: &Island) -> Parts {
        let whole = self.area_below_bars(island);
        let mode = self.mode_on(island.side);
        if self.text_of_page_on(island.side).is_some() {
            return Parts {
                text: whole,
                line: None,
                preview: Some(self.comparison_on(island)),
            };
        }
        let has_text = self.text_on(island.side).is_some();
        if mode == Mode::Text || !has_text {
            return Parts {
                text: whole,
                line: None,
                preview: None,
            };
        }
        if mode == Mode::Preview {
            return Parts {
                text: whole,
                line: None,
                preview: Some(whole),
            };
        }
        let (area, view) = whole;
        let thin = view.scale.round().max(1.0);
        let is_beside = area.width >= (BESIDE * view.scale).round();
        let part = |x: f32, y: f32, width: f32, height: f32| {
            let own = Rect {
                x: area.x + x,
                y: area.y + y,
                width: width.max(0.0),
                height: height.max(0.0),
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a part of the window, never less than zero"
            )]
            let view = Viewport {
                width: own.width as u32,
                height: own.height as u32,
                ..view
            };
            (own, view)
        };
        let (text, line, preview) = if is_beside {
            let half = ((area.width - thin) / 2.0).round();
            let rest = area.width - half - thin;
            (
                part(0.0, 0.0, half, area.height),
                part(half, 0.0, thin, area.height).0,
                part(half + thin, 0.0, rest, area.height),
            )
        } else {
            let half = ((area.height - thin) / 2.0).round();
            let rest = area.height - half - thin;
            (
                part(0.0, 0.0, area.width, half),
                part(0.0, half, area.width, thin).0,
                part(0.0, half + thin, area.width, rest),
            )
        };
        Parts {
            text,
            line: Some(line),
            preview: Some(preview),
        }
    }

    /// Where the preview on `island` lies in the window, and its own viewport.
    pub(super) fn preview_area_on(&self, island: &Island) -> Option<(Rect, Viewport)> {
        self.parts_of(island).preview
    }

    /// The folder of the text in `tab`, and the one that its pictures have to lie in:
    /// that of the window when the text is in it.
    fn base_of(&self, tab: &Tab) -> Base {
        let path = tab.doc().view.path.clone();
        let folder = path.as_deref().and_then(Path::parent);
        let folder = folder.map_or_default(Path::to_path_buf);
        let root = self.tree.as_ref().map(|tree| tree.root.clone());
        let root = root.filter(|root| folder.starts_with(root));
        let root = root.unwrap_or_else(|| folder.clone());
        (folder, root)
    }

    /// Has the previews go by their texts and by the room that they have; runs after
    /// every event and, without a `platform`, before every frame. Returns whether one
    /// of them shows otherwise.
    pub(super) fn follow_previews(
        &mut self,
        viewport: &Viewport,
        mut platform: Option<&mut (dyn Platform + '_)>,
    ) -> bool {
        let mut changed = false;
        for side in self.tabs.sides() {
            let platform = platform.as_mut().map(|own| &mut **own as &mut dyn Platform);
            changed |= self.follow_preview(*side, viewport, platform);
        }
        changed
    }

    /// Whether a preview is laid out for another width or other letters than it has,
    /// because the window became another one without an event.
    pub(super) fn has_stale_preview(&self, viewport: &Viewport) -> bool {
        self.tabs.sides().iter().any(|side| {
            let area = self.preview_area_on(&self.island(*side, viewport));
            let laid = self.tab_on(*side).and_then(|tab| tab.preview.laid.as_ref());
            area.zip(laid).is_some_and(|((area, view), (wish, _))| {
                (area.width - wish.width).abs() > 0.0 || Fonts::of(&view) != wish.fonts
            })
        })
    }

    fn follow_preview(
        &mut self,
        side: Side,
        viewport: &Viewport,
        mut platform: Option<&mut (dyn Platform + '_)>,
    ) -> bool {
        let island = self.island(side, viewport);
        let Some(index) = self.tabs.shown(side) else {
            return false;
        };
        let parts = self.parts_of(&island);
        let Some((area, view)) = parts.preview else {
            let preview = &mut self.tabs[index].preview;
            if preview.holds() {
                preview.let_go();
            }
            return false;
        };
        if self.show_what_was_gone_to(index, &island) {
            // The text has a part of the island again.
            self.follow_preview(side, viewport, platform);
            return true;
        }
        let mut changed = false;
        let base = self.base_of(&self.tabs[index]);
        let language = self.language;
        let languages = self.languages_seen;
        let (_, text_view) = parts.text;
        // Somebody else wrote the description of a request, so it gets nothing of this
        // computer.
        let foreign = self.text_of_page_on(side).map(Rc::clone);
        let is_foreign = foreign.is_some();
        let is_news = matches!(self.page_on(side), Some(Page::News(_)));
        let tab = &mut self.tabs[index];
        let Tab {
            id, doc, preview, ..
        } = tab;
        let doc = foreign.unwrap_or_else(|| Rc::clone(doc));
        let mut doc = doc.borrow_mut();
        let text = doc.view_of(*id);
        changed |= preview.pictures.take(&base);
        let wish = Wish {
            text: text.text.clone(),
            width: area.width,
            fonts: Fonts::of(&view),
            language,
            is_dark: view.appearance == Appearance::Dark,
            is_news,
            sizes: preview.pictures.revision,
            languages,
        };
        let is_first = preview.laid.is_none();
        if is_first && preview.wanted.is_none() {
            preview.wanted = Some(Wanted::Text);
        }
        let own = platform.as_mut().map(|own| &mut **own as &mut dyn Platform);
        changed |= preview.follow(&wish, own);
        let height = area.height;
        let size = |view: &Viewport| (view.width, view.height);
        let before = preview.scroll;
        if let Some((own, laid)) = &preview.laid {
            let top = |line: f64| laid.height_of(line);
            let wanted = preview.wanted.take();
            let named = match &wanted {
                Some(Wanted::Name(name)) => place_named(name, own, laid),
                _ => None,
            };
            if let Some(place) = named.filter(|_| preview.mode == Mode::Both) {
                // The text goes there as well, and the page follows it as ever.
                text.stand_at_place(laid.line_at(place), &text_view);
            }
            let seen = (text.scrolled(), text.cursor, size(&view), size(&text_view));
            let place = match wanted {
                _ if named.is_some() && preview.mode == Mode::Preview => named,
                Some(Wanted::Line(line)) if preview.mode == Mode::Preview => Some(top(line)),
                Some(Wanted::Text) if preview.mode == Mode::Preview => {
                    Some(top(text.place_at_top(&text_view)))
                }
                _ if preview.mode == Mode::Both && preview.seen != Some(seen) => {
                    let place = top(text.place_at_top(&text_view));
                    let cursor = text.shows_cursor(&text_view).then(|| {
                        let line = text.text.byte_to_line(text.cursor);
                        #[expect(clippy::cast_precision_loss, reason = "far below 2^52")]
                        let line = line as f64;
                        (top(line), top(line + 1.0))
                    });
                    // What is being written stays in sight.
                    let around = wish.fonts.px(AROUND);
                    Some(cursor.map_or(place, |(from, to)| {
                        place.max((to + around - height).min((from - around).max(0.0)))
                    }))
                }
                _ => None,
            };
            let place = place.unwrap_or(preview.scroll + preview.rest);
            preview.scroll_to(place, height);
            preview.seen = Some(seen);
            preview.alone =
                (preview.mode == Mode::Preview).then(|| (text.text.clone(), text.cursor));
        }
        changed |= (preview.scroll - before).abs() > 0.0;
        if let Some(platform) = platform
            && let Some((_, laid)) = &preview.laid
            && !is_foreign
        {
            let near = (
                preview.scroll - height,
                2.0f32.mul_add(height, preview.scroll),
            );
            let followed = &self.followed;
            preview.pictures.ask(laid, near, &base, followed, platform);
        }
        changed
    }

    /// Shows the text of tab `index` on `island` as well while its preview shows alone
    /// and somebody went to a place in the text, by whatever way, or searches it;
    /// returns whether it does.
    fn show_what_was_gone_to(&mut self, index: usize, island: &Island) -> bool {
        let tab = &mut self.tabs[index];
        if tab.preview.mode != Mode::Preview {
            return false;
        }
        let was_moved = tab.preview.alone.as_ref().is_some_and(|(text, cursor)| {
            let mut doc = tab.doc.borrow_mut();
            let view = doc.view_of(tab.id);
            view.text.is_same(text) && view.cursor != *cursor
        });
        if !(was_moved || tab.bar.is_some()) {
            return false;
        }
        let line = tab.preview.line_at_top();
        tab.preview.set(Mode::Both);
        let (_, own) = self.parts_of(island).text;
        let tab = &self.tabs[index];
        let mut doc = tab.doc.borrow_mut();
        let view = doc.view_of(tab.id);
        if was_moved {
            // The place was brought into sight where the text had all of the island.
            view.reveal(&own);
        } else if let Some(line) = line {
            view.stand_at_place(line, &own);
        }
        true
    }

    /// The files of the folder may have changed, and pictures among them.
    pub(super) fn pictures_changed(&mut self) {
        for tab in self.tabs.iter_mut() {
            tab.preview.pictures.files_changed();
        }
    }

    /// Shows `mode` of the active tab. The line at the top stays there.
    pub(super) fn show_mode(&mut self, mode: Mode, viewport: &Viewport) -> bool {
        let index = self.tabs.active_index();
        if !self.can_preview(index) || self.tabs[index].preview.mode == mode {
            return false;
        }
        let (_, before) = self.parts_of(&self.active_island(viewport)).text;
        if mode == Mode::Preview && self.tabs[index].bar.is_some() {
            // The search is one of the text.
            self.close_search();
        }
        let tab = &mut self.tabs[index];
        let preview = &mut tab.preview;
        let line = preview.line_at_top().unwrap_or_else(|| {
            let mut doc = tab.doc.borrow_mut();
            doc.view_of(tab.id).place_at_top(&before)
        });
        let was_alone = preview.mode == Mode::Preview;
        preview.set(mode);
        preview.wanted = Some(Wanted::Line(line));
        if was_alone {
            let (_, text) = self.parts_of(&self.active_island(viewport)).text;
            let tab = &self.tabs[index];
            let mut doc = tab.doc.borrow_mut();
            doc.view_of(tab.id).stand_at_place(line, &text);
        }
        self.keys = Keys::Text;
        true
    }

    /// The command that goes on to the next of the three.
    pub(super) fn switch_preview(&mut self, viewport: &Viewport) -> bool {
        let mode = self.mode_on(self.tabs.side());
        self.show_mode(mode.next(), viewport)
    }

    /// Draws the preview on `island` into `part`, which counts from the top left corner
    /// of what lies below the bars, with the line between it and the text.
    pub(super) fn draw_preview(&self, island: &Island, part: &mut Frame) {
        let parts = self.parts_of(island);
        let (whole, _) = self.area_below_bars(island);
        let Some((area, view)) = parts.preview else {
            return;
        };
        let Some(tab) = self.tab_on(island.side) else {
            return;
        };
        let over = match self.pointer.spot() {
            Some(Spot::Link(side, link)) if side == island.side => Some(link),
            _ => None,
        };
        let has_keys = self.has_keys_on(island.side);
        let mut own = tab.preview.draw(&view, over, has_keys);
        for page in &mut own.parts {
            page.name = match self.page_on(island.side) {
                Some(Page::Request(_)) => self.word("Description", "Beschreibung"),
                Some(_) => tab.name(self.language),
                None => self.word("Preview", "Vorschau"),
            };
            // Beside its text it only shows what that has.
            if tab.preview.mode != Mode::Preview {
                page.lose_keys();
            }
        }
        super::shift(&mut own, area.x - whole.x, area.y - whole.y);
        part.join(own, None);
        if let Some(line) = parts.line {
            let line = Rect {
                x: line.x - whole.x,
                y: line.y - whole.y,
                ..line
            };
            part.quads.push(Quad::new(line, view.palette().border));
        }
    }

    /// Whether the point `(x, y)` of the window lies on the preview on `island`.
    pub(super) fn is_on_preview(&self, (x, y): (f32, f32), island: &Island) -> bool {
        let area = self.preview_area_on(island);
        area.is_some_and(|(area, _)| contains(&area, x, y))
    }

    /// The link of the preview on `island` at the point `(x, y)` of the window.
    pub(super) fn preview_link_at(&self, (x, y): (f32, f32), island: &Island) -> Option<usize> {
        let (area, _) = self.preview_area_on(island)?;
        if !contains(&area, x, y) {
            return None;
        }
        let preview = &self.tab_on(island.side)?.preview;
        let (_, laid) = preview.laid.as_ref()?;
        laid.link_at((x - area.x, y - area.y + preview.scroll))
    }

    /// Scrolls the preview on `side` to `place`, and the text beside it along; returns
    /// whether it moved.
    fn scroll_preview_to(&mut self, side: Side, place: f32, viewport: &Viewport) -> bool {
        let parts = self.parts_of(&self.island(side, viewport));
        let (Some((area, view)), Some(index)) = (parts.preview, self.tabs.shown(side)) else {
            return false;
        };
        let (_, text_view) = parts.text;
        let Tab {
            id, doc, preview, ..
        } = &mut self.tabs[index];
        if !preview.scroll_to(place, area.height) {
            return false;
        }
        if preview.mode == Mode::Both
            && let Some((_, laid)) = &preview.laid
        {
            let mut doc = doc.borrow_mut();
            let text = doc.view_of(*id);
            text.stand_at_place(laid.line_at(preview.scroll), &text_view);
            // The page stays where it was brought to.
            let size = |view: &Viewport| (view.width, view.height);
            preview.seen = Some((text.scrolled(), text.cursor, size(&view), size(&text_view)));
        }
        true
    }

    /// Scrolls it `by` pixels further.
    fn scroll_preview_by(&mut self, side: Side, by: f32, viewport: &Viewport) -> bool {
        let Some(tab) = self.tab_on(side) else {
            return false;
        };
        let place = tab.preview.scroll + tab.preview.rest + by;
        self.scroll_preview_to(side, place, viewport)
    }

    /// The wheel over the preview on `island` at the point `at` of the window; `None`
    /// beside it.
    pub(super) fn scroll_preview(
        &mut self,
        wheel: &Wheel,
        (x, y): (f32, f32),
        island: &Island,
        viewport: &Viewport,
    ) -> Option<bool> {
        let (area, view) = self.preview_area_on(island)?;
        if !contains(&area, x, y) {
            return None;
        }
        let line = Fonts::of(&view).px(LINE).max(1.0);
        let page = crate::scroll::count(area.height / line);
        let by = wheel.rows(page, line) * line;
        Some(self.scroll_preview_by(island.side, by, viewport))
    }

    /// Where the preview on `side` lies and how far it is, for its scroll bar.
    pub(super) fn preview_extent(
        &self,
        side: Side,
        viewport: &Viewport,
    ) -> Option<(Rect, Option<Extent>)> {
        let (area, _) = self.preview_area_on(&self.island(side, viewport))?;
        let preview = &self.tab_on(side)?.preview;
        let last = preview.last(area.height);
        let extent = (last > 0.0).then(|| Extent {
            shown: f64::from(area.height),
            place: f64::from(preview.scroll),
            last: f64::from(last),
        });
        Some((area, extent))
    }

    /// Scrolls it to `place` as its bar does.
    pub(super) fn scroll_preview_bar(
        &mut self,
        side: Side,
        place: f64,
        viewport: &Viewport,
    ) -> bool {
        #[expect(clippy::cast_possible_truncation, reason = "pixels of a page")]
        let place = place as f32;
        self.scroll_preview_to(side, place, viewport)
    }

    /// How far it is scrolled, as a text of as many lines as it has pixels.
    pub(super) fn preview_scrolled(&self, side: Side) -> Option<(u64, Scroll)> {
        let tab = self.tab_on(side)?;
        let is_shown = self.mode_on(side) != Mode::Text;
        let down = Offset::to(f64::from(tab.preview.scroll), usize::MAX);
        is_shown.then(|| (tab.id, Scroll::of(down, Offset::default())))
    }

    /// Hands `event` to the preview of the active tab: a press of the mouse on it and,
    /// while it shows alone, the keys and everything that is for a text. `None` for an
    /// event that is not the preview's, otherwise whether anything changed.
    pub(super) fn preview_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let island = self.active_island(viewport);
        if let Event::Mouse {
            action: MouseAction::Press { clicks, .. },
            x,
            y,
            ..
        } = *event
        {
            let (area, _) = self.preview_area_on(&island)?;
            if !contains(&area, x, y) {
                return None;
            }
            let had_keys = std::mem::replace(&mut self.keys, Keys::Text) == Keys::Text;
            // The second press of a double click lies on what the first one led to.
            let link = self.preview_link_at((x, y), &island);
            let link = link.filter(|_| clicks == 1);
            let tab = self.tabs.active_mut()?;
            let was_chosen = tab.preview.chosen.take().is_some();
            let followed = link.is_some_and(|link| self.follow_link(link, viewport, platform));
            return Some(followed || was_chosen || !had_keys);
        }
        if self.keys != Keys::Text || !self.is_text_hidden() {
            return None;
        }
        let side = island.side;
        match event {
            // A blank turns the page, and nothing else is typed into a text that does
            // not show.
            Event::Text(text) => {
                let height = self
                    .preview_area_on(&island)
                    .map_or(0.0, |(area, _)| area.height);
                let is_blank = text == " ";
                Some(is_blank && self.scroll_preview_by(side, 0.9 * height, viewport))
            }
            // On the page of a request these go through its files.
            Event::Key {
                key: Key::Up | Key::Down,
                ..
            } if self.request_on(side).is_some() => None,
            Event::Key { key, modifiers } => {
                self.preview_key(*key, modifiers.shift, viewport, platform)
            }
            Event::Command(command) => {
                let key = match command {
                    Command::ScrollPageUp => Key::PageUp,
                    Command::ScrollPageDown => Key::PageDown,
                    Command::ScrollToStart => Key::Home,
                    Command::ScrollToEnd => Key::End,
                    Command::IndentLines | Command::UnindentLines => Key::Tab,
                    _ => return None,
                };
                let is_back = *command == Command::UnindentLines;
                self.preview_key(key, is_back, viewport, platform)
            }
            _ => None,
        }
    }

    /// A key while the preview shows alone.
    fn preview_key(
        &mut self,
        key: Key,
        is_shift: bool,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let island = self.active_island(viewport);
        let side = island.side;
        let (height, line) = self
            .preview_area_on(&island)
            .map_or((0.0, 0.0), |(area, view)| {
                (area.height, Fonts::of(&view).px(LINE))
            });
        // A line of the page before stays.
        let page = (height - line).max(line);
        Some(match key {
            Key::Up => self.scroll_preview_by(side, -STEP * line, viewport),
            Key::Down => self.scroll_preview_by(side, STEP * line, viewport),
            Key::PageUp => self.scroll_preview_by(side, -page, viewport),
            Key::PageDown => self.scroll_preview_by(side, page, viewport),
            Key::Home => self.scroll_preview_to(side, 0.0, viewport),
            Key::End => self.scroll_preview_to(side, f32::MAX, viewport),
            Key::Tab => self.choose_link(!is_shift, viewport),
            Key::Enter => {
                let chosen = self.tabs.active().and_then(|tab| tab.preview.chosen);
                chosen.is_some_and(|link| self.follow_link(link, viewport, platform))
            }
            Key::Escape => {
                let tab = self.tabs.active_mut()?;
                if tab.preview.chosen.take().is_some() {
                    return Some(true);
                }
                return None;
            }
            _ => false,
        })
    }

    /// Goes with the keys to the next link, or to the one before, from what is in sight
    /// on; returns whether the window changed.
    fn choose_link(&mut self, forward: bool, viewport: &Viewport) -> bool {
        let island = self.active_island(viewport);
        let Some((area, _)) = self.preview_area_on(&island) else {
            return false;
        };
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        let preview = &mut tab.preview;
        let Some((_, laid)) = &preview.laid else {
            return false;
        };
        let count = laid.links.len();
        let chosen = match (preview.chosen, forward) {
            (Some(link), true) => link + 1,
            (Some(link), false) => link.checked_sub(1).unwrap_or(count),
            (None, true) => laid.link_beside(preview.scroll, true).unwrap_or(0),
            (None, false) => {
                let end = preview.scroll + area.height;
                laid.link_beside(end, false).unwrap_or(count)
            }
        };
        // Behind the last one comes the first one again.
        let chosen = match (chosen < count, forward, count) {
            (_, _, 0) => return false,
            (true, ..) => chosen,
            (false, true, _) => 0,
            (false, false, _) => count - 1,
        };
        preview.chosen = Some(chosen);
        let areas: Vec<Rect> = laid.areas_of(chosen).collect();
        let around = 2.0 * AROUND * viewport.scale;
        let from = areas.first().map_or(0.0, |area| area.y - around);
        let to = areas
            .last()
            .map_or(0.0, |area| area.y + area.height + around);
        if from < preview.scroll || to > preview.scroll + area.height {
            let place = if from < preview.scroll {
                from
            } else {
                (to - area.height).min(from)
            };
            preview.scroll_to(place, area.height);
        }
        true
    }

    /// Goes where the link `link` of the active preview leads: to a heading, to a file
    /// in a tab, or to an address in the browser. Returns whether the window changed.
    fn follow_link(
        &mut self,
        link: usize,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let laid = self.tabs.active().and_then(|tab| tab.preview.laid.as_ref());
        let target = laid.and_then(|(_, laid)| laid.links.get(link).cloned());
        let Some(target) = target else {
            return false;
        };
        if let Some(name) = target.strip_prefix('#') {
            let name = pictures::path_in(name);
            let place = laid.and_then(|(wish, laid)| place_named(&name, wish, laid));
            let side = self.tabs.side();
            return place.is_some_and(|place| self.scroll_preview_to(side, place, viewport));
        }
        if pictures::is_address(&target) {
            self.open_address(&target, platform);
            return false;
        }
        if self.text_of_page_on(self.tabs.side()).is_some() {
            // A way without a server means a page there and no file of this computer.
            return false;
        }
        self.open_linked(&target, platform)
    }

    /// Opens an address of the network in the browser, and one for a mail in the program
    /// for that. No other protocol starts anything.
    fn open_address(&self, target: &Target, platform: &mut dyn Platform) {
        let address = if target.starts_with("//") {
            format!("https:{target}")
        } else {
            target.to_string()
        };
        let scheme = address.split(':').next().unwrap_or_default();
        let is_known = ["https", "http", "mailto"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known));
        if !is_known {
            let refused = self.language.pick(
                "This type of link is not supported:",
                "Dieser Linktyp wird nicht unterstützt:",
            );
            platform.show_error(&format!("{refused} {address}"));
            return;
        }
        if let Err(error) = platform.open_address(&pictures::escaped(&address)) {
            let failed = self.language.pick(
                "The link could not be opened:",
                "Der Link konnte nicht geöffnet werden:",
            );
            platform.show_error(&error.after(&failed, self.language));
        }
    }

    /// Opens the file that a link names in a tab, which shows as much of it as this
    /// one, or the folder in the file manager.
    fn open_linked(&mut self, target: &str, platform: &mut dyn Platform) -> bool {
        let Some(tab) = self.tabs.active() else {
            return false;
        };
        let (mode, (folder, root)) = (tab.preview.mode, self.base_of(tab));
        let path = pictures::path_of(target, &folder, &root);
        if path
            .as_ref()
            .is_some_and(|path| !self.may_follow(path, platform))
        {
            return false;
        }
        let path = path.filter(|path| path.exists());
        let Some(path) = path else {
            let missing = self.language.pick(
                "The linked file was not found:",
                "Die verlinkte Datei wurde nicht gefunden:",
            );
            platform.show_error(&format!("{missing} {}", pictures::path_in(target)));
            return false;
        };
        if path.is_dir() {
            if let Err(error) = platform.show_folder(&path) {
                platform.show_error(&error.after(target, self.language));
            }
            return false;
        }
        let name = target
            .split_once('#')
            .map(|(_, name)| pictures::path_in(name));
        let was_there = self.is_open(&path);
        let opened = self.open_path(&path, platform);
        let index = self.tabs.active_index();
        if opened && self.can_preview(index) {
            let preview = &mut self.tabs[index].preview;
            if !was_there || preview.mode == Mode::Text {
                preview.set(mode);
            }
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                preview.wanted = Some(Wanted::Name(name));
            }
        }
        opened
    }

    /// Whether a tab shows the file at `path`.
    pub(super) fn is_open(&self, path: &Path) -> bool {
        let is_it = |own: &PathBuf| own == path;
        { self.tabs.iter() }.any(|tab| tab.doc().view.path.as_ref().is_some_and(is_it))
    }
}

/// The parts of an island below its bars.
#[derive(Clone, Copy, Debug)]
pub(super) struct Parts {
    /// Where the text lies, and its own viewport.
    pub(super) text: (Rect, Viewport),
    line: Option<Rect>,
    preview: Option<(Rect, Viewport)>,
}
