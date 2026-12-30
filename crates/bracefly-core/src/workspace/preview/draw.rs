//! What a preview looks like: everything that the layout placed, in the colours of the
//! window, as far as it is in sight.

use super::Preview;
use super::layout::{Fonts, Laid, Line, PAD, Run, Shape, Shown, Tone, is_boxed, level_of};
use crate::access::{Part, Role, put_in_order};
use crate::frame::{Color, Frame, Layer, Print, Rect, Viewport};
use crate::icons::Icon;
use crate::markdown::{Alert, Look};
use crate::theme::Palette;
use crate::workspace::sheet::Sheet;

/// The radius of the corners of a card with code, of code in a text, of the box of a
/// task and of the room of a picture.
const CARD: f32 = 9.0;
const CODE: f32 = 5.0;
const TASK: f32 = 4.0;
const GAP: f32 = 6.0;
/// The height of the box around code in a text.
const BOX: f32 = 21.0;
/// The radius of the corners of the tile with the icon of something new, and the side of
/// that icon.
const TILE: f32 = 8.0;
const ON_TILE: f32 = 17.0;

/// The colour of a note.
const fn of_note(note: Alert, palette: &Palette) -> Color {
    match note {
        Alert::Note => palette.rail_mark,
        Alert::Tip => palette.start,
        Alert::Important => palette.function,
        Alert::Warning => palette.changed,
        Alert::Caution => palette.failed,
    }
}

/// The colour of the letters of `run`.
fn of_run(run: &Run, palette: &Palette) -> Color {
    if run.link.is_some() && run.tone != Tone::Dim {
        return palette.rail_mark;
    }
    match run.tone {
        Tone::Text => palette.text,
        Tone::Quiet => palette.secondary,
        Tone::Dim => palette.dim,
        Tone::Token(kind) => palette.token(kind),
        Tone::Alert(note) => of_note(note, palette),
    }
}

/// Moves `area` up by what is scrolled.
fn scrolled(area: Rect, scroll: f32) -> Rect {
    Rect {
        y: area.y - scroll,
        ..area
    }
}

impl Preview {
    /// The preview in its part `view` of the window; the link `over` is under the
    /// pointer, and the chosen one has a ring while `has_keys`.
    pub(super) fn draw(&self, view: &Viewport, over: Option<usize>, has_keys: bool) -> Frame {
        let mut frame = Frame::default();
        let Some((_, laid)) = &self.laid else {
            return frame;
        };
        let whole = view.area();
        let unit = Fonts::of(view).unit;
        let mut sheet: Sheet<'_, usize> = Sheet::with_unit(view, whole, true, over, unit);
        let scroll = self.scroll.round();
        for (area, shape) in &laid.shapes {
            draw_shape(&mut sheet, scrolled(*area, scroll), *shape);
        }
        let chosen = self.chosen.filter(|_| has_keys);
        for line in &laid.lines {
            if sheet.shows(line.top - scroll, line.height) {
                draw_line(&mut sheet, laid, line, scroll, [over, chosen]);
            }
        }
        if let Some(link) = chosen {
            // Close around the letters, because others stand right beside them.
            let (out, thick) = (sheet.px(2.0), sheet.px(2.0).max(1.0));
            for area in laid.areas_of(link) {
                let around = Rect {
                    x: area.x - out,
                    width: 2.0f32.mul_add(out, area.width),
                    ..scrolled(area, scroll)
                };
                sheet.edge(around, view.palette().rail_mark, CODE, thick);
            }
        }
        let mut layers = sheet.into_layers();
        let prints = laid.pictures.iter().filter_map(|shown| {
            let area = scrolled(shown.area, scroll);
            let is_in_sight = area.y < whole.height && area.y + area.height > 0.0;
            is_in_sight.then(|| self.print(shown, area)).flatten()
        });
        let prints: Vec<Print> = prints.collect();
        if !prints.is_empty() {
            layers.insert(
                1,
                Layer {
                    clip: Some(whole),
                    prints,
                    ..Layer::default()
                },
            );
        }
        frame.layers = layers;
        if view.describes {
            let own = described(laid, scroll, whole, chosen);
            frame.parts.push(own.focused(has_keys && chosen.is_none()));
        }
        frame
    }

    /// The picture `shown` in `area`, once its pixels are there.
    fn print(&self, shown: &Shown, area: Rect) -> Option<Print> {
        Some(Print {
            bitmap: self.pictures.bitmap(shown)?,
            x: area.x,
            y: area.y,
        })
    }
}

/// The rows of the page that show, with its links, for whoever reads it aloud. The
/// link `chosen` has the keys.
fn described(laid: &Laid, scroll: f32, whole: Rect, chosen: Option<usize>) -> Part {
    let is_in_sight = |area: &Rect| area.y < whole.height && area.y + area.height > 0.0;
    let told = |line: &Line| {
        let first = line.pieces.first()?;
        let last = line.pieces.last()?;
        let area = Rect {
            x: first.x,
            y: line.top - scroll,
            width: last.x + last.width - first.x,
            height: line.height,
        };
        if !is_in_sight(&area) {
            return None;
        }
        // A blank between two looks belongs to neither of them.
        let mut text = String::new();
        let mut end = first.text.start;
        for piece in &line.pieces {
            let between = laid.text.get(end..piece.text.start);
            if between.is_some_and(|own| own.contains(char::is_whitespace)) {
                text.push(' ');
            }
            text.push_str(&laid.text[piece.text.clone()]);
            end = piece.text.end;
        }
        let level = level_of(laid.runs[first.run].style);
        let role = if level.is_some() {
            Role::Heading
        } else {
            Role::Label
        };
        let own = Part::new(role, text.trim(), area).keyed(first.text.start);
        let links = line.pieces.iter().filter_map(|piece| {
            let link = laid.runs[piece.run].link?;
            let area = Rect {
                x: piece.x,
                width: piece.width,
                ..area
            };
            let own = Part::new(Role::Link, &laid.text[piece.text.clone()], area);
            Some(own.keyed(link).focused(chosen == Some(link)))
        });
        let own = own.with(links);
        Some(match level {
            Some(level) => own.deep(level),
            None => own,
        })
    };
    // Each card is read to its end before the one beside it.
    let cards = laid.cards.iter().filter_map(|card| {
        let area = scrolled(card.area, scroll);
        let lines = laid.lines[card.lines.clone()].iter().filter_map(told);
        let own = Part::new(Role::Group, &*card.name, area).keyed(("card", &card.name));
        is_in_sight(&area).then(|| own.with(lines))
    });
    let is_in_card = |index: usize| laid.cards.iter().any(|card| card.lines.contains(&index));
    let lines = laid.lines.iter().enumerate();
    let lines = lines.filter(|(index, _)| !is_in_card(*index));
    let lines = lines.filter_map(|(_, line)| told(line));
    let ticks = laid.shapes.iter().filter_map(|(area, shape)| {
        let Shape::Task(is_done) = shape else {
            return None;
        };
        let area = scrolled(*area, scroll);
        let own = Part::new(Role::CheckBox, "", area).on(*is_done);
        is_in_sight(&area).then(|| own.enabled(false))
    });
    let pictures = laid.pictures.iter().filter_map(|shown| {
        let area = scrolled(shown.area, scroll);
        let name = shown.source.rsplit('/').next().unwrap_or_default();
        is_in_sight(&area).then(|| Part::new(Role::Picture, name, area))
    });
    let mut parts: Vec<Part> = lines.chain(cards).chain(ticks).chain(pictures).collect();
    put_in_order(&mut parts, |part| part);
    Part::new(Role::Group, "", whole)
        .keyed("preview")
        .with(parts)
}

fn draw_shape(sheet: &mut Sheet<'_, usize>, area: Rect, shape: Shape) {
    let palette = sheet.palette;
    let thin = sheet.thin();
    match shape {
        Shape::Card | Shape::Gap => {
            let radius = if shape == Shape::Card { CARD } else { GAP };
            sheet.fill(area, palette.card, radius);
            sheet.edge(area, palette.card_line, radius, thin);
        }
        Shape::Head => sheet.fill(area, palette.card, 0.0),
        Shape::Border => sheet.fill(area, palette.card_line, 0.0),
        Shape::Rule => sheet.fill(area, palette.border, 0.0),
        Shape::Bar(note) => {
            let color = note.map_or(palette.field_line, |note| of_note(note, palette));
            sheet.fill(area, color, 1.5);
        }
        Shape::Bullet(depth) => match depth {
            0 => sheet.fill(area, palette.secondary, area.width),
            1 => sheet.edge(area, palette.secondary, area.width, thin),
            _ => sheet.fill(area, palette.secondary, 0.0),
        },
        Shape::Task(true) => {
            sheet.fill(area, palette.accent, TASK);
            let side = area.width / sheet.px(1.0).max(1.0);
            sheet.icon(area, Icon::Done, side, palette.on_accent);
        }
        Shape::Task(false) => {
            sheet.fill(area, palette.field, TASK);
            sheet.edge(area, palette.field_line, TASK, thin);
        }
        Shape::Logo => {
            let side = area.width / sheet.px(1.0).max(1.0);
            sheet.icon(area, Icon::Logo, side, palette.name);
        }
        Shape::Tile(icon) => {
            sheet.fill(area, palette.chosen, TILE);
            sheet.icon(area, icon, ON_TILE, palette.rail_mark);
        }
    }
}

/// Draws a row of letters. The links `marked` are underlined.
fn draw_line(
    sheet: &mut Sheet<'_, usize>,
    laid: &Laid,
    line: &Line,
    scroll: f32,
    marked: [Option<usize>; 2],
) {
    let palette = sheet.palette;
    let thin = sheet.thin();
    let baseline = line.baseline - scroll;
    for piece in &line.pieces {
        let run = &laid.runs[piece.run];
        let color = of_run(run, palette);
        if is_boxed(run.look) {
            let (pad, height) = (sheet.px(PAD), sheet.px(BOX).min(line.height));
            let area = Rect {
                x: piece.x - pad,
                y: line.top - scroll + ((line.height - height) / 2.0).round(),
                width: 2.0f32.mul_add(pad, piece.width),
                height,
            };
            let (ground, edge) = if run.look.has(Look::KEY) {
                (palette.field, palette.field_line)
            } else {
                (palette.card, palette.card_line)
            };
            sheet.fill(area, ground, CODE);
            sheet.edge(area, edge, CODE, thin);
        }
        let stroke = |y: f32| Rect {
            x: piece.x,
            y: y.round(),
            width: piece.width,
            height: thin,
        };
        if run.look.has(Look::STRUCK) {
            let size = sheet.font(run.style).size;
            sheet.fill(stroke(0.28f32.mul_add(-size, baseline)), color, 0.0);
        }
        if run.link.is_some() && marked.contains(&run.link) {
            sheet.fill(stroke(baseline + sheet.px(2.0)), color, 0.0);
        }
        let text = &laid.text[piece.text.clone()];
        sheet.put(text, run.style, piece.x, baseline, color);
    }
}
