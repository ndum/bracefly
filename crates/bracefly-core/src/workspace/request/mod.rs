//! The page of a request in a tab of its own: at the left what it is, how its checks and
//! its reviews stand, and which files it changes; at the right its description, or a file
//! as it was and as it is to be. One reads and checks it out here; whoever wants to
//! comment, to approve or to merge goes to the browser.
//!
//! The server says all of it but the files. Those come from Git, which fetches the commits
//! of the request without changing a branch, so both texts of a file are whole, and the
//! comparison is that of every other page ([`super::earlier`]).
//!
//! The description is a text of somebody else. It shows as every Markdown does, without
//! taking anything from the network or from the disk: no picture, and no way to a file.

mod side;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::dialog::Why;
use super::document::{Document, Shared, Tab};
use super::page::Way;
use super::repository::accounts::{Then, Trouble, account_at, branch_for};
use super::sides::{Island, Side};
use super::slot::Slot;
use super::{Keys, Workspace, earlier, page};
use crate::editorconfig::Properties;
use crate::file::{Lock, TextFile};
use crate::frame::{Frame, Rect, Viewport};
use crate::git::config::agreement;
use crate::git::fetched::{self, Fetched, Place};
use crate::git::hosts::{Project, Service};
use crate::git::service::{Details, Opened};
use crate::git::{Failure, Task};
use crate::lang;
use crate::rope::Rope;
use crate::scroll::Extent;
use crate::ui::{Event, Key, Language, Platform, Wheel};
use crate::view::TextView;
pub(super) use side::Target;

/// What a thread fetches, which ends with this.
#[derive(Debug)]
struct Fetching {
    done: Slot<Result<Fetched, Failure>>,
    task: Arc<Task>,
}

impl Drop for Fetching {
    fn drop(&mut self) {
        self.task.stop();
    }
}

/// The page.
#[derive(Debug)]
pub(super) struct Page {
    project: Project,
    service: Service,
    /// What is known of the request: at first what the list says.
    opened: Opened,
    details: Option<Details>,
    /// Why its server said nothing more the last time.
    trouble: Option<Trouble>,
    asking: Option<Slot<Result<Details, Trouble>>>,
    /// The round of questions to the server in which it was asked last.
    round: Option<u64>,
    /// Its commits, and why they are not there.
    fetched: Option<Fetched>,
    failure: Option<Failure>,
    fetching: Option<Fetching>,
    /// The last commit and the branch for which they were fetched, or were to be.
    wanted: Option<[String; 2]>,
    /// The description, which nobody can change, and whether it shows at the right.
    text: Shared,
    shows_text: bool,
    /// Its files, each held against what was before.
    files: earlier::Page,
    /// How far the left side is scrolled, in physical pixels.
    scroll: f32,
}

/// A document with the description `text`.
fn document_of(text: &str) -> Shared {
    let file = TextFile {
        text: Rope::from(text),
        ..TextFile::default()
    };
    let mut view = TextView::of_text(file, None, Properties::default());
    view.choose_language(lang::Language::Markdown);
    let mut document = Document::new(view, None);
    document.lock = Some(Lock::Own);
    Rc::new(RefCell::new(document))
}

impl Page {
    fn new(project: Project, service: Service, opened: Opened) -> Self {
        Self {
            project,
            service,
            opened,
            details: None,
            trouble: None,
            asking: None,
            round: None,
            fetched: None,
            failure: None,
            fetching: None,
            wanted: None,
            text: document_of(""),
            shows_text: true,
            files: earlier::Page::of_request(),
            scroll: 0.0,
        }
    }

    /// What its tab is called: `#12`, or `!12` at a GitLab.
    pub(super) fn name(&self) -> String {
        self.service.numbered(self.opened.number)
    }

    /// The page with its files.
    pub(super) const fn files(&self) -> &earlier::Page {
        &self.files
    }

    pub(super) const fn files_mut(&mut self) -> &mut earlier::Page {
        &mut self.files
    }

    /// The description, where that shows.
    pub(super) fn shown_text(&self) -> Option<&Shared> {
        self.shows_text.then_some(&self.text)
    }

    /// How far its left side is scrolled, as a text of as many lines as it has pixels.
    pub(super) const fn scrolled(&self) -> f32 {
        self.scroll
    }

    /// Has everything that is not there asked for once more.
    fn ask_again(&mut self) {
        self.round = None;
        self.wanted = None;
        self.failure = None;
    }

    /// Takes what the server said of it.
    fn learn(&mut self, said: Result<Details, Trouble>, language: Language) {
        match said {
            Ok(details) => {
                let nothing = language.pick("*No description*", "*Keine Beschreibung*");
                let is_empty = details.text.trim().is_empty();
                let text = if is_empty { &*nothing } else { &details.text };
                // What did not change stays where it is scrolled.
                let is_other = self.text.borrow().view.text.to_string() != text;
                if is_other {
                    self.text = document_of(text);
                }
                self.opened = details.opened.clone();
                self.details = Some(details);
                self.trouble = None;
            }
            Err(trouble) => self.trouble = Some(trouble),
        }
    }
}

/// Which part of the page its left side takes, and the least and the most width of that, in
/// pixels at 100 %: the two buttons have room beside each other, and the texts the rest.
const SHARE: f32 = 0.36;
const BESIDE: (f32, f32) = (190.0, 300.0);

/// The parts of the page in its area `view`: how wide its left side is, and where the
/// right one lies with its own viewport.
fn parts(view: &Viewport) -> (f32, (Rect, Viewport)) {
    let thin = view.scale.round().max(1.0);
    let whole = view.area().width;
    let (least, most) = (BESIDE.0 * view.scale, BESIDE.1 * view.scale);
    let width = (whole * SHARE).clamp(least, most);
    let left = width.min(whole / 2.0).round() + thin;
    let area = Rect {
        x: left,
        width: (view.area().width - left).max(0.0),
        ..view.area()
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a part of the window, never less than zero"
    )]
    let own = Viewport {
        width: area.width as u32,
        ..*view
    };
    (left - thin, (area, own))
}

impl Workspace {
    /// The page of a request, when it shows on `side`.
    pub(super) fn request_on(&self, side: Side) -> Option<&Page> {
        match self.tab_on(side)?.page.as_ref()? {
            page::Page::Request(page) => Some(page),
            _ => None,
        }
    }

    fn request_mut_on(&mut self, side: Side) -> Option<&mut Page> {
        match self.page_mut_on(side)? {
            page::Page::Request(page) => Some(page),
            _ => None,
        }
    }

    /// Goes to the page of the request with this number, or opens it. It is one for all, as
    /// that of the commits is, so that whoever looks through them has not a tab for each.
    pub(super) fn open_request(&mut self, number: u64, platform: &mut dyn Platform) -> bool {
        let Some((requests, opened)) = self.request(number) else {
            return false;
        };
        let new = (requests.project.clone(), requests.service, opened.clone());
        let is_it = |tab: &Tab| matches!(tab.page, Some(page::Page::Request(_)));
        if let Some(index) = self.tab_where(is_it) {
            self.choose_tab(index);
        } else {
            self.add(Rc::new(RefCell::new(Document::of_page())));
        }
        let Some(tab) = self.tabs.active_mut() else {
            return false;
        };
        let is_there = matches!(&tab.page, Some(page::Page::Request(own))
            if (own.opened.number, &own.project) == (number, &new.0));
        if !is_there {
            let own = Page::new(new.0, new.1, new.2);
            tab.page = Some(page::Page::Request(Box::new(own)));
            tab.preview = super::preview::Preview::default();
        }
        self.keys = Keys::Text;
        self.follow_request_on(self.tabs.side(), platform);
        true
    }

    /// The request whose page is in front on one of the sides.
    pub(super) fn request_that_shows(&self) -> Option<u64> {
        let mut sides = self.tabs.sides().iter();
        let page = sides.find_map(|side| self.request_on(*side))?;
        Some(page.opened.number)
    }

    /// The request that is chosen in the list, or that the active page is about, whichever
    /// has the keys, with its project and what runs at the server of that. The branch in the
    /// window can go with another project by the time that the page is used.
    pub(super) fn request_at_keys(&self) -> Option<(Project, Service, Opened)> {
        if let Some(number) = self.request_in_list() {
            let (requests, own) = self.request(number)?;
            return Some((requests.project.clone(), requests.service, own.clone()));
        }
        let page = self.request_on(self.tabs.side());
        let page = page.filter(|_| self.keys == Keys::Text)?;
        Some((page.project.clone(), page.service, page.opened.clone()))
    }

    /// Whether the branch of `opened` is the one that is checked out.
    fn is_checked_out(&self, service: Service, opened: &Opened) -> bool {
        let status = self.versions.status();
        let branch = status.and_then(|status| status.branch.as_ref());
        branch == Some(&branch_for(service, opened))
    }

    /// After an event: brings the pages of requests that show up to what their server and
    /// Git say. Returns whether anything changed.
    pub(super) fn follow_requests_on_pages(&mut self, platform: &mut dyn Platform) -> bool {
        let mut changed = false;
        for side in self.tabs.sides() {
            if self.request_on(*side).is_some() {
                changed |= self.follow_request_on(*side, platform);
            }
        }
        changed
    }

    fn follow_request_on(&mut self, side: Side, platform: &mut dyn Platform) -> bool {
        let round = self.round_of_requests();
        let page = self.request_on(side);
        let server = page.and_then(|page| self.server_at(&page.project.site));
        let (git, asker) = (self.git(platform), platform.asker());
        let language = self.language;
        let Some(page) = self.request_mut_on(side) else {
            return false;
        };
        let mut changed = false;
        if let Some(said) = page.asking.as_ref().and_then(Slot::take) {
            page.asking = None;
            page.learn(said, language);
            changed = true;
        }
        if let Some(server) = server
            && page.asking.is_none()
            && page.round != Some(round)
        {
            page.round = Some(round);
            // What Git could not fetch it can by now, but nobody is asked by itself once more.
            if !matches!(page.failure, None | Some(Failure::Distrusted(..))) {
                page.wanted = None;
            }
            let (path, number) = (page.project.path.clone(), page.opened.number);
            page.asking = Some(Slot::of(Event::Repository, platform, move || {
                Ok(account_at(git(), &server, asker)?.request(&path, number)?)
            }));
            changed = true;
        }
        changed | self.fetch_request(side, platform)
    }

    /// Has Git fetch the commits of the request on `side` when there are others than before,
    /// and takes them; returns whether anything changed.
    fn fetch_request(&mut self, side: Side, platform: &mut dyn Platform) -> bool {
        let known = self.known_repository();
        let project = self.request_on(side).map(|page| page.project.clone());
        let remote = project.and_then(|project| self.remote_of(&project));
        let approved = self.editor.borrow().approved.clone();
        let Some(page) = self.request_mut_on(side) else {
            return false;
        };
        let mut changed = false;
        let done = page.fetching.as_ref();
        if let Some(outcome) = done.and_then(|own| own.done.take()) {
            page.fetching = None;
            changed = true;
            match outcome {
                Ok(fetched) => {
                    let names = [page.opened.into.clone(), page.opened.branch.clone()];
                    page.files.compare_commits(&fetched, names);
                    page.fetched = Some(fetched);
                    page.failure = None;
                }
                Err(Failure::Distrusted(root, programs)) => {
                    // Nothing was done yet, and the user is asked once.
                    if self.agrees(&root, &programs, platform) {
                        if let Some(page) = self.request_mut_on(side) {
                            page.wanted = None;
                        }
                        return self.fetch_request(side, platform) | true;
                    }
                    if let Some(page) = self.request_mut_on(side) {
                        page.failure = Some(Failure::Distrusted(root, programs));
                    }
                    return true;
                }
                Err(failure) => page.failure = Some(failure),
            }
        }
        // The user can have agreed to it since, for something else that Git did.
        if let Some(Failure::Distrusted(root, programs)) = &page.failure
            && approved.contains(&agreement(root, programs))
        {
            page.wanted = None;
        }
        let Some((details, (known, remote))) = page.details.as_ref().zip(known.zip(remote)) else {
            return changed;
        };
        let wanted = Some([details.head.clone(), page.opened.into.clone()]);
        if page.wanted == wanted || details.head.is_empty() || page.fetching.is_some() {
            return changed;
        }
        // Whoever said no is not asked again because the request goes on.
        if page.wanted.is_some() && matches!(page.failure, Some(Failure::Distrusted(..))) {
            return changed;
        }
        page.wanted = wanted;
        page.failure = None;
        let place = Place {
            remote,
            from: page.service.reference_of(page.opened.number),
            into: page.opened.into.clone(),
            head: details.head.clone(),
            base: details.base.clone(),
        };
        let git = known.git.unasked(known.own.ssh.as_deref());
        let task = Arc::new(Task::default());
        let own = Arc::clone(&task);
        let done = Slot::of(Event::Repository, platform, move || {
            fetched::fetch(&git, &known, &approved, &place, &own)
        });
        page.fetching = Some(Fetching { done, task });
        true
    }

    /// The part of the page on `island` that holds two texts against each other, with its
    /// own viewport: all of it, or what a request has beside its left side.
    pub(super) fn comparison_on(&self, island: &Island) -> (Rect, Viewport) {
        let (area, view) = self.area_below_bars(island);
        if self.request_on(island.side).is_none() {
            return (area, view);
        }
        let (_, (own, view)) = parts(&view);
        let own = Rect {
            x: area.x + own.x,
            y: area.y + own.y,
            ..own
        };
        (own, view)
    }

    /// Draws the page on `side`, which lies in `view`.
    pub(super) fn draw_request(&mut self, side: Side, view: &Viewport) -> Option<Frame> {
        let shows_text = self.request_on(side)?.shows_text;
        let (_, (area, own)) = parts(view);
        let mut frame = Frame {
            background: view.palette().background,
            ..Frame::default()
        };
        self.draw_side_of_request(side, view, &mut frame);
        if !shows_text && let Some(mut files) = self.draw_history(side, &own) {
            super::shift(&mut files, area.x, area.y);
            frame.join(files, Some(area));
        }
        Some(frame)
    }

    /// What lies at the point `at` of the page on `side`, which lies in `view`.
    pub(super) fn request_target_on(
        &self,
        side: Side,
        at: (f32, f32),
        view: &Viewport,
    ) -> Option<Target> {
        let page = self.request_on(side)?;
        let (_, (area, own)) = parts(view);
        if at.0 < area.x {
            return self.target_beside(page, at, view);
        }
        let place = (at.0 - area.x, at.1 - area.y);
        let target = (!page.shows_text).then(|| page.files.target_at(place, &own, self.language));
        target.flatten().map(Target::Files)
    }

    /// A press on `target` of the active page, which lies in `view`.
    pub(super) fn press_in_request(
        &mut self,
        target: Target,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let side = self.tabs.side();
        let Some(page) = self.request_mut_on(side) else {
            return false;
        };
        match target {
            Target::Text => page.shows_text = true,
            Target::File(index) => {
                page.shows_text = false;
                page.files.choose_file(index);
            }
            Target::Files(target) => {
                let (_, (_, own)) = parts(view);
                return self.press_in_history(target, &own, platform);
            }
            Target::CheckOut => return self.check_out_at_keys(platform),
            Target::Browser => {
                let address = page
                    .project
                    .page_of_request(page.service, page.opened.number);
                self.open_page(&address, platform);
                return false;
            }
            Target::Check(index) => {
                let details = page.details.as_ref();
                let check = details.and_then(|details| details.checks.get(index)?.page);
                let address = check.map(|own| page.project.page_of_check(page.service, own));
                if let Some(address) = address {
                    self.open_page(&address, platform);
                }
                return false;
            }
            Target::SignIn => {
                let at = Some((page.service, page.project.site.clone()));
                self.ask_for_sign_in(at, Why::Asked, Then::Told);
                return true;
            }
            Target::Again => {
                page.ask_again();
                self.follow_request_on(side, platform);
                return true;
            }
        }
        self.reveal_in_request(view);
        true
    }

    /// The key `key` on the active page, which lies in `view`: Up and Down go through the
    /// description and the files, and the others are for what shows at the right. `None` for
    /// one that is not the page's.
    pub(super) fn key_in_request(
        &mut self,
        key: Key,
        view: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let page = self.request_mut_on(self.tabs.side())?;
        if !matches!(key, Key::Up | Key::Down) {
            if page.shows_text {
                return None;
            }
            let (_, (_, own)) = parts(view);
            return self.key_in_history(key, &own, platform);
        }
        let count = page.files.files().count();
        // The description stands before the first file.
        let at = if page.shows_text {
            0
        } else {
            page.files.chosen_file().map_or(0, |index| index + 1)
        };
        let next = if key == Key::Up {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|next| *next <= count)
        };
        let Some(next) = next else {
            return Some(false);
        };
        let target = next.checked_sub(1).map_or(Target::Text, Target::File);
        Some(self.press_in_request(target, view, platform))
    }

    /// Scrolls the left side of the active page so far that what is chosen there shows.
    fn reveal_in_request(&mut self, view: &Viewport) {
        let side = self.tabs.side();
        let Some(page) = self.request_on(side) else {
            return;
        };
        let target = if page.shows_text {
            Some(Target::Text)
        } else {
            page.files.chosen_file().map(Target::File)
        };
        let (area, height) = self.place_beside(page, target, view);
        let window = view.area().height;
        let mut scroll = page.scroll;
        if let Some(area) = area {
            // The places are those of the page as it is scrolled now.
            let (from, to) = (area.y + scroll, area.y + area.height + scroll);
            let around = area.height;
            scroll = scroll.min(from - around).max(to + around - window);
        }
        let last = (height - window).max(0.0);
        if let Some(page) = self.request_mut_on(side) {
            page.scroll = scroll.clamp(0.0, last).round();
        }
    }

    /// The wheel over the page on `side`, which lies in `view`, at the point `(x, y)` of it.
    /// `None` over the description, which scrolls as every preview does.
    pub(super) fn scroll_request(
        &mut self,
        side: Side,
        wheel: &Wheel,
        (x, y): (f32, f32),
        view: &Viewport,
    ) -> Option<bool> {
        let (_, (area, own)) = parts(view);
        let language = self.language;
        let page = self.request_on(side)?;
        if x < area.x {
            let (_, height) = self.place_beside(page, None, view);
            let window = view.area().height;
            let line = 2.0 * view.interface.line_height;
            let shown = crate::scroll::count(window / line).max(1);
            let place = page.scroll + wheel.rows(shown, line) * line;
            return Some(self.scroll_beside(side, place, height - window));
        }
        if page.shows_text {
            return None;
        }
        let page = self.request_mut_on(side)?;
        let at = (x - area.x, y - area.y);
        Some(page.files.scroll(wheel, at, &own, language))
    }

    /// Scrolls the left side to `place`, but not beyond `last`; returns whether it moved.
    fn scroll_beside(&mut self, side: Side, place: f32, last: f32) -> bool {
        let Some(page) = self.request_mut_on(side) else {
            return false;
        };
        let place = place.clamp(0.0, last.max(0.0)).round();
        let moved = (place - page.scroll).abs() > 0.0;
        page.scroll = place;
        moved
    }

    /// Where `way` lies on the page on `side`, which lies in `view`, and how far it is.
    pub(super) fn part_of_request(
        &self,
        side: Side,
        way: Way,
        view: &Viewport,
    ) -> Option<(Rect, Option<Extent>)> {
        let page = self.request_on(side)?;
        let (width, (area, own)) = parts(view);
        if way != Way::Beside {
            if page.shows_text {
                return None;
            }
            let (part, extent) = page.files.part(way, &own, self.language);
            let part = Rect {
                x: area.x + part.x,
                y: area.y + part.y,
                ..part
            };
            return Some((part, extent));
        }
        let (_, height) = self.place_beside(page, None, view);
        let window = view.area().height;
        let last = f64::from(height - window);
        let extent = (last > 0.0).then(|| Extent {
            shown: f64::from(window),
            place: f64::from(page.scroll),
            last,
        });
        let part = Rect {
            width,
            ..view.area()
        };
        Some((part, extent))
    }

    /// Scrolls `way` of the page on `side` to `place`, as its bar does; returns whether it
    /// moved.
    pub(super) fn scroll_request_to(
        &mut self,
        side: Side,
        (way, place): (Way, f64),
        view: &Viewport,
    ) -> bool {
        let language = self.language;
        if way == Way::Beside {
            let Some(page) = self.request_on(side) else {
                return false;
            };
            let (_, height) = self.place_beside(page, None, view);
            #[expect(clippy::cast_possible_truncation, reason = "pixels of a page")]
            let place = place as f32;
            return self.scroll_beside(side, place, height - view.area().height);
        }
        let (_, (_, own)) = parts(view);
        let page = self.request_mut_on(side);
        page.is_some_and(|page| page.files.scroll_to(way, place, &own, language))
    }
}

#[cfg(test)]
mod tests;
