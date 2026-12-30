//! The box that names what the pointer rests on, for parts of the window that do not show
//! their name: a button with a picture, or a word of the status bar that says only a
//! value. It has the name and the keys that do the same, or why nothing would happen. All
//! of it is what a screen reader hears of the part, so nothing is written down twice.

use std::time::{Duration, Instant};

use super::fields::contains;
use super::overlay::draw_box;
use super::{Workspace, label, origin};
use crate::access;
use crate::frame::{Layer, Rect, Viewport};
use crate::ui::{App, Command, Platform};

/// How long the pointer rests before the box shows.
const REST: Duration = Duration::from_millis(600);
/// How long after a box went the next one shows at once, as on the way along a row of
/// buttons.
const WARM: Duration = Duration::from_millis(300);
/// The room beside and above the letters, that between the name and the keys and between the
/// part and the box, and the corners, in pixels at 100 %.
const BESIDE: f32 = 9.0;
const ABOVE: f32 = 4.0;
const BETWEEN: f32 = 12.0;
const GAP: f32 = 6.0;
const RADIUS: f32 = 6.0;

/// The commands whose keys a part of the window names.
const WITH_KEYS: [Command; 29] = [
    Command::ToggleFileTree,
    Command::FindInFolder,
    Command::ToggleChanges,
    Command::ToggleDebugger,
    Command::ToggleTerminal,
    Command::Settings,
    Command::Run,
    Command::Debug,
    Command::Stop,
    Command::Resume,
    Command::StepOver,
    Command::StepInto,
    Command::StepOut,
    Command::FindNext,
    Command::FindPrevious,
    Command::NextDifference,
    Command::PreviousDifference,
    Command::CloseTab,
    Command::NewTerminal,
    Command::Branches,
    Command::Fetch,
    Command::Pull,
    Command::Push,
    Command::GoToLine,
    Command::ToggleMatchCase,
    Command::ToggleWholeWords,
    Command::ToggleRegex,
    Command::ToggleInSelection,
    Command::TogglePreserveCase,
];

/// What the box says.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    /// Where the part lies, from the corner of the islands on.
    part: Rect,
    name: String,
    /// The keys that do the same, or why it can do nothing at the moment.
    keys: String,
}

/// The box, and what comes before it.
#[derive(Debug, Default)]
pub(super) struct Tip {
    told: Option<Told>,
    /// When the pointer moved last, as long as nobody has looked what it rests on.
    moved: Option<Instant>,
    /// When the last box went.
    gone: Option<Instant>,
    /// The keys of [`WITH_KEYS`] on this keyboard and in this language, once somebody wants
    /// to know them.
    keys: Vec<(Command, String)>,
}

impl Tip {
    /// The pointer is at `at` now, or no longer in the window. Returns whether the box went.
    pub(super) fn follow(&mut self, at: Option<(f32, f32)>, now: Instant) -> bool {
        let is_there = |told: &Told| at.is_some_and(|(x, y)| contains(&told.part, x, y));
        if self.told.as_ref().is_some_and(is_there) {
            return false;
        }
        let went = self.hide(now);
        self.moved = at.map(|_| now);
        went
    }

    /// Takes the box away until the pointer moves again. Returns whether there was one.
    pub(super) fn hide(&mut self, now: Instant) -> bool {
        self.moved = None;
        let went = self.told.take().is_some();
        if went {
            self.gone = Some(now);
        }
        went
    }

    /// Whether somebody still has to look what the pointer rests on.
    pub(super) const fn is_waiting(&self) -> bool {
        self.moved.is_some()
    }

    /// Whether the pointer has rested long enough, or comes from another part with a box.
    fn is_due(&self, now: Instant) -> bool {
        let is_warm = { self.gone }.is_some_and(|gone| now.saturating_duration_since(gone) < WARM);
        let rests = |moved: Instant| is_warm || now.saturating_duration_since(moved) >= REST;
        self.moved.is_some_and(rests)
    }

    /// How long until then.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        REST.checked_sub(now.saturating_duration_since(self.moved?))
    }

    /// Forgets the keys, which another language calls otherwise.
    pub(super) fn forget_keys(&mut self) {
        self.keys.clear();
    }
}

impl Workspace {
    /// The keys that do the same as a press on a part that stands for `command`; empty
    /// without any, and as long as nobody wants to know.
    pub(super) fn keys_of(&self, command: Command) -> &str {
        let found = self.tip.keys.iter().find(|(own, _)| *own == command);
        found.map_or("", |(_, keys)| keys.as_str())
    }

    /// Learns the keys that parts of the window name, for the first one who wants to know.
    pub(super) fn learn_keys(&mut self, platform: &dyn Platform) {
        if self.tip.keys.is_empty() {
            let label = |command| platform.shortcut_label(command, self.language);
            let keys = WITH_KEYS.map(|command| (command, label(command).unwrap_or_default()));
            self.tip.keys = keys.to_vec();
        }
    }

    /// Shows the box once it is due; runs after every event in the window `window`. Returns
    /// whether it shows now.
    pub(super) fn follow_tip(&mut self, window: &Viewport, platform: &dyn Platform) -> bool {
        if !self.tip.is_due(Instant::now()) {
            return false;
        }
        self.tip.moved = None;
        // A list over the window says more.
        if self.has_list_over_it() {
            return false;
        }
        self.learn_keys(platform);
        self.tip.told = self.told_at_the_pointer(window);
        self.tip.told.is_some()
    }

    /// Whether a box with a list lies over the window.
    fn has_list_over_it(&self) -> bool {
        self.chooser.is_some()
            || self.dialog.is_some()
            || self.completing.shows_list()
            || self.recall.is_some()
    }

    /// What there is to say of the part under the pointer.
    fn told_at_the_pointer(&mut self, window: &Viewport) -> Option<Told> {
        let (x, y) = self.pointer.at?;
        let (left, top) = origin(window);
        let describes = Viewport {
            describes: true,
            ..*window
        };
        let mut frame = self.frame(&describes);
        let own = access::Window::of(&mut frame, window.area(), None);
        self.reuse(frame);
        let part = &own.at(x + left, y + top).part;
        part.is_unnamed.then(|| Told {
            part: Rect {
                x: part.rect.x - left,
                y: part.rect.y - top,
                ..part.rect
            },
            name: part.name.clone(),
            keys: if part.state.is_disabled && !part.about.is_empty() {
                part.about.clone()
            } else {
                part.keys.clone()
            },
        })
    }

    /// Draws the box into `layer`: below the part, above it at the lower end of the window,
    /// and beside a button of the rail, where the next one stands below.
    pub(super) fn draw_tip(&self, window: &Viewport, viewport: &Viewport, layer: &mut Layer) {
        let Some(Told { part, name, keys }) = &self.tip.told else {
            return;
        };
        let scaled = |pixels: f32| (pixels * viewport.scale).round();
        let font = &viewport.interface;
        let width = |text: &str| label::width(font, text) * font.cell_width;
        let between = if keys.is_empty() {
            0.0
        } else {
            scaled(BETWEEN)
        };
        let inner = width(name) + between + width(keys);
        let (left, top) = origin(window);
        let (right, bottom) = (window.area().width - left, window.area().height - top);
        let size = (
            2.0f32.mul_add(scaled(BESIDE), inner).ceil(),
            2.0f32.mul_add(scaled(ABOVE), font.line_height).round(),
        );
        let (gap, edge) = (scaled(GAP), scaled(2.0));
        let is_in_the_rail = part.x < 0.0 && part.y >= 0.0;
        let (x, y) = if is_in_the_rail {
            let middle = part.y + (part.height - size.1) / 2.0;
            (part.x + part.width + gap, middle.round())
        } else {
            let below = part.y + part.height + gap;
            let above = part.y - gap - size.1;
            let has_room = below + size.1 + edge <= bottom;
            let middle = part.x + (part.width - size.0) / 2.0;
            (middle.round(), if has_room { below } else { above })
        };
        let area = Rect {
            x: x.min(right - size.0 - edge).max(edge - left),
            y,
            width: size.0,
            height: size.1,
        };
        draw_box(area, scaled(RADIUS), viewport, layer);
        let palette = viewport.palette();
        let baseline = label::baseline_in(font, area.y, area.height);
        let start = area.x + scaled(BESIDE);
        let end = (area.x + area.width - scaled(BESIDE) - width(keys)).round();
        for (text, x, color) in [(name, start, palette.name), (keys, end, palette.dim)] {
            label::put(&mut layer.glyphs, font, text, x, baseline, color, f32::MAX);
        }
    }
}

#[cfg(test)]
mod tests;
