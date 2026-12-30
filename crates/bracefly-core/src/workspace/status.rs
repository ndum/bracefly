//! The status bar at the bottom of the window: on the left the branch of the
//! repository and the path of the active file inside the folder, on the right
//! where the cursor is and how the file is written, with its line ending, its
//! encoding, its indentation and its language, and that it is read-only when it
//! is. A press on a part does what its command in the palette does: it opens Go to
//! Line or the list to choose from. Without a file there is only the branch.
//!
//! The bar lies below everything else. [`Workspace::islands`] takes its
//! height from the window, and the tree, the text, the panel and the boxes
//! take what is left for the whole of it.
//!
//! The path has the room that the parts at the right edge leave it: first its
//! outer folders give way, then the branch before it, and where not even its name
//! fits, it is left out.
//! Where those parts are too wide themselves, the position goes without what
//! it says of a selection, and then they give way in the order of
//! [`Part::GIVING_WAY`]; the position stays as long as there is room for it.

use super::{Workspace, label, quick_open};
use crate::access::{self, Role};
use crate::frame::{FontMetrics, Frame, Mark, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::{Command, Event, Language, MouseAction, Platform};
use crate::view::TextView;

/// The cells that stay free at both ends of the bar.
const MARGIN: f32 = 1.0;
/// The cells between two texts of the bar.
const GAP: f32 = 3.0;
/// The cells of the sign before the branch, and the most that its name takes.
const SIGN: f32 = 2.5;
const LONGEST_BRANCH: f32 = 40.0;
/// The rows that the text keeps above the bar; where it would have fewer,
/// there is no bar.
const KEPT_ROWS: f32 = 3.0;

/// A part of the bar, from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The branch, at the left edge.
    Branch,
    /// The path of the file, behind it.
    Path,
    /// The tool that formats a text, when it takes its time.
    Working,
    /// Where the cursor is, with how much is selected, or how many cursors
    /// there are. From here on the parts end at the right edge.
    Position,
    LineEnding,
    Encoding,
    Indentation,
    Language,
    /// That the text cannot be changed.
    ReadOnly,
    /// That a newer version of the editor is there.
    Update,
}

impl Part {
    /// What a narrow window does without, the first one first.
    const GIVING_WAY: [Self; 7] = [
        Self::Working,
        Self::Indentation,
        Self::LineEnding,
        Self::Encoding,
        Self::Language,
        Self::ReadOnly,
        Self::Update,
    ];

    /// The command that a press on the part stands for. The path is only
    /// there to be read, and that a file is read-only has a reason and no
    /// list to choose from.
    const fn command(self) -> Option<Command> {
        match self {
            Self::Position => Some(Command::GoToLine),
            Self::LineEnding => Some(Command::ChangeLineEnding),
            Self::Encoding => Some(Command::ChangeEncoding),
            Self::Indentation => Some(Command::ChangeIndentation),
            Self::Language => Some(Command::ChangeLanguage),
            Self::Branch => Some(Command::Branches),
            Self::Update => Some(Command::InstallUpdate),
            Self::Path | Self::Working | Self::ReadOnly => None,
        }
    }
}

/// What the bar says.
#[derive(Debug, Default)]
struct Texts {
    /// The branch of the repository, where there is one.
    branch: Option<String>,
    /// The path of the file, for a text that has one.
    path: Option<String>,
    /// The parts at the right edge; none for a file that is not text.
    parts: Vec<(Part, String)>,
    /// What the first part, the position, says of a selection where there is
    /// room for it.
    selection: String,
}

impl Texts {
    /// The cells that the parts at the right edge take with their gaps.
    fn width(&self, font: &FontMetrics) -> f32 {
        let parts = self.parts.iter();
        let widths = parts.map(|(_, text)| label::width(font, text) + GAP);
        (widths.sum::<f32>() - GAP).max(0.0)
    }

    /// Leaves out what has no room in a bar of `cells` cells of `font`.
    fn fit(&mut self, cells: f32, font: &FontMetrics) {
        let room = cells - 2.0 * MARGIN;
        let has_room = self.width(font) + label::width(font, &self.selection) <= room;
        let mut parts = self.parts.iter_mut();
        let position = parts.find(|(part, _)| *part == Part::Position);
        if let Some((_, position)) = position.filter(|_| has_room) {
            position.push_str(&self.selection);
        }
        for part in Part::GIVING_WAY {
            if self.width(font) > room {
                self.parts.retain(|(own, _)| *own != part);
            }
        }
        if self.width(font) > room {
            self.parts.clear();
        }
        let taken = if self.parts.is_empty() {
            0.0
        } else {
            self.width(font) + GAP
        };
        let room = room - taken;
        if let Some(branch) = self.branch.take() {
            let branch = label::fitted(font, &branch, LONGEST_BRANCH).into_owned();
            let own = SIGN + label::width(font, &branch);
            let left = room - own - GAP;
            // The name of the file is worth more than the branch.
            let path = self.path.as_ref();
            let has_path = path.is_none_or(|path| shortened(path.clone(), left, font).is_some());
            if own <= room && has_path {
                self.branch = Some(branch);
                self.path = path.and_then(|path| shortened(path.clone(), left, font));
                return;
            }
        }
        let path = self.path.take();
        self.path = path.and_then(|path| shortened(path, room, font));
    }
}

/// A part of the bar in its place, in physical pixels from the left edge.
#[derive(Debug)]
struct Placed {
    part: Part,
    text: String,
    left: f32,
    right: f32,
}

impl Placed {
    /// `part` with `text` in `font` from `left` on.
    fn new(part: Part, text: String, left: f32, font: &FontMetrics) -> Self {
        let right = left + label::width(font, &text) * font.cell_width;
        Self {
            part,
            text,
            left,
            right,
        }
    }
}

/// `path` when it takes at most `room` cells, or else its end from one of its
/// folders on, after an ellipsis; `None` when not even the name has room.
fn shortened(path: String, room: f32, font: &FontMetrics) -> Option<String> {
    if label::width(font, &path) <= room {
        return Some(path);
    }
    let mut ends = path.match_indices('/').map(|(at, _)| &path[at..]);
    let end = ends.find(|end| label::width(font, end) + 1.0 <= room)?;
    Some(format!("\u{2026}{end}"))
}

/// How much is selected, in `language`: so many characters and, where there
/// are any, the line breaks among them.
fn amount((characters, line_breaks): (usize, usize), language: Language) -> String {
    let word = match characters {
        1 => language.pick("character", "Zeichen"),
        _ => language.pick("characters", "Zeichen"),
    };
    let characters = format!("{characters} {word}");
    let word = match line_breaks {
        0 => return characters,
        1 => language.pick("line break", "Zeilenumbruch"),
        _ => language.pick("line breaks", "Zeilenumbrüche"),
    };
    format!("{characters}, {line_breaks} {word}")
}

/// Where the cursor of `view` is, in `language`, and what follows it for a
/// selection; of several cursors only their number.
fn position(view: &TextView, language: Language) -> (String, String) {
    let cursors = view.cursor_count();
    if cursors > 1 {
        let word = language.pick("cursors", "Cursor");
        return (format!("{cursors} {word}"), String::new());
    }
    let (line, column) = view.line_and_column(view.cursor);
    let selection = view
        .selected_counts()
        .map(|counts| format!(" ({})", amount(counts, language)));
    (format!("{line}:{column}"), selection.unwrap_or_default())
}

impl Workspace {
    /// The part of `window` that the islands have: right of the rail, below
    /// the title bar and above the status bar, which is all that the rest of
    /// the window knows of. It reaches down to the edge of the window where
    /// the status bar would leave the text too few rows or the panel no room.
    pub(super) fn islands(&self, window: &Viewport) -> Viewport {
        let (chrome, line) = (window.chrome, window.interface.line_height);
        let (left, top) = super::origin(window);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few dozen pixels"
        )]
        let beside = (left + chrome.gap) as u32;
        let inside = |below: f32| {
            let width = window.width.saturating_sub(beside);
            let part = Self::text_viewport(window, top + below);
            Viewport { width, ..part }
        };
        let whole = inside(chrome.gap);
        let above = inside((line * 1.5).round() + (chrome.air * 0.4).round());
        let has_lower = |viewport| self.lower_area(viewport).is_some();
        let heights = self.text_islands(&above).map(|island| {
            let (_, text) = self.area_below_bars(&island);
            text.area().height
        });
        let text = heights.fold(f32::INFINITY, f32::min);
        if text < KEPT_ROWS * line || has_lower(&whole) != has_lower(&above) {
            return whole;
        }
        above
    }

    /// What the bar says of the active tab.
    fn status_texts(&self) -> Texts {
        let root = self.tree.as_ref().map(|tree| tree.root.as_path());
        let path = self.shown_path().map(|path| {
            let inside = root.and_then(|root| quick_open::relative(&path, root));
            inside.unwrap_or_else(|| quick_open::whole(&path))
        });
        let branch = self.branch_text();
        let update = self.editor.borrow().update_note(self.language);
        let update = update.map(|text| (Part::Update, text));
        let Some(tab) = self.active_text() else {
            return Texts {
                branch,
                path,
                parts: update.into_iter().collect(),
                ..Texts::default()
            };
        };
        let language = self.language;
        let mut doc = tab.doc_mut();
        let is_locked = doc.locked().is_some();
        let view = doc.view_of(tab.id);
        let (position, selection) = position(view, language);
        let mut ending = view.line_ending.name().to_owned();
        if view.endings().mixed() {
            ending.push_str(&language.pick(", mixed", ", gemischt"));
        }
        let working = self.formatting.slow().map(|name| {
            let words = language.pick("Formatting with", "Formatieren mit");
            let dots = language.pick("\u{2026}", " \u{2026}");
            (Part::Working, format!("{words} {name}{dots}"))
        });
        let mut parts = Vec::from_iter(working);
        parts.extend([
            (Part::Position, position),
            (Part::LineEnding, ending),
            (Part::Encoding, view.encoding.name(language).into_owned()),
            (Part::Indentation, view.indentation().level().name(language)),
            (Part::Language, view.language().name(language).to_owned()),
        ]);
        if is_locked {
            let text = language.pick("read-only", "schreibgeschützt");
            parts.push((Part::ReadOnly, text.into_owned()));
        }
        parts.extend(update);
        Texts {
            branch,
            path,
            parts,
            selection,
        }
    }

    /// The parts of the bar below the islands, which have the part `viewport`
    /// of the window. The bar begins below the rail and reaches to the other
    /// edge of the window.
    fn status_layout(&self, viewport: &Viewport) -> Vec<Placed> {
        let font = &viewport.interface;
        let (cell, chrome) = (font.cell_width, viewport.chrome);
        let end = viewport.area().width + chrome.gap - chrome.inset;
        let start = chrome.inset - chrome.rail;
        let mut texts = self.status_texts();
        texts.fit((end - start) / cell, font);
        let mut left = end - (MARGIN + texts.width(font)) * cell;
        let mut from = start + MARGIN * cell;
        let branch = texts.branch.map(|branch| {
            let own = Placed::new(Part::Branch, branch, from + SIGN * cell, font);
            from = own.right + GAP * cell;
            own
        });
        let path = texts.path;
        let path = path.map(|path| Placed::new(Part::Path, path, from, font));
        let parts = texts.parts.into_iter().map(|(part, text)| {
            let placed = Placed::new(part, text, left, font);
            left = placed.right + GAP * cell;
            placed
        });
        branch.into_iter().chain(path).chain(parts).collect()
    }

    /// Draws the bar into `frame`, below the islands, which have the part
    /// `viewport` of `window`.
    pub(super) fn draw_status(&self, window: &Viewport, viewport: &Viewport, frame: &mut Frame) {
        let font = window.interface;
        let (_, above) = super::origin(window);
        let top = viewport.area().height;
        let height = window.area().height - above - top;
        // Without room for the bar there is only the gap below the islands.
        if height <= viewport.chrome.gap {
            return;
        }
        let baseline = label::baseline_in(&font, top, height);
        let mut told = viewport.describes.then(|| {
            let chrome = viewport.chrome;
            let area = Rect {
                x: -chrome.rail,
                y: top,
                width: viewport.area().width + chrome.rail + chrome.gap,
                height,
            };
            let name = self.word("Status Bar", "Statusleiste");
            access::Part::new(Role::StatusBar, name, area)
        });
        for Placed {
            part,
            text,
            left,
            right,
        } in self.status_layout(viewport)
        {
            if let Some(told) = &mut told {
                let area = Rect {
                    x: left,
                    y: top,
                    width: right - left,
                    height,
                };
                told.parts.push(self.describe_status(part, &text, area));
            }
            let palette = window.palette();
            // The one part that is there only now and then is to be seen.
            let color = if part == Part::Update {
                palette.name
            } else {
                palette.secondary
            };
            let glyphs = &mut frame.glyphs;
            if part == Part::Branch {
                let size = (viewport.chrome.icon * 0.9).round();
                frame.icons.push(Mark {
                    icon: Icon::Branch,
                    x: (left - SIGN * font.cell_width).round(),
                    y: top + ((height - size) / 2.0).round(),
                    size,
                    color,
                });
            }
            label::put(
                glyphs,
                &window.interface,
                &text,
                left,
                baseline,
                color,
                f32::MAX,
            );
        }
        frame.parts.extend(told);
    }

    /// What the `part` of the bar says with `text`, and what that is.
    fn describe_status(&self, part: Part, text: &str, area: Rect) -> access::Part {
        let (english, german) = match part {
            Part::Branch => ("Branch", "Branch"),
            Part::Path => ("File", "Datei"),
            Part::Position => ("Line and Column", "Zeile und Spalte"),
            Part::LineEnding => ("Line Ending", "Zeilenende"),
            Part::Encoding => ("File Encoding", "Dateicodierung"),
            Part::Indentation => ("Indentation", "Einrückung"),
            Part::Language => ("Language Mode", "Sprachmodus"),
            Part::Working => {
                let own = access::Part::new(Role::Label, text, area);
                return own.keyed("Working").live();
            }
            // Their texts say what they are.
            Part::ReadOnly => return access::Part::new(Role::Button, text, area).keyed("State"),
            Part::Update => return access::Part::new(Role::Button, text, area).keyed("Update"),
        };
        let role = part.command().map_or(Role::Label, |_| Role::Button);
        let own = access::Part::new(role, self.word(english, german), area);
        let own = own.keyed(english).valued(text);
        match part.command() {
            Some(command) => own.unnamed(self.keys_of(command)),
            None => own,
        }
    }

    /// The part of the bar at `x`; each reaches to the middle of the gaps
    /// beside it.
    fn status_part_at(&self, x: f32, viewport: &Viewport) -> Option<Part> {
        let reach = GAP / 2.0 * viewport.interface.cell_width;
        let is_at = |placed: &&Placed| (placed.left - reach..placed.right + reach).contains(&x);
        let layout = self.status_layout(viewport);
        layout.iter().find(is_at).map(|placed| placed.part)
    }

    /// The mouse over the bar, below the part `viewport` of the window: a
    /// press on a part runs its command, or has the bar above the text tell
    /// why the file is read-only; the wheel does nothing. `None` for every
    /// other event, otherwise whether anything changed.
    pub(super) fn status_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let (x, y, is_press) = match event {
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => (*x, *y, true),
            Event::Scroll { x, y, .. } => (*x, *y, false),
            _ => return None,
        };
        let top = viewport.area().height;
        if y < top {
            return None;
        }
        if !is_press {
            return Some(false);
        }
        let part = self.status_part_at(x, viewport);
        self.press_elsewhere(viewport, platform);
        Some(part.is_some_and(|part| match part.command() {
            Some(command) => self.handle_event(&Event::Command(command), viewport, platform),
            None => part == Part::ReadOnly && self.refuses_changes(),
        }))
    }
}

#[cfg(test)]
mod tests;
