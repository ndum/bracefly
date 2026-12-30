//! The rail: the strip at the left of the window with a button for each part that can
//! show and hide, the files, the search in them and the changes with their number at its
//! top, and at its lower end the program that runs and the terminals, above the one for
//! the settings. A button is marked while its part shows, and a second press hides that
//! part.
//!
//! It stands on the ground of the window, left of the islands, from whose
//! corner all places count: it lies at places below zero.

use super::fields::contains;
use super::lower::Lower;
use super::overlay::icon_in;
use super::{Keys, Workspace, label};
use crate::access::{Part, Role, around};
use crate::frame::{Frame, Layer, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::{Command, Event, MouseAction, Platform};

/// A button of the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    /// The file tree; without a folder it opens one.
    Files,
    /// The search in the files of the folder.
    Search,
    /// The changes since the last commit.
    Changes,
    /// The program that runs or is debugged.
    Debugger,
    /// The terminals.
    Terminal,
    /// The settings.
    Settings,
}

/// The most that the number on a button says.
const MOST: usize = 99;

impl Button {
    const ALL: [Self; 6] = [
        Self::Files,
        Self::Search,
        Self::Changes,
        Self::Debugger,
        Self::Terminal,
        Self::Settings,
    ];

    const fn icon(self) -> Icon {
        match self {
            Self::Files => Icon::Files,
            Self::Search => Icon::Find,
            Self::Changes => Icon::Branch,
            Self::Debugger => Icon::Bug,
            Self::Terminal => Icon::Terminal,
            Self::Settings => Icon::Settings,
        }
    }

    /// Where the button lies in a window whose islands have the part
    /// `viewport`.
    fn area(self, viewport: &Viewport) -> Rect {
        let chrome = viewport.chrome;
        let side = chrome.rail - chrome.gap;
        // The first one has the middle of the tabs beside it.
        let edge = ((Workspace::bar_height(viewport) - side) / 2.0).round();
        let step = side + (chrome.gap / 2.0).round();
        let height = viewport.area().height;
        Rect {
            x: -chrome.rail + (chrome.gap / 2.0).round(),
            y: match self {
                Self::Files => edge,
                Self::Search => edge + step,
                Self::Changes => edge + 2.0 * step,
                Self::Debugger => (height - side - edge - 2.0 * step).max(edge + 3.0 * step),
                Self::Terminal => (height - side - edge - step).max(edge + 4.0 * step),
                Self::Settings => (height - side - edge).max(edge + 5.0 * step),
            },
            width: side,
            height: side,
        }
    }
}

impl Workspace {
    /// The buttons that the rail has: without Git there is none for the changes.
    fn rail_buttons(&self) -> impl Iterator<Item = Button> + use<> {
        let uses_git = self.uses_git();
        let all = Button::ALL.into_iter();
        all.filter(move |button| uses_git || *button != Button::Changes)
    }

    /// The button of the rail at the point `(x, y)`.
    pub(super) fn rail_button_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Button> {
        let is_at = |button: &Button| contains(&button.area(viewport), x, y);
        self.rail_buttons().find(is_at)
    }

    /// Whether the part that `button` is for shows.
    fn shows_part_of(&self, button: Button) -> bool {
        match button {
            Button::Files => self.shows_files(),
            Button::Search => self.shows(Lower::Search),
            Button::Changes => self.changes.is_open,
            Button::Debugger => self.shows(Lower::Run),
            Button::Terminal => self.shows(Lower::Terminals),
            Button::Settings => self.page().is_some(),
        }
    }

    /// Draws the rail into `frame`.
    pub(super) fn draw_rail(&self, viewport: &Viewport, frame: &mut Frame) {
        let palette = viewport.palette();
        if viewport.describes {
            let areas = self.rail_buttons().map(|button| button.area(viewport));
            if let Some(area) = areas.reduce(around) {
                let name = self.word("Views", "Ansichten");
                let buttons = self.rail_buttons();
                let buttons = buttons.map(|button| self.describe_button(button, viewport));
                let rail = Part::new(Role::Toolbar, name, area).with(buttons);
                frame.parts.push(rail);
            }
        }
        for button in self.rail_buttons() {
            let area = button.area(viewport);
            let mut layer = Layer::default();
            let shows = self.shows_part_of(button);
            let is_under_pointer = self.pointer.is_on(button.into());
            if shows || is_under_pointer {
                let color = if shows {
                    palette.rail_on
                } else {
                    palette.frame_hover
                };
                let radius = viewport.chrome.corner;
                layer.quads.push(Quad::round(area, color, radius));
            }
            let size = (area.width * 0.56).round();
            let color = if shows {
                palette.rail_mark
            } else {
                palette.secondary
            };
            let icon = icon_in(&area, button.icon(), size, color);
            if button == Button::Changes {
                // Its number lies over it, so that it is a layer of its own.
                layer.icons.push(icon);
                frame.layers.push(layer);
                self.draw_count(&area, viewport, frame);
            } else {
                frame.quads.append(&mut layer.quads);
                frame.icons.push(icon);
            }
        }
    }

    /// What `button` is and whether its part shows.
    fn describe_button(&self, button: Button, viewport: &Viewport) -> Part {
        let (english, german, command) = match button {
            Button::Files => ("Files", "Dateien", Command::ToggleFileTree),
            Button::Search => (
                "Search in Folder",
                "Im Ordner suchen",
                Command::FindInFolder,
            ),
            Button::Changes => ("Changes", "Änderungen", Command::ToggleChanges),
            Button::Debugger => ("Debugger", "Debugger", Command::ToggleDebugger),
            Button::Terminal => ("Terminal", "Terminal", Command::ToggleTerminal),
            Button::Settings => ("Settings", "Einstellungen", Command::Settings),
        };
        let own = Part::new(
            Role::Toggle,
            self.word(english, german),
            button.area(viewport),
        );
        let own = own.on(self.shows_part_of(button));
        let own = own.unnamed(self.keys_of(command));
        match self.count_of_changes() {
            count if count > 0 && button == Button::Changes => own.about(count.to_string()),
            _ => own,
        }
    }

    /// Draws how many files differ from the last commit over the upper right corner of
    /// the button in `area`.
    fn draw_count(&self, area: &Rect, viewport: &Viewport, frame: &mut Frame) {
        let count = self.count_of_changes();
        if count == 0 {
            return;
        }
        let text = if count > MOST {
            format!("{MOST}+")
        } else {
            count.to_string()
        };
        let palette = viewport.palette();
        let scaled = |pixels: f32| (pixels * viewport.scale).round();
        // Smaller letters than those of the interface, in a layer of their own.
        let font = viewport.interface.at(scaled(10.0));
        let width = label::width(&font, &text) * font.cell_width;
        let height = scaled(14.0);
        let own = (width + scaled(7.0)).ceil().max(height);
        let badge = Rect {
            x: (area.x + area.width - own + scaled(3.0)).round(),
            y: area.y - scaled(2.0),
            width: own,
            height,
        };
        let mut layer = Layer {
            size: Some(font.size),
            ..Layer::default()
        };
        let radius = height / 2.0;
        layer.quads.push(Quad::round(badge, palette.accent, radius));
        let baseline = label::baseline_in(&font, badge.y, badge.height);
        let x = badge.x + (badge.width - width) / 2.0;
        let color = palette.on_accent;
        label::put(
            &mut layer.glyphs,
            &font,
            &text,
            x,
            baseline,
            color,
            f32::MAX,
        );
        frame.layers.push(layer);
    }

    /// The mouse over the rail: a press on a button shows or hides its part,
    /// and the wheel does nothing. `None` for every other event, otherwise
    /// whether anything changed.
    pub(super) fn rail_event(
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
        let height = viewport.area().height;
        if x >= 0.0 || y >= height {
            return None;
        }
        let button = self.rail_button_at(x, y, viewport).filter(|_| is_press);
        let Some(button) = button else {
            return Some(false);
        };
        self.press_elsewhere(viewport, platform);
        let command = match button {
            Button::Files if self.tree.is_none() => Command::Open,
            Button::Files => Command::ToggleFileTree,
            Button::Search if self.shows(Lower::Search) => return Some(self.hide_lower()),
            Button::Search => Command::FindInFolder,
            Button::Changes => {
                self.leave_search();
                return Some(self.toggle_changes());
            }
            Button::Debugger => {
                self.leave_search();
                return Some(self.toggle_run());
            }
            Button::Terminal => {
                self.leave_search();
                return Some(self.press_terminal_button(viewport, platform));
            }
            Button::Settings if self.page().is_some() => Command::CloseTab,
            Button::Settings => Command::Settings,
        };
        let had_keys = self.keys;
        let changed = self.handle_event(&Event::Command(command), viewport, platform);
        // The mouse shows the tree without taking the keys from the text.
        if button == Button::Files
            && had_keys != Keys::Tree
            && self.tabs.active_index() < self.tabs.len()
        {
            self.keys = had_keys;
        }
        Some(changed)
    }
}

#[cfg(test)]
mod tests;
