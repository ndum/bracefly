//! What a function takes, above a call while somebody writes it: it comes with the
//! bracket or a comma, and by a command wherever the cursor stands in a call. What
//! is typed at the moment stands out in it.

use super::Workspace;
use crate::access::{Part, Role};
use crate::frame::{Color, FontMetrics, FontUse, Frame, Layer, Quad, Rect, Viewport};
use crate::lang::Language;
use crate::names::{Call, Way};
use crate::ui::{Command, Event, Key, Modifiers, Platform};
use crate::workspace::label;
use crate::workspace::overlay::{draw_box, row_height};
use crate::workspace::slot::Slot;

/// The most ways to call a function that show.
const WAYS: usize = 4;
/// The widest box, in cells of the text, and the room before a type in it.
const WIDEST: f32 = 90.0;
const GAP: f32 = 2.0;
/// What stands for the things before those that show.
const MORE: &str = "\u{2026}, ";

/// The call around the cursor.
#[derive(Debug)]
pub(super) struct Hint {
    /// The tab, and the call in its text.
    tab: u64,
    call: Call,
    /// The ways to call the function, and those that a thread is looking for.
    ways: Vec<Way>,
    coming: Option<Slot<Vec<Way>>>,
    /// How many times the files of the folder had been read by then.
    readings: u64,
}

impl Hint {
    /// The ways that show, each with the place in it that is typed: those that have
    /// one come first.
    pub(super) fn shown(&self) -> Vec<(&Way, Option<usize>)> {
        let mut ways: Vec<_> = { self.ways.iter() }
            .map(|way| (way, way.place_in(&self.call)))
            .collect();
        ways.sort_by_key(|(way, place)| place.is_none() && !way.takes.is_empty());
        ways.truncate(WAYS);
        ways
    }
}

/// A piece of a row: its text, its colour, and whether it is what is typed.
type Piece<'a> = (&'a str, Color, bool);

/// The pieces of `way` before its type in `room` cells, where what stands before the
/// `place` that is typed goes first.
fn pieces_of<'a>(
    font: &FontMetrics,
    (way, place): (&'a Way, Option<usize>),
    room: f32,
    viewport: &Viewport,
) -> Vec<Piece<'a>> {
    let palette = viewport.palette();
    let from = |first: usize| {
        let mut pieces = vec![
            (way.name.as_str(), palette.name, false),
            ("(", palette.secondary, false),
        ];
        if first > 0 {
            pieces.push((MORE, palette.dim, false));
        }
        for (index, own) in way.takes.iter().enumerate().skip(first) {
            if index > first {
                pieces.push((", ", palette.secondary, false));
            }
            let is_typed = place == Some(index);
            let color = if is_typed {
                palette.name
            } else {
                palette.secondary
            };
            pieces.push((own, color, is_typed));
        }
        pieces.push((")", palette.secondary, false));
        pieces
    };
    // What is typed has to show, wherever it stands.
    let place = place.unwrap_or(0);
    let reaches = |first: usize| {
        let pieces = from(first);
        let last = pieces.iter().position(|(.., is_typed)| *is_typed);
        let before = &pieces[..last.map_or(0, |last| last + 1)];
        before
            .iter()
            .map(|(text, ..)| label::width(font, text))
            .sum::<f32>()
            <= room
    };
    let first = (0..=place).find(|first| reaches(*first)).unwrap_or(place);
    from(first)
}

impl Workspace {
    /// Follows the call around the cursor with `event`; returns whether what shows of
    /// it can have changed.
    pub(in crate::workspace) fn follow_parameters(
        &mut self,
        event: &Event,
        platform: &mut dyn Platform,
    ) -> bool {
        let before = self.completing.hint.take();
        let had = before.as_ref().is_some_and(|hint| !hint.ways.is_empty());
        let is_typed = matches!(event, Event::Text(text) if text.ends_with(['(', ',']))
            && self.settings().completes_words();
        let is_asked = matches!(event, Event::Command(Command::ShowParameters));
        let is_over = matches!(
            event,
            Event::Focus(false)
                | Event::MenuOpen(Some(_))
                | Event::Key {
                    key: Key::Escape,
                    ..
                }
        );
        if is_over || !(before.is_some() || is_typed || is_asked) || !self.types_in_text() {
            return had;
        }
        let Some((tab, version, (call, language, is_code))) = self.open_call() else {
            return had;
        };
        let is_same = |hint: &Hint| {
            hint.tab == tab && hint.call.bracket == call.bracket && hint.call.start == call.start
        };
        let readings = self.completing.files.readings;
        let mut hint = match before {
            Some(hint) if is_same(&hint) && hint.readings == readings => Hint { call, ..hint },
            None if !is_code && !is_asked => return had,
            before => Hint {
                tab,
                coming: self.gather_ways((version, language), call.bracket, platform),
                // The files of the folder can have more of the same function.
                ways: { before.filter(is_same) }.map_or_else(Vec::new, |hint| hint.ways),
                call,
                readings,
            },
        };
        if let Some(ways) = hint.coming.as_ref().and_then(Slot::take) {
            (hint.ways, hint.coming) = (ways, None);
        }
        let has = !hint.ways.is_empty();
        self.completing.hint = Some(hint);
        had || has
    }

    /// The call around the cursor of the active text, with the tab and the version of
    /// the text.
    fn open_call(&self) -> Option<(u64, u64, (Call, Language, bool))> {
        let tab = self.tabs.active()?;
        let mut document = tab.doc_mut();
        let view = document.view_of(tab.id);
        let call = view.open_call()?;
        Some((tab.id, view.text_version(), call))
    }

    /// Closes the box when `event` is Escape; returns whether it was open.
    pub(super) fn closes_parameters(&mut self, event: &Event) -> bool {
        let is_escape = matches!(event, Event::Key { key: Key::Escape, modifiers }
            if *modifiers == Modifiers::default());
        let shows = { self.completing.hint.as_ref() }.is_some_and(|hint| !hint.ways.is_empty());
        if is_escape && shows {
            self.completing.hint = None;
            return true;
        }
        false
    }

    /// Draws the box above the line of the call.
    pub(in crate::workspace) fn draw_parameters(&self, viewport: &Viewport, frame: &mut Frame) {
        let Some(hint) = &self.completing.hint else {
            return;
        };
        let ways = hint.shown();
        let Some((area, text)) = self.text_area(viewport).filter(|_| !ways.is_empty()) else {
            return;
        };
        let Some(tab) = self.tabs.active().filter(|tab| tab.id == hint.tab) else {
            return;
        };
        let cell = tab
            .doc_mut()
            .view_of(tab.id)
            .rect_of(hint.call.start, &text);
        let Some(cell) = cell else {
            return;
        };
        let font = Self::list_font(viewport);
        let inset = (4.0 * viewport.scale).round() + viewport.chrome.inset;
        let padding = (4.0 * viewport.scale).round();
        let room = (area.width - 2.0 * inset) / font.cell_width;
        let room = room.min(WIDEST);
        let rows: Vec<(Vec<Piece<'_>>, &str)> = { ways.iter() }
            .map(|(way, place)| {
                (
                    pieces_of(&font, (way, *place), room, viewport),
                    way.gives.as_str(),
                )
            })
            .collect();
        let width_of = |(pieces, gives): &(Vec<Piece<'_>>, &str)| {
            let taken: f32 = pieces
                .iter()
                .map(|(text, ..)| label::width(&font, text))
                .sum();
            let behind = if gives.is_empty() {
                0.0
            } else {
                GAP + label::width(&font, gives)
            };
            taken + behind
        };
        let widest = rows.iter().map(width_of).fold(0.0, f32::max).min(room);
        let line = row_height(viewport);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let height = rows.len() as f32 * line + 2.0 * padding;
        let width = (widest * font.cell_width + 2.0 * inset).ceil();
        let x = (area.x + cell.x - inset).round();
        let own = Rect {
            x: x.min(area.x + area.width - width).max(area.x),
            y: (area.y + cell.y - height).round(),
            width,
            height,
        };
        // The list of words can need the room above the line.
        let list = self.completion_area(viewport);
        let is_free = list.is_none_or(|list| list.y >= own.y + own.height);
        if own.y < area.y || !is_free {
            return;
        }
        let palette = viewport.palette();
        let mut layer = Layer {
            font: if font == viewport.text {
                FontUse::TEXT
            } else {
                FontUse::INTERFACE
            },
            ..Layer::default()
        };
        draw_box(own, viewport.chrome.radius, viewport, &mut layer);
        let end = own.x + own.width - inset;
        for (index, (pieces, gives)) in rows.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let top = own.y + padding + index as f32 * line;
            let baseline = label::baseline_in(&font, top, line);
            let mut x = own.x + inset;
            for (text, color, is_typed) in pieces {
                let next = label::put(&mut layer.glyphs, &font, text, x, baseline, *color, end);
                if *is_typed {
                    let beside = (font.cell_width / 3.0).round();
                    let ground = Rect {
                        x: x - beside,
                        y: top + padding / 2.0,
                        width: next - x + 2.0 * beside,
                        height: line - padding,
                    };
                    let quad = Quad::round(ground, palette.chosen, viewport.chrome.corner);
                    layer.quads.push(quad);
                }
                x = next;
            }
            let behind = x + GAP * font.cell_width;
            label::put(
                &mut layer.glyphs,
                &font,
                gives,
                behind,
                baseline,
                palette.dim,
                end,
            );
        }
        if viewport.describes {
            let (way, place) = ways[0];
            let whole = format!("{}({}) {}", way.name, way.takes.join(", "), way.gives);
            let part = Part::new(Role::Label, whole.trim_end(), own).keyed("parameters");
            let typed = place.map_or("", |place| way.takes[place].as_str());
            frame.overlay.parts.push(part.about(typed).live());
        }
        frame.layers.push(layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::viewport;

    #[test]
    fn what_is_typed_shows_wherever_it_stands() {
        let viewport = viewport(600);
        let takes: Vec<String> = (0..20).map(|at| format!("value{at:02}: usize")).collect();
        let way = Way {
            name: "draw".to_owned(),
            takes,
            gives: String::new(),
        };
        let shown = |place: Option<usize>, room: f32| {
            let pieces = pieces_of(&viewport.text, (&way, place), room, &viewport);
            let typed = pieces.iter().position(|(.., is_typed)| *is_typed);
            let text: String = pieces.iter().map(|(text, ..)| *text).collect();
            if let Some(typed) = typed {
                let before: String = pieces[..=typed].iter().map(|(text, ..)| *text).collect();
                assert!(label::width(&viewport.text, &before) <= room, "{before}");
                assert_eq!(pieces[typed].0, way.takes[place.unwrap_or(0)]);
            }
            text
        };
        assert!(shown(Some(0), 60.0).starts_with("draw(value00: usize, value01"));
        assert!(shown(Some(2), 60.0).starts_with("draw(value00: usize, value01"));
        assert!(shown(Some(9), 60.0).starts_with("draw(\u{2026}, value07: usize"));
        assert!(shown(Some(19), 60.0).ends_with("value19: usize)"));
        // One that takes less than what is typed shows from its start.
        assert!(shown(None, 60.0).starts_with("draw(value00"));
    }
}
