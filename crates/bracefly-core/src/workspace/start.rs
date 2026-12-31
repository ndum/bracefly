//! The page of a window without a file: the folders and files opened last, at
//! most ten, each opened by a click, and the keys for Open, quick open and the
//! command palette. A window with a folder and no tab shows only the keys.

use super::overlay::{row_height, text_in_row};
use super::{INDENT, Workspace, label};
use crate::access::{Part, Role};
use crate::commands;
use crate::frame::{Color, Frame, Rect, Viewport};
use crate::ui::{Command, Platform};

/// The cells from the start of the page's text to the keys, where the window
/// has room for them.
const KEYS: f32 = 30.0;

/// Whether the page shows a row with its top at `row`: only a whole one in
/// its part `viewport`.
fn has_room(row: f32, viewport: &Viewport) -> bool {
    row + row_height(viewport) <= viewport.area().height
}

impl Workspace {
    /// Learns the names and shortcuts of the commands the page names, in the
    /// language of the interface.
    pub(super) fn learn_hints(&mut self, platform: &dyn Platform) {
        let language = self.language_now(platform);
        self.hints = [Command::Open, Command::QuickOpen, Command::CommandPalette]
            .iter()
            .map(|command| {
                (
                    commands::name(*command, language)
                        .unwrap_or_default()
                        .into_owned(),
                    platform.shortcut_label(*command, language),
                )
            })
            .collect();
    }

    /// Draws the rows of the page that the part `viewport` has room for into
    /// `frame`.
    pub(super) fn draw_start(&self, viewport: &Viewport, frame: &mut Frame) {
        let font = viewport.interface;
        let width = viewport.area().width;
        let put = |text: &str, x: f32, row: f32, color: Color, frame: &mut Frame| {
            if has_room(row, viewport) {
                let (glyphs, baseline) = (&mut frame.glyphs, row + text_in_row(viewport));
                label::put(glyphs, &viewport.interface, text, x, baseline, color, width);
            }
        };
        let left = INDENT * font.cell_width;
        let height = row_height(viewport);
        let mut row = 2.0 * height;
        let area = |row: f32| Rect {
            x: left,
            y: row,
            width: (width - left).max(1.0),
            height,
        };
        let mut told = Vec::new();
        if self.tree.is_none() {
            let recent_paths = self.editor.borrow().recent_paths.clone();
            for path in &recent_paths {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                put(&name, left, row, viewport.palette().name, frame);
                let after = left + (label::width(&font, &name) + 2.0) * font.cell_width;
                let folder = path
                    .parent()
                    .map_or_default(|parent| parent.display().to_string());
                put(&folder, after, row, viewport.palette().dim, frame);
                if viewport.describes && has_room(row, viewport) {
                    let own = Part::new(Role::Button, name.as_str(), area(row));
                    told.push(own.keyed(path).about(folder.as_str()));
                }
                row += height;
            }
            if !recent_paths.is_empty() {
                row += height;
            }
        }
        // In a narrow window the keys move up to the names.
        let names = label::widest(&font, self.hints.iter().map(|(name, _)| name.as_str()));
        let labels = label::widest(
            &font,
            self.hints.iter().filter_map(|(_, label)| label.as_deref()),
        );
        let room = (width / font.cell_width - INDENT - labels - 1.0).floor();
        let keys = left + KEYS.min(room).max(names + 2.0) * font.cell_width;
        for (name, label) in &self.hints {
            put(name, left, row, viewport.palette().dim, frame);
            if let Some(label) = label {
                put(label, keys, row, viewport.palette().dim, frame);
            }
            if viewport.describes && has_room(row, viewport) {
                let own = Part::new(Role::Label, name.as_str(), area(row));
                told.push(own.valued(label.as_deref().unwrap_or_default()));
            }
            row += height;
        }
        if viewport.describes {
            let name = self.word("Start Page", "Startseite");
            let page = Part::new(Role::Group, name, viewport.area()).keyed("start");
            frame.parts.push(page.with(told));
        }
    }

    /// A press at `y` on the page, which has the part `viewport`: an entry
    /// opens its folder or file. Returns whether the window changed.
    pub(super) fn click_start(
        &mut self,
        y: f32,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.tree.is_some() {
            return false;
        }
        let height = row_height(viewport);
        let row = ((y - 2.0 * height) / height).floor();
        if row < 0.0 || !has_room((row + 2.0) * height, viewport) {
            return false;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a row of the page, not negative"
        )]
        let index = row as usize;
        let Some(path) = self.editor.borrow().recent_paths.get(index).cloned() else {
            return false;
        };
        if !self.may_follow(&path, platform) {
            return false;
        }
        if path.is_dir() {
            self.open_folder_window(&path, platform)
        } else {
            self.open_path(&path, platform)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::frame::Viewport;
    use crate::ui::{App, Event, Modifiers};
    use crate::workspace::Workspace;
    use crate::workspace::driven::{Driven, PRESS, folder, rows_of, whole_window, window};

    #[test]
    fn a_low_window_shows_and_answers_only_whole_rows() {
        let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
        let place = folder("start-low", &names.map(|name| (name, "one")));
        for height in 0..=260 {
            let low = Viewport {
                height,
                ..whole_window()
            };
            let page = || {
                let driven = Driven::of(Workspace::new());
                let recent = names.map(|name| place.join(name)).to_vec();
                driven.workspace.editor.borrow_mut().recent_paths = recent;
                driven
            };
            let mut driven = page();
            driven.workspace.learn_hints(&driven.platform);
            // The files stand from the third row on, and the three commands
            // after an empty one; the bar of the tabs is 28 pixels high.
            let end = driven.workspace.islands(&low).height;
            let has_room = |row: &u32| 28 + 32 + 16 * (row + 1) <= end;
            let rows = rows_of(driven.workspace.frame(&low).glyphs.iter());
            let expected = [0, 1, 2, 3, 5, 6, 7].iter().filter(|row| has_room(row));
            assert_eq!(rows.len(), expected.count(), "{height}");
            for row in (0..4).filter(|row| 28 + 32 + 16 * row + 8 < end) {
                let mut driven = page();
                #[expect(clippy::cast_precision_loss, reason = "a place in a window")]
                let event = Event::Mouse {
                    action: PRESS,
                    x: 40.0,
                    y: (28 + 32 + 16 * row + 8) as f32,
                    modifiers: Modifiers::default(),
                };
                let is_open = driven.workspace.handle(&event, &low, &mut driven.platform);
                assert_eq!(is_open, has_room(&row), "{height}, {row}");
                assert_eq!(driven.workspace.tab_count(), usize::from(is_open));
            }
        }
    }

    #[test]
    fn in_a_narrow_window_the_keys_of_the_first_page_move_up_to_the_names() {
        let mut workspace = Workspace::new();
        workspace.hints = [
            ("Open\u{2026}", "Ctrl+O"),
            ("Command Palette", "Ctrl+Shift+A"),
        ]
        .map(|(name, label)| (name.to_owned(), Some(label.to_owned())))
        .to_vec();
        // The width of the window and the column of the keys, in cells of 8
        // pixels: four to the names, which take 15, and 12 for the keys.
        for (width, column, keys) in [
            (125, 34, "Ctrl+Shift+A"),
            (47, 34, "Ctrl+Shift+A"),
            (46, 33, "Ctrl+Shift+A"),
            (34, 21, "Ctrl+Shift+A"),
            // The names stay whole, as long as they can.
            (30, 21, "Ctrl+Shif"),
        ] {
            let mut viewport = window();
            viewport.width = width * 8;
            let glyphs = workspace.frame(&viewport).glyphs;
            let rows = rows_of(glyphs.iter());
            let row = rows.last().expect("the last key");
            assert_eq!(*row, format!("Command Palette {keys}"), "{width}");
            let place = |character| glyphs.iter().rfind(|glyph| glyph.character == character);
            let (name, key) = (place('P'), place('S'));
            assert_eq!(name.map(|glyph| glyph.x), Some(12.0 * 8.0), "{width}");
            let first = f32::from(column + 5_u16) * 8.0;
            assert_eq!(key.map(|glyph| glyph.x), Some(first), "{width}");
        }
    }
}
