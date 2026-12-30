//! Where the list of words lies and how it looks: what a name stands for as a small
//! badge, the name, what a function takes, and the type at the right edge.

use std::borrow::Cow;

use super::{Shown, Workspace};
use crate::access::{Part, Role};
use crate::completing::Suggestion;
use crate::frame::{FontMetrics, FontUse, Frame, Layer, Rect, Viewport};
use crate::icons::Icon;
use crate::names::Kind;
use crate::workspace::bars::{List, strip_width};
use crate::workspace::label;
use crate::workspace::overlay::{self, Places, beside_icon, icon_in};

/// The narrowest and the widest list, in cells of the text.
const NARROWEST: f32 = 12.0;
const WIDEST: f32 = 76.0;
/// The room before a type, and how much of a long one shows where a function has to
/// be cut beside it.
const GAP: f32 = 2.0;
const TYPE: f32 = 24.0;
/// The least room in which the start of something still says something.
const LEAST: f32 = 4.0;

/// The badge of what a name stands for.
const fn icon_of(kind: Kind) -> Icon {
    match kind {
        Kind::Function => Icon::Function,
        Kind::Type | Kind::More => Icon::Type,
        Kind::Field => Icon::Field,
        Kind::Constant => Icon::Constant,
        Kind::Variable => Icon::Variable,
        Kind::Module => Icon::Module,
    }
}

/// The cells that `word` takes in the list.
fn width_of(font: &FontMetrics, word: &Suggestion) -> f32 {
    let gives = match word.gives.as_str() {
        "" => 0.0,
        gives => GAP + label::width(font, gives),
    };
    label::width(font, &word.text) + label::width(font, &word.takes) + gives
}

/// What shows of what `word` takes and gives beside its name in a row of `room`
/// cells.
fn beside<'a>(font: &FontMetrics, word: &'a Suggestion, room: f32) -> (Cow<'a, str>, Cow<'a, str>) {
    let (takes, gives) = (word.takes.as_str(), word.gives.as_str());
    if width_of(font, word) <= room {
        return (takes.into(), gives.into());
    }
    let cut = |text: &'a str, room: f32| {
        let is_none = text.is_empty() || room < LEAST;
        if is_none {
            Cow::Borrowed("")
        } else {
            label::fitted(font, text, room)
        }
    };
    let left = room - label::width(font, &word.text);
    let gives = cut(gives, (left - GAP).min(TYPE));
    let taken = match label::width(font, &gives) {
        0.0 => 0.0,
        width => GAP + width,
    };
    (cut(takes, left - taken), gives)
}

impl Workspace {
    /// Where the list lies, and where the words in it begin; `None` when it
    /// does not show, as when the word is out of sight.
    pub(super) fn completion_places(&self, viewport: &Viewport) -> Option<(Places, f32)> {
        let session = self.completing.session.as_ref()?;
        let shown = session.shown.as_ref()?;
        let (area, text) = self.text_area(viewport)?;
        let tab = self.tabs.active()?;
        let cell = {
            let mut document = tab.doc_mut();
            document
                .view_of(tab.id)
                .rect_of(session.typed.start, &text)?
        };
        let font = Self::list_font(viewport);
        let widths = shown.words.iter().map(|word| width_of(&font, word));
        let widest = widths.fold(NARROWEST, f32::max).min(WIDEST);
        // The badges have a column where one of the words has one.
        let has_badges = shown.words.iter().any(|word| word.kind.is_some());
        let column = if has_badges {
            beside_icon(viewport)
        } else {
            0.0
        };
        let inset = (4.0 * viewport.scale).round() + viewport.chrome.inset;
        let strip = strip_width(viewport);
        let width = (widest * font.cell_width + 2.0 * inset + column + strip).ceil();
        let width = width.min(area.width);
        // The words stand below what is typed, as far as there is room.
        let left = (area.x + cell.x - inset - column).round();
        let left = left.min(area.x + area.width - width).max(area.x);
        let beside = Rect {
            x: left,
            y: area.y + cell.y,
            width,
            height: cell.height,
        };
        let edges = (area.y, area.y + area.height);
        let places = Places::beside(&beside, shown.words.len(), edges, viewport);
        Some((places, left + inset + column))
    }

    /// The font of the words: that of the text, where its letters fit into a
    /// row.
    pub(super) fn list_font(viewport: &Viewport) -> FontMetrics {
        let is_low = viewport.text.height <= overlay::row_height(viewport);
        if is_low && viewport.text.cell_width > 0.0 {
            viewport.text
        } else {
            viewport.interface
        }
    }

    /// Where the open list lies in the window.
    pub(in crate::workspace) fn completion_area(&self, viewport: &Viewport) -> Option<Rect> {
        Some(self.completion_places(viewport)?.0.area())
    }

    /// The open list with its scroll bar.
    pub(in crate::workspace) fn completion_list(&self, viewport: &Viewport) -> Option<List> {
        let shown = self.completing.shown()?;
        let (places, _) = self.completion_places(viewport)?;
        Some(places.list(shown.choice, shown.words.len(), viewport))
    }

    /// The first row that the open list shows.
    pub(in crate::workspace) fn completion_first(&self) -> Option<usize> {
        self.completing.shown().map(|shown| shown.choice.first)
    }

    /// Scrolls the open list to the row nearest to `place`; returns whether it
    /// moved.
    pub(in crate::workspace) fn scroll_completion_to(
        &mut self,
        place: f64,
        viewport: &Viewport,
    ) -> bool {
        let rows = self
            .completion_places(viewport)
            .map_or(0, |(places, _)| places.rows);
        let session = self.completing.session.as_mut();
        let shown = session.and_then(|session| session.shown.as_mut());
        shown.is_some_and(|shown| shown.choice.go(place, shown.words.len(), rows))
    }

    /// Draws the open list over the text.
    pub(in crate::workspace) fn draw_completion(&self, viewport: &Viewport, frame: &mut Frame) {
        let Some((places, left)) = self.completion_places(viewport) else {
            return;
        };
        let Some(shown) = self.completing.shown() else {
            return;
        };
        let palette = viewport.palette();
        let font = Self::list_font(viewport);
        let mut layer = Layer {
            font: if font == viewport.text {
                FontUse::TEXT
            } else {
                FontUse::INTERFACE
            },
            ..Layer::default()
        };
        overlay::draw_frame(&places, viewport, &mut layer);
        let mut choice = shown.choice;
        choice.settle(shown.words.len(), places.rows);
        let height = overlay::row_height(viewport);
        let end = places.rows_end(viewport) - viewport.chrome.inset;
        let mut told = Vec::new();
        let rows = shown.words.iter().enumerate().skip(choice.first);
        for (index, word) in rows.take(places.rows) {
            let row = index - choice.first;
            let top = places.row_top(row, viewport);
            if viewport.describes {
                let area = Rect {
                    y: top,
                    height,
                    ..places.area()
                };
                told.push(self.told(word, (index, shown), area));
            }
            if index == choice.chosen {
                overlay::draw_chosen(&places, row, viewport, &mut layer);
            }
            if let Some(kind) = word.kind {
                let size = viewport.chrome.icon;
                let badge = Rect {
                    x: left - beside_icon(viewport),
                    y: top,
                    width: size,
                    height,
                };
                let icon = icon_in(&badge, icon_of(kind), size, palette.name);
                layer.icons.push(icon);
            }
            let baseline = label::baseline_in(&font, top, height);
            let mut put = |text: &str, x: f32, color| {
                label::put(&mut layer.glyphs, &font, text, x, baseline, color, end)
            };
            let behind = put(&word.text, left, palette.name);
            let (takes, gives) = beside(&font, word, (end - left) / font.cell_width);
            put(&takes, behind, palette.secondary);
            let width = label::width(&font, &gives) * font.cell_width;
            put(&gives, end - width, palette.dim);
        }
        if viewport.describes {
            let name = self.word("Suggestions", "Vorschläge");
            let list = Part::new(Role::List, name, places.area()).keyed("words");
            // It lies over the text, as a box does.
            frame.overlay.parts.push(list.with(told));
        }
        frame.layers.push(layer);
    }

    /// What a screen reader is told of the `word` in row `index` of what is `shown`.
    fn told(&self, word: &Suggestion, (index, shown): (usize, &Shown), area: Rect) -> Part {
        let own = Part::new(Role::ListItem, word.text.as_str(), area).keyed(index);
        let own = own.placed(index, shown.words.len());
        // While one types it is said, and could be taken for what was typed.
        let mut about = self.word("suggestion", "Vorschlag");
        if let Some(kind) = word.kind {
            let kind = match kind {
                Kind::Function => self.word("function", "Funktion"),
                Kind::Type | Kind::More => self.word("type", "Typ"),
                Kind::Field => self.word("property", "Eigenschaft"),
                Kind::Constant => self.word("constant", "Konstante"),
                Kind::Variable => self.word("variable", "Variable"),
                Kind::Module => self.word("module", "Modul"),
            };
            for more in [&*kind, &word.takes, &word.gives] {
                if !more.is_empty() {
                    about.push_str(", ");
                    about.push_str(more);
                }
            }
        }
        own.about(about).active(index == shown.choice.chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::viewport;

    #[test]
    fn a_long_function_is_cut_before_its_type_and_never_its_name() {
        let font = viewport(600).text;
        let word = |takes: &str, gives: &str| Suggestion {
            text: "tides".to_owned(),
            kind: Some(Kind::Function),
            takes: takes.to_owned(),
            gives: gives.to_owned(),
        };
        let shown = |own: &Suggestion, room: f32| {
            let (takes, gives) = beside(&font, own, room);
            let width = |text: &str| label::width(&font, text);
            // The name, what it takes, a gap and the type fit into the room.
            let gap = if gives.is_empty() { 0.0 } else { GAP };
            let all = 5.0 + width(&takes) + gap + width(&gives);
            assert!(
                all <= room.max(5.0) + 0.01,
                "{takes} {gives}: {all} of {room}"
            );
            format!("{takes}|{gives}")
        };
        let own = word("(days: usize, deep: bool)", "Vec<Tide>");
        assert_eq!(shown(&own, 41.0), "(days: usize, deep: bool)|Vec<Tide>");
        assert_eq!(shown(&own, 30.0), "(days: usize,\u{2026}|Vec<Tide>");
        assert_eq!(shown(&own, 17.0), "|Vec<Tide>");
        assert_eq!(shown(&own, 12.0), "|Vec<\u{2026}");
        assert_eq!(shown(&own, 5.0), "|");
        // A long type leaves room for what the function takes.
        let own = word("(days: usize)", &"T".repeat(60));
        let cut = format!("(days: usize)|{}\u{2026}", "T".repeat(23));
        assert_eq!(shown(&own, 60.0), cut);
        assert_eq!(shown(&word("", ""), 20.0), "|");
    }
}
