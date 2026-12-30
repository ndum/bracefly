//! The row of Replace, which the search bar and the panel of the folder search
//! share: the field of the replacement with the toggle Preserve Case inside,
//! and beside it the buttons Replace, Replace All and Exclude.

use super::fields::{FieldPlaces, contains, describe_toggle, draw_toggle};
use super::input::Input;
use super::label;
use crate::access::{Part, Role};
use crate::frame::{Color, Layer, Quad, Rect, Viewport};
use crate::ui::{Command, Language};

/// The width of a field, in cells, that the buttons leave it in a narrow
/// window: its toggles take 13 of them.
const READABLE_CELLS: f32 = 32.0;
/// The label of the toggle Preserve Case.
const PRESERVE_LABEL: &str = "AB";

/// The buttons with their labels; Exclude reads Include on what is excluded
/// already.
fn buttons(language: Language, excluded: bool) -> [(Command, String); 3] {
    let exclude = if excluded {
        language.pick("Include", "Einschließen")
    } else {
        language.pick("Exclude", "Ausschließen")
    };
    [
        (Command::ReplaceMatch, language.pick("Replace", "Ersetzen")),
        (
            Command::ReplaceAll,
            language.pick("Replace All", "Alle ersetzen"),
        ),
        (Command::ExcludeMatch, exclude),
    ]
    .map(|(command, label)| (command, label.into_owned()))
}

/// The width of each button in cells. Exclude keeps that of the longer of
/// its two labels, so that nothing jumps.
fn widths(language: Language, viewport: &Viewport) -> impl Iterator<Item = (Command, f32)> {
    let width = |label: &str| label::width(&viewport.interface, label);
    buttons(language, false)
        .into_iter()
        .zip(buttons(language, true))
        .map(move |((command, label), (_, other))| {
            (command, width(&label).max(width(&other)) + 2.0)
        })
}

/// The room above and below the label of a button, which is as high as the
/// field beside it.
fn button_pad(viewport: &Viewport) -> f32 {
    (viewport.chrome.air * 0.6).round()
}

/// How wide a field may be that begins a cell from the left, so that all
/// buttons have room between it and `right`; in a narrow window those that
/// do not fit give way before the field gets too short to read.
pub(super) fn widest_field(right: f32, language: Language, viewport: &Viewport) -> f32 {
    let cell = viewport.interface.cell_width;
    let buttons: f32 = widths(language, viewport)
        .map(|(_, cells)| cells + 1.0)
        .sum();
    // Half a cell more, because each place is rounded.
    (right - (buttons + 1.5) * cell).max(READABLE_CELLS * cell)
}

/// Where the parts of the row are, in physical pixels from the top left
/// corner of the bar or panel it lies in.
pub(super) struct ReplacePlaces {
    pub(super) field: FieldPlaces,
    /// The toggle Preserve Case, where it has room.
    pub(super) preserve: Option<Rect>,
    /// The buttons that have room.
    pub(super) buttons: Vec<(Command, Rect)>,
}

/// What the row shows.
pub(super) struct Shown<'a> {
    /// The replacement.
    pub(super) input: &'a Input,
    /// The color of the edge of its field.
    pub(super) edge: Color,
    /// Whether the field has the keys.
    pub(super) keys: bool,
    pub(super) preserve_case: bool,
    /// The shortcut of that.
    pub(super) preserve_keys: &'a str,
    /// Whether what Exclude is for is excluded.
    pub(super) excluded: bool,
    pub(super) language: Language,
}

impl ReplacePlaces {
    /// The places of the row whose field has the box `field` with its first
    /// line at `row_top`; the buttons stand from `left` on, as many as end
    /// before `right`.
    pub(super) fn new(
        field: Rect,
        row_top: f32,
        (mut left, right): (f32, f32),
        language: Language,
        viewport: &Viewport,
    ) -> Self {
        let cell = viewport.interface.cell_width;
        let line = viewport.interface.line_height;
        let inner = (4.0 * viewport.scale).round();
        let toggle = (label::width(&viewport.interface, PRESERVE_LABEL) + 1.0) * cell;
        let preserve = Rect {
            x: (field.x + field.width - inner - toggle).round(),
            y: row_top,
            width: toggle.round(),
            height: line,
        };
        let mut buttons = Vec::new();
        for (command, cells) in widths(language, viewport) {
            let pad = button_pad(viewport);
            let rect = Rect {
                x: left.round(),
                y: row_top - pad,
                width: (cells * cell).round(),
                height: line + 2.0 * pad,
            };
            if rect.x + rect.width > right {
                break;
            }
            buttons.push((command, rect));
            left += (cells + 1.0) * cell;
        }
        let beside = FieldPlaces::new(field, row_top, preserve.x, viewport);
        let has_room = beside.has_room(viewport);
        Self {
            field: if has_room {
                beside
            } else {
                FieldPlaces::new(field, row_top, field.x + field.width, viewport)
            },
            preserve: has_room.then_some(preserve),
            buttons,
        }
    }

    /// The command of the toggle or the button at `(x, y)`.
    pub(super) fn command_at(&self, x: f32, y: f32) -> Option<Command> {
        if self.preserve.is_some_and(|rect| contains(&rect, x, y)) {
            return Some(Command::TogglePreserveCase);
        }
        let mut buttons = self.buttons.iter();
        let (command, _) = buttons.find(|(_, rect)| contains(rect, x, y))?;
        Some(*command)
    }

    /// Draws the row into `layer`; the bar or panel begins at `top`.
    pub(super) fn draw(&self, shown: &Shown<'_>, viewport: &Viewport, top: f32, layer: &mut Layer) {
        let palette = viewport.palette();
        let font = viewport.interface;
        self.field
            .draw(shown.input, shown.keys, shown.edge, viewport, top, layer);
        if shown.input.is_empty() {
            let hint = shown.language.pick("Replace with", "Ersetzen durch");
            self.field.text.draw_hint(&hint, viewport, top, layer);
        }
        let name = shown.language.pick("Replace with", "Ersetzen durch");
        let own = (shown.input, shown.keys);
        self.field
            .describe(&name, own, shown.language, (viewport, top), layer);
        if let Some(preserve) = &self.preserve {
            draw_toggle(
                preserve,
                PRESERVE_LABEL,
                shown.preserve_case,
                viewport,
                top,
                layer,
            );
            describe_toggle(
                preserve,
                (Command::TogglePreserveCase, shown.preserve_keys),
                shown.preserve_case,
                shown.language,
                (viewport, top),
                layer,
            );
        }
        let labels = buttons(shown.language, shown.excluded);
        for ((_, rect), (_, label)) in self.buttons.iter().zip(labels) {
            let area = Rect {
                y: top + rect.y,
                ..*rect
            };
            let ground = Quad::round(area, palette.button, viewport.chrome.corner);
            layer.quads.push(ground);
            if viewport.describes {
                layer
                    .parts
                    .push(Part::new(Role::Button, label.as_str(), area));
            }
            // The label in the middle: Include is shorter than Exclude in
            // some languages.
            let free = rect.width - label::width(&font, &label) * font.cell_width;
            label::put(
                &mut layer.glyphs,
                &viewport.interface,
                &label,
                (rect.x + free / 2.0).round(),
                top + rect.y + button_pad(viewport) + font.ascent,
                palette.name,
                rect.x + rect.width,
            );
        }
    }
}
