//! The text fields and the toggles that the search bar and the panel of the
//! folder search share: where a field is, how it looks with its text, its
//! selection and its caret, and what typing, the clipboard and undo do in it.
//! The text of a field and its caret are an [`Input`]. The box at the top of
//! the window and the name field of the tree have such a text of one line.

use std::ops::Range;

use super::describing::name_of;
use super::input::Input;
use super::label;
use crate::access::{Part, Role, Row, Text};
use crate::composition::underline;
use crate::frame::{Caret, Color, Fill, FontMetrics, Layer, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::{Command, Event, Key, Language, Platform};
use crate::unicode;

/// The most lines of a field that show at once.
pub(super) const SHOWN_LINES: usize = 5;
/// The width that a field keeps for its text beside its toggles, in cells.
const TEXT_CELLS: f32 = 6.0;
/// The toggles for the options of a search with their labels: Match Case, Words
/// and Regex.
pub(super) const OPTIONS: [(Command, &str); 3] = [
    (Command::ToggleMatchCase, "Cc"),
    (Command::ToggleWholeWords, "W"),
    (Command::ToggleRegex, ".*"),
];
/// The cross that closes a bar or a panel.
pub(super) const CLOSE: char = '\u{D7}';

/// Whether the point `(x, y)` lies in `rect`.
pub(super) fn contains(rect: &Rect, x: f32, y: f32) -> bool {
    (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y)
}

/// Adds `rect` of the bar or panel that begins at `top` to `layer` in
/// `color`.
pub(super) fn push(layer: &mut Layer, top: f32, rect: Rect, color: Color) {
    layer.quads.push(Quad {
        rect: Rect {
            y: top + rect.y,
            ..rect
        },
        color,
        ..Quad::default()
    });
}

/// Draws a toggle into `layer`: its label in its rectangle, marked while it
/// is on.
pub(super) fn draw_toggle(
    rect: &Rect,
    label: &str,
    on: bool,
    viewport: &Viewport,
    top: f32,
    layer: &mut Layer,
) {
    let palette = viewport.palette();
    if on {
        let area = Rect {
            y: top + rect.y,
            ..*rect
        };
        let radius = (viewport.chrome.corner / 2.0).round();
        layer.quads.push(Quad::round(area, palette.chosen, radius));
    }
    let color = if on { palette.name } else { palette.dim };
    let right = rect.x + rect.width;
    let left = rect.x + viewport.interface.cell_width / 2.0;
    let baseline = top + rect.y + viewport.interface.ascent;
    label::put(
        &mut layer.glyphs,
        &viewport.interface,
        label,
        left,
        baseline,
        color,
        right,
    );
}

/// The toggle for `command`, which has the shortcut `keys` and lies in `rect` of the bar or
/// panel at `top`, for whoever reads it aloud.
pub(super) fn describe_toggle(
    rect: &Rect,
    (command, keys): (Command, &str),
    on: bool,
    language: Language,
    (viewport, top): (&Viewport, f32),
    layer: &mut Layer,
) {
    if viewport.describes {
        let area = Rect {
            y: top + rect.y,
            ..*rect
        };
        let name = name_of(command, language);
        let own = Part::new(Role::Toggle, name, area).on(on);
        layer.parts.push(own.unnamed(keys));
    }
}

/// What an event did to a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edited {
    /// The text changed.
    Text,
    /// The caret or the selection moved.
    Caret,
    /// Nothing, though the event was one for the field.
    Nothing,
}

/// Hands `event` to the field `input`: typing, the keys of a text field, a
/// new line with Ctrl+Shift+Enter (⇧ ⌘ ⏎), the clipboard, Select All and
/// undo. `None` for an event that is not the field's, such as Up on its
/// first line.
pub(super) fn edit(
    input: &mut Input,
    event: &Event,
    platform: &mut dyn Platform,
) -> Option<Edited> {
    let changed = match event {
        Event::Text(text) => input.insert(text, true),
        Event::Key {
            key: Key::Enter,
            modifiers,
        } if modifiers.control && modifiers.shift => input.insert("\n", false),
        Event::Key { key, modifiers } => {
            if input.key(*key, *modifiers)? {
                true
            } else {
                return Some(Edited::Caret);
            }
        }
        Event::Command(command @ (Command::Copy | Command::Cut)) => {
            let selected = input.selected();
            if selected.is_empty() {
                return Some(Edited::Nothing);
            }
            let is_there = platform.set_clipboard_text(&selected);
            is_there && *command == Command::Cut && input.insert("", false)
        }
        Event::Command(Command::Paste) => platform
            .clipboard_text()
            .is_some_and(|text| input.insert(&text, false)),
        Event::Command(Command::SelectAll) => {
            input.select_all();
            return Some(Edited::Caret);
        }
        Event::Command(Command::Undo) => input.undo(),
        Event::Command(Command::Redo) => input.redo(),
        _ => return None,
    };
    Some(if changed {
        Edited::Text
    } else {
        Edited::Nothing
    })
}

/// Hands `event` to the field `input` of one line as [`edit`] does: typed
/// text comes without line breaks, and pasted text is its first line with
/// something in it.
pub(super) fn edit_line(
    input: &mut Input,
    event: &Event,
    platform: &mut dyn Platform,
) -> Option<Edited> {
    let (text, typing) = match event {
        Event::Text(text) => (text.clone(), true),
        Event::Command(Command::Paste) => {
            let text = platform.clipboard_text().unwrap_or_default();
            let line = text.lines().find(|line| !line.trim().is_empty());
            (line.unwrap_or_default().to_owned(), false)
        }
        _ => return edit(input, event, platform),
    };
    let line: String = text
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    Some(if !line.is_empty() && input.insert(&line, typing) {
        Edited::Text
    } else {
        Edited::Nothing
    })
}

/// The mark of a button that opens a list, in the middle of `area`: at the left
/// end of a field it opens what was typed there before.
pub(super) fn list_mark(area: &Rect, color: Color, viewport: &Viewport) -> Mark {
    let size = (viewport.chrome.icon * 0.75).round();
    Mark {
        icon: Icon::Opened,
        x: (area.x + (area.width - size) / 2.0).round(),
        y: (area.y + (area.height - size) / 2.0).round(),
        size,
        color,
    }
}

/// The width of the caret of a field, in physical pixels.
fn caret_width(viewport: &Viewport) -> f32 {
    (2.0 * viewport.scale).round().max(1.0)
}

/// Where the text of a field is, in physical pixels from the top left corner
/// of the bar, panel or window it lies in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TextPlaces {
    /// The left and right edges.
    pub(super) left: f32,
    pub(super) right: f32,
    /// The top of the first line shown.
    pub(super) top: f32,
    /// How many lines show.
    pub(super) lines: usize,
}

/// A grapheme cluster of a line of a field.
struct Cluster {
    text: String,
    /// Its characters, counted from the start of the line.
    characters: Range<usize>,
    /// Its cells, counted likewise.
    cells: Range<f32>,
}

/// The grapheme clusters of `line`, which shows in `font`.
fn clusters(line: &[char], font: &FontMetrics) -> Vec<Cluster> {
    let line: String = line.iter().collect();
    let (mut character, mut cell) = (0, 0.0);
    let clusters = unicode::clusters(&line).map(|text| {
        let (first, left) = (character, cell);
        character += text.chars().count();
        cell += font.taken(text);
        Cluster {
            text: text.to_owned(),
            characters: first..character,
            cells: left..cell,
        }
    });
    clusters.collect()
}

impl TextPlaces {
    /// The first line of `input` shown, so that the caret's shows.
    fn first_line(&self, input: &Input) -> usize {
        let (line, _) = input.line_and_column(input.caret());
        (line + 1).saturating_sub(self.lines)
    }

    /// How many cells the field shows of a line, at least one.
    fn cells(&self, viewport: &Viewport) -> f32 {
        // Edges that were added up may miss a cell by a trifle.
        ((self.right - self.left) / viewport.interface.cell_width + 0.01).max(1.0)
    }

    /// How many cells the lines of `input` are moved to the left, so that
    /// the caret shows with a cell behind it. The line that holds it begins
    /// with a whole cluster then.
    fn offset(&self, input: &Input, viewport: &Viewport) -> f32 {
        let (line, column) = input.line_and_column(input.caret());
        let before = clusters(&input.lines()[line].1[..column], &viewport.interface);
        let caret = before.last().map_or(0.0, |cluster| cluster.cells.end);
        let hidden = caret + 1.0 - self.cells(viewport);
        if hidden <= 0.0 {
            return 0.0;
        }
        let mut starts = before.iter().map(|cluster| cluster.cells.start);
        starts.find(|start| *start >= hidden).unwrap_or(caret)
    }

    /// The place in `input` nearest to the point `(x, y)`.
    pub(super) fn index_at(&self, input: &Input, x: f32, y: f32, viewport: &Viewport) -> usize {
        let font = viewport.interface;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a row of the field, not negative"
        )]
        let row = ((y - self.top) / font.line_height).max(0.0) as usize;
        let cell = (x - self.left) / font.cell_width + self.offset(input, viewport);
        let lines = input.lines();
        let (start, characters) = lines[(self.first_line(input) + row).min(lines.len() - 1)];
        let clusters = clusters(characters, &font);
        let middle = |cells: &Range<f32>| f32::midpoint(cells.start, cells.end);
        let behind = clusters
            .iter()
            .find(|cluster| middle(&cluster.cells) > cell);
        start + behind.map_or(characters.len(), |cluster| cluster.characters.start)
    }

    /// What stands in the field `name`, whose box is `area`, for whoever reads it
    /// aloud.
    pub(super) fn described(
        &self,
        (name, area): (&str, Rect),
        input: &Input,
        keys: bool,
        viewport: &Viewport,
        top: f32,
    ) -> Part {
        let font = &viewport.interface;
        let offset = self.offset(input, viewport);
        let end = offset + self.cells(viewport);
        let first = self.first_line(input);
        let lines = input.lines();
        let count = lines.len();
        let shown = lines.into_iter().enumerate().skip(first).take(self.lines);
        let rows = shown.map(|(row, (start, characters))| {
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let y = top + self.top + (row - first) as f32 * font.line_height;
            let left = |at: f32| self.left + (at - offset) * font.cell_width;
            let begin = input.bytes_before(start);
            let mut stops = Vec::new();
            let mut byte = begin;
            let (mut from, mut to) = (None, begin);
            // Where the field begins to show it, also where no whole cluster has room.
            let mut at_left = None;
            for cluster in clusters(characters, font) {
                let after = byte + cluster.text.len();
                if cluster.cells.start >= offset {
                    at_left.get_or_insert(byte);
                }
                if cluster.cells.start >= offset && cluster.cells.end <= end {
                    from.get_or_insert(byte);
                    stops.push((byte, left(cluster.cells.start)));
                    (to, byte) = (after, after);
                    // The next one begins where this one ends.
                    stops.push((after, left(cluster.cells.end)));
                    stops.dedup_by_key(|(at, _)| *at);
                } else {
                    byte = after;
                }
            }
            if stops.is_empty() {
                stops.push((at_left.unwrap_or(byte), self.left));
            }
            Row {
                bytes: from.unwrap_or(begin)..to,
                // The line feed belongs to its line.
                end: byte + usize::from(row + 1 < count),
                rect: Rect {
                    x: self.left,
                    y,
                    width: self.right - self.left,
                    height: font.line_height,
                },
                stops,
            }
        });
        let text = Text {
            rows: rows.collect(),
            ..input.described()
        };
        let mut part = Part::new(Role::Field, name, area).focused(keys);
        part.text = Some(Box::new(text));
        part
    }

    /// Draws `hint` where the text of the empty field would be, right after
    /// the caret.
    pub(super) fn draw_hint(&self, hint: &str, viewport: &Viewport, top: f32, layer: &mut Layer) {
        label::put(
            &mut layer.glyphs,
            &viewport.interface,
            hint,
            self.left + caret_width(viewport),
            top + self.top + viewport.interface.ascent,
            viewport.palette().dim,
            self.right,
        );
    }

    /// Draws `input` and, while it has the `keys`, its selection and its
    /// caret into `layer`; what the field lies in begins at `top`.
    pub(super) fn draw(
        &self,
        input: &Input,
        keys: bool,
        viewport: &Viewport,
        top: f32,
        layer: &mut Layer,
    ) {
        let composed = input.with_composed();
        let (input, composed, chosen) = match &composed {
            Some((own, composed, chosen)) => (own, composed.clone(), chosen.clone()),
            None => (input, 0..0, 0..0),
        };
        let mut lines = Vec::new();
        let palette = viewport.palette();
        let font = viewport.interface;
        let cell = font.cell_width;
        // The cells of a line that show, and where one of them begins.
        let offset = self.offset(input, viewport);
        let end = offset + self.cells(viewport);
        let left = |at: f32| self.left + (at - offset) * cell;
        let first = self.first_line(input);
        let selection = if keys { input.selection() } else { (0, 0) };
        let mut caret = None;
        for (row, (start, characters)) in input
            .lines()
            .into_iter()
            .enumerate()
            .skip(first)
            .take(self.lines)
        {
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let y = self.top + (row - first) as f32 * font.line_height;
            let clusters = clusters(characters, &font);
            for cluster in &clusters {
                let (at, cells) = (start + cluster.characters.start, &cluster.cells);
                if cells.start >= offset && cells.end <= end {
                    let x = left(cells.start);
                    if (selection.0..selection.1).contains(&at) {
                        let selected = Rect {
                            x,
                            y,
                            width: left(cells.end) - x,
                            height: font.line_height,
                        };
                        push(layer, top, selected, palette.selection);
                    }
                    if composed.contains(&at) {
                        let is_chosen = chosen.contains(&at);
                        lines.push(Rect {
                            x,
                            width: left(cells.end) - x,
                            ..underline(&font, viewport.scale, top + y, is_chosen)
                        });
                    }
                    let baseline = top + y + font.ascent;
                    label::put(
                        &mut layer.glyphs,
                        &viewport.interface,
                        &cluster.text,
                        x,
                        baseline,
                        palette.name,
                        f32::MAX,
                    );
                }
                if at == input.caret() {
                    caret = Some((cells.start, y));
                }
            }
            if input.caret() == start + characters.len() {
                let cells = clusters.last().map_or(0.0, |cluster| cluster.cells.end);
                caret = Some((cells, y));
            }
        }
        // It lies over the selection.
        if let Some((cells, y)) = caret.filter(|(cells, _)| keys && *cells >= offset) {
            let rect = Rect {
                x: left(cells).round(),
                y: top + y,
                width: caret_width(viewport),
                height: font.line_height,
            };
            for line in &lines {
                push(layer, 0.0, *line, palette.name);
            }
            push(layer, 0.0, rect, palette.cursor);
            let all = lines.first().zip(lines.last());
            let composed = all.map(|(first, last)| Rect {
                x: first.x,
                width: last.x + last.width - first.x,
                ..rect
            });
            layer.caret = Some(Caret { rect, composed });
        }
    }
}

/// Where a field is, in physical pixels from the top left corner of the bar
/// or panel it lies in.
pub(super) struct FieldPlaces {
    /// The box of the field.
    pub(super) field: Rect,
    /// The button of its remembered texts.
    pub(super) recall: Rect,
    /// Its text.
    pub(super) text: TextPlaces,
}

impl FieldPlaces {
    /// The box and the button of the field in the window, where the bar or
    /// panel begins at `(left, top)`.
    pub(super) fn in_window(&self, left: f32, top: f32) -> (Rect, Rect) {
        let moved = |rect: Rect| Rect {
            x: rect.x + left,
            y: rect.y + top,
            ..rect
        };
        (moved(self.field), moved(self.recall))
    }

    /// The places of the box `field` with its first line at `text_top` and
    /// its text ending before `right`, where its toggles begin.
    pub(super) fn new(field: Rect, text_top: f32, right: f32, viewport: &Viewport) -> Self {
        let font = viewport.interface;
        let inner = (4.0 * viewport.scale).round();
        let recall = Rect {
            x: field.x,
            y: text_top,
            width: (2.0 * font.cell_width).round(),
            height: font.line_height,
        };
        // The lines of text that the box has room for.
        let text = field.height - 2.0 * (text_top - field.y);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few lines, not negative"
        )]
        let lines = (text / font.line_height).round().max(1.0) as usize;
        Self {
            field,
            recall,
            text: TextPlaces {
                left: recall.x + recall.width,
                right: right - inner,
                top: text_top,
                lines,
            },
        }
    }

    /// Tells `layer` of the field `name` and of its button for what was typed there
    /// before.
    pub(super) fn describe(
        &self,
        name: &str,
        (input, keys): (&Input, bool),
        language: Language,
        (viewport, top): (&Viewport, f32),
        layer: &mut Layer,
    ) {
        if !viewport.describes {
            return;
        }
        let (area, button) = self.in_window(0.0, top);
        let own = self
            .text
            .described((name, area), input, keys, viewport, top);
        let recent = language.pick("Recent Entries", "Frühere Einträge");
        let recent = Part::new(Role::Button, recent, button).keyed(name);
        let recent = recent.unnamed("");
        layer.parts.extend([own, recent]);
    }

    /// Whether the point `(x, y)` is over the text of the field, between its
    /// button and its toggles.
    pub(super) fn is_over_text(&self, x: f32, y: f32) -> bool {
        contains(&self.field, x, y) && (self.text.left..self.text.right).contains(&x)
    }

    /// Whether the text has the room that it keeps beside toggles, which
    /// give way in a narrower field.
    pub(super) fn has_room(&self, viewport: &Viewport) -> bool {
        self.text.right - self.text.left >= TEXT_CELLS * viewport.interface.cell_width
    }

    /// Draws the field with `input`, its edge in `edge` and, while it has
    /// the `keys`, its selection and its caret into `layer`; the bar or
    /// panel begins at `top`.
    pub(super) fn draw(
        &self,
        input: &Input,
        keys: bool,
        edge: Color,
        viewport: &Viewport,
        top: f32,
        layer: &mut Layer,
    ) {
        let palette = viewport.palette();
        let thin = viewport.scale.round().max(1.0);
        let area = Rect {
            y: top + self.field.y,
            ..self.field
        };
        let radius = viewport.chrome.corner;
        let ring = Quad::round(area, edge, radius).filled(Fill::Edge(thin));
        layer
            .quads
            .extend([Quad::round(area, palette.field, radius), ring]);
        let button = Rect {
            y: top + self.recall.y,
            ..self.recall
        };
        layer.icons.push(list_mark(&button, palette.dim, viewport));
        self.text.draw(input, keys, viewport, top, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::{Input, TextPlaces};
    use crate::frame::Layer;
    use crate::ui::{Key, Modifiers};
    use crate::workspace::driven::window;

    #[test]
    fn a_cluster_shows_and_is_hit_as_a_whole() {
        let viewport = window();
        let palette = viewport.palette();
        // Room for `cells` cells of eight pixels from 10 on.
        let field = |cells: f32| TextPlaces {
            left: 10.0,
            right: 10.0 + cells * 8.0,
            top: 0.0,
            lines: 1,
        };
        let drawn = |cells: f32, input: &Input| {
            let mut layer = Layer::default();
            field(cells).draw(input, true, &viewport, 0.0, &mut layer);
            let glyphs = layer.glyphs.iter();
            let glyphs = glyphs.map(|glyph| (glyph.character, glyph.x));
            let quads = |color| {
                let quads = layer.quads.iter().filter(move |quad| quad.color == color);
                quads.map(|quad| (quad.rect.x, quad.rect.width))
            };
            (
                glyphs.collect::<Vec<_>>(),
                quads(palette.selection).collect::<Vec<_>>(),
                quads(palette.cursor).collect::<Vec<_>>(),
            )
        };
        // The cells 0, 1, 2 with 3, and 4.
        let mut input = Input::default();
        input.insert("ae\u{301}\u{1F469}\u{200D}\u{1F4BB}b", false);
        let (glyphs, selected, caret) = drawn(8.0, &input);
        let all = [
            ('a', 10.0),
            ('e', 18.0),
            ('\u{301}', 18.0),
            ('\u{1F469}', 26.0),
            ('\u{200D}', 26.0),
            ('\u{1F4BB}', 26.0),
            ('b', 42.0),
        ];
        assert_eq!(glyphs, all);
        assert_eq!((selected, caret), (vec![], vec![(50.0, 2.0)]));

        // The nearest edge of a cluster, and past the last one the end.
        for (x, index) in [
            (0.0, 0),
            (13.0, 0),
            (15.0, 1),
            (21.0, 1),
            (24.0, 3),
            (33.0, 3),
            (35.0, 6),
            (45.0, 6),
            (47.0, 7),
            (90.0, 7),
        ] {
            let hit = field(8.0).index_at(&input, x, 5.0, &viewport);
            assert_eq!(hit, index, "{x}");
        }

        // In three cells the end shows from a whole cluster on, and of an emoji
        // nothing where half of it would.
        let (glyphs, _, caret) = drawn(3.0, &input);
        assert_eq!(glyphs, [('b', 10.0)]);
        assert_eq!(caret, [(18.0, 2.0)]);
        let hit = field(3.0).index_at(&input, 11.0, 5.0, &viewport);
        assert_eq!(hit, 6);
        let (glyphs, ..) = drawn(4.0, &input);
        assert_eq!(glyphs.len(), 4);

        // A selection is as wide as its clusters.
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        input.key(Key::Left, Modifiers::default());
        input.key(Key::Left, shift);
        input.key(Key::Left, shift);
        let (glyphs, selected, caret) = drawn(8.0, &input);
        assert_eq!(glyphs, all);
        assert_eq!(selected, [(18.0, 8.0), (26.0, 16.0)]);
        assert_eq!(caret, [(18.0, 2.0)]);
    }
}
