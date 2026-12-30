//! What starts a program: the name of what would start, which opens the list to
//! choose from, the button that runs it and the one that debugs it. They stand
//! at the right end of the title bar or, where the system draws that, of the
//! row of tabs. While something runs, the one that ends it stands before them,
//! so that no other button comes under the pointer that has just pressed one.

use super::NO_DEBUGGER;
use super::panel::FADED;
use crate::access::{Part, Role};
use crate::frame::{Fill, Frame, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::{Command, Platform};
use crate::workspace::fields::contains;
use crate::workspace::menus::in_window;
use crate::workspace::overlay::icon_in;
use crate::workspace::pointer::Spot;
use crate::workspace::sides::Island;
use crate::workspace::{Workspace, label};

/// The side of a button in pixels at 100 %, and how wide the name gets, in
/// cells of the interface.
const SIDE: f32 = 30.0;
const NAME: f32 = 24.0;
const SHORTEST: f32 = 5.0;

/// A part of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum StartPart {
    /// The name.
    Name,
    /// The button for this command.
    Button(Command),
}

/// Where they lie.
#[derive(Clone, Debug)]
pub(in crate::workspace) struct Starter {
    /// The name with its area, where there is room for it.
    name: Option<(Rect, String)>,
    buttons: Vec<(Command, Icon, Rect)>,
}

impl Starter {
    /// Their left edge.
    pub(in crate::workspace) fn left(&self) -> f32 {
        let name = self.name.iter().map(|(area, _)| area.x);
        let buttons = self.buttons.iter().map(|(_, _, area)| area.x);
        name.chain(buttons).fold(f32::MAX, f32::min)
    }

    /// The same, `by` pixels further to the right.
    fn moved(mut self, by: f32) -> Self {
        let name = self.name.iter_mut().map(|(area, _)| area);
        let buttons = self.buttons.iter_mut().map(|(_, _, area)| area);
        for area in name.chain(buttons) {
            area.x += by;
        }
        self
    }

    /// What of them lies at the point `(x, y)`.
    pub(in crate::workspace) fn part_at(&self, x: f32, y: f32) -> Option<StartPart> {
        let name = self.name.as_ref().filter(|(area, _)| contains(area, x, y));
        let mut buttons = self.buttons.iter();
        let button = buttons.find(|(_, _, area)| contains(area, x, y));
        let button = button.map(|(command, ..)| StartPart::Button(*command));
        name.map(|_| StartPart::Name).or(button)
    }
}

impl Workspace {
    /// Lays them out between `left` and `right` in a strip that begins at `top`
    /// and is `height` high; `None` where nothing can start or too little room
    /// is.
    pub(in crate::workspace) fn starter_in(
        &self,
        (left, right): (f32, f32),
        (top, height): (f32, f32),
        viewport: &Viewport,
    ) -> Option<Starter> {
        let is_active = self.running.active().is_some();
        let name = self.running.starts.shown();
        if name.is_none() && !is_active {
            return None;
        }
        let side = (SIDE * viewport.scale).round().min(height);
        let top = top + ((height - side) / 2.0).round();
        let mut commands = vec![(Command::Debug, Icon::Bug), (Command::Run, Icon::Run)];
        if is_active {
            commands.push((Command::Stop, Icon::Stop));
        }
        let mut x = right;
        let mut buttons = Vec::new();
        for (command, icon) in commands {
            x -= side;
            let area = Rect {
                x,
                y: top,
                width: side,
                height: side,
            };
            buttons.push((command, icon, area));
        }
        if x < left {
            return None;
        }
        let font = &viewport.interface;
        let gap = (4.0 * viewport.scale).round();
        let around = 2.0 * font.cell_width;
        let room = (x - gap - left - around) / font.cell_width;
        let name = name.filter(|_| room >= SHORTEST).map(|name| {
            let name = label::fitted(font, &name, room.min(NAME)).into_owned();
            let width = (label::width(font, &name) * font.cell_width + around).ceil();
            let area = Rect {
                x: x - gap - width,
                y: top,
                width,
                height: side,
            };
            (area, name)
        });
        Some(Starter { name, buttons })
    }

    /// Where they lie in the row of tabs of `island`, from the edge of that on.
    /// They are at the right end of the window; `None` for another island and
    /// where the title bar has them.
    pub(in crate::workspace) fn starter_beside_tabs(&self, island: &Island) -> Option<Starter> {
        let viewport = &island.viewport;
        let chrome = viewport.chrome;
        let is_last = self.tabs.sides().last() == Some(&island.side);
        if chrome.title > 0.0 || chrome.rail <= 0.0 || !is_last {
            return None;
        }
        let width = viewport.area().width;
        // The tabs keep at least half of the row.
        let room = ((width / 2.0).round(), width - chrome.gap);
        self.starter_in(room, (0.0, Self::bar_height(viewport)), viewport)
    }

    /// What of them lies at the point `(x, y)` of the row of tabs.
    pub(in crate::workspace) fn start_part_beside_tabs(
        &self,
        x: f32,
        y: f32,
        viewport: &Viewport,
    ) -> Option<StartPart> {
        let island = self.island_at(x, viewport);
        let starter = self.starter_beside_tabs(&island)?;
        starter.part_at(x - island.left, y)
    }

    /// The main button goes down on `part`.
    pub(in crate::workspace) fn press_starter(
        &mut self,
        part: StartPart,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        self.press_elsewhere(viewport, platform);
        self.chooser = None;
        match part {
            StartPart::Button(command) => {
                self.run_command(command, viewport, platform) == Some(true)
            }
            StartPart::Name => {
                let starter = self.starter_places(viewport);
                let Some((area, _)) = starter.and_then(|starter| starter.name) else {
                    return false;
                };
                let below = in_window((area.x, area.y + area.height), viewport);
                platform.show_context_menu(&self.starts_menu(), below);
                true
            }
        }
    }

    /// Where they lie in the window, wherever that is.
    fn starter_places(&self, viewport: &Viewport) -> Option<Starter> {
        if viewport.chrome.title > 0.0 {
            return self.starter_in_title(viewport);
        }
        let island = self.text_islands(viewport).last()?;
        let starter = self.starter_beside_tabs(&island)?;
        Some(starter.moved(island.left))
    }

    /// Draws `starter` into `frame`.
    pub(in crate::workspace) fn draw_starter(
        &self,
        starter: &Starter,
        viewport: &Viewport,
        frame: &mut Frame,
    ) {
        let (palette, font) = (viewport.palette(), &viewport.interface);
        let corner = viewport.chrome.corner;
        let is_on = |part: StartPart| self.pointer.is_on(Spot::Start(part));
        // In the title bar what is under the pointer has the colour of that.
        let ground = if viewport.chrome.title > 0.0 {
            palette.frame_hover
        } else {
            palette.hover
        };
        if viewport.describes {
            let name = starter.name.as_ref().map(|(area, name)| {
                let own = self.word("Run Configuration", "Startkonfiguration");
                Part::new(Role::Picker, own, *area).valued(name.as_str())
            });
            let buttons = starter.buttons.iter().map(|(command, _, area)| {
                let own = Part::new(Role::Button, self.name_of(*command), *area);
                let can_run = self.can_run_command(*command);
                let own = own.unnamed(self.keys_of(*command)).enabled(can_run);
                // What can be started can only lack a debugger.
                let is_without = *command == Command::Debug && !can_run;
                let reason = if is_without {
                    self.word(NO_DEBUGGER.0, NO_DEBUGGER.1)
                } else {
                    String::new()
                };
                own.about(reason.trim_end_matches('.'))
            });
            frame.parts.extend(name.into_iter().chain(buttons));
        }
        if let Some((area, name)) = &starter.name {
            if is_on(StartPart::Name) {
                frame.quads.push(Quad::round(*area, ground, corner));
            }
            let line = viewport.scale.round().max(1.0);
            let edge = Quad::round(*area, palette.field_line, corner);
            frame.quads.push(edge.filled(Fill::Edge(line)));
            let color = if self.has_focus {
                palette.name
            } else {
                palette.dim
            };
            let baseline = label::baseline_in(font, area.y, area.height);
            let start = area.x + font.cell_width;
            label::put(
                &mut frame.glyphs,
                &viewport.interface,
                name,
                start,
                baseline,
                color,
                f32::MAX,
            );
        }
        for (command, icon, area) in &starter.buttons {
            let can_run = self.can_run_command(*command);
            if can_run && is_on(StartPart::Button(*command)) {
                frame.quads.push(Quad::round(*area, ground, corner));
            }
            let color = match command {
                Command::Stop => palette.point,
                _ => palette.start,
            };
            let color = if can_run {
                color
            } else {
                color.with_alpha(FADED)
            };
            let size = (area.width * 0.6).round();
            frame.icons.push(icon_in(area, *icon, size, color));
        }
    }
}
