//! The title bar that the editor draws: the icon, the menus from which every command can
//! be chosen, what the window holds, what starts programs, and the three buttons of a
//! window. Windows has it; on macOS the menus stand in the menu bar of the system, and
//! the title bar is the system's.
//!
//! The bar lies above the islands, from whose corner all places count: at
//! heights below zero. The system draws the menus themselves and knows the
//! buttons of the window by [`TitlePart`], so that a window moves, fills the
//! screen and offers its places on the screen as every other one does.

use std::borrow::Cow;

use super::fields::contains;
use super::lower::Lower;
use super::overlay::icon_in;
use super::pointer::Spot;
use super::running::{StartPart, Starter};
use super::{Keys, Workspace, label};
use crate::access::{Part, Role, around};
use crate::commands;
use crate::frame::{Color, Frame, Mark, Quad, Rect, Viewport};
use crate::icons::Icon;
use crate::ui::{BarMenu, Command, Event, Language, MenuEntry, MouseAction, Platform, TitlePart};

/// A menu of the bar: its name in English and in German, and its commands in
/// groups with a line between them.
struct Menu(&'static str, &'static str, &'static [&'static [Command]]);

/// The menus in their order. Together they have every command that has a name.
const MENUS: [Menu; 9] = [
    Menu(
        "File",
        "Datei",
        &[
            &[Command::NewFile, Command::NewFolder],
            &[
                Command::Open,
                Command::OpenFile,
                Command::RecentFiles,
                Command::ReopenClosedTab,
            ],
            &[Command::Save, Command::SaveAs, Command::FileHistory],
            &[Command::Rename, Command::MoveToTrash],
            &[
                Command::CloseTab,
                Command::CloseOtherTabs,
                Command::CloseAllTabs,
                Command::CloseFolder,
            ],
            &[
                Command::Settings,
                Command::OpenSettingsFile,
                Command::AddLanguage,
                Command::AddFormatter,
                Command::DeleteHistory,
            ],
            &[Command::Quit],
        ],
    ),
    Menu(
        "Edit",
        "Bearbeiten",
        &[
            &[Command::Undo, Command::Redo],
            &[
                Command::Cut,
                Command::Copy,
                Command::Paste,
                Command::SelectAll,
            ],
            &[
                Command::DuplicateLine,
                Command::DeleteLine,
                Command::MoveLineUp,
                Command::MoveLineDown,
                Command::IndentLines,
                Command::UnindentLines,
            ],
            &[
                Command::CompleteWord,
                Command::ShowParameters,
                Command::Format,
                Command::CommentLine,
                Command::BlockComment,
            ],
            &[
                Command::ExtendSelection,
                Command::ShrinkSelection,
                Command::AddNextOccurrence,
                Command::RemoveLastOccurrence,
                Command::SelectAllOccurrences,
                Command::AddCursorAbove,
                Command::AddCursorBelow,
            ],
            &[
                Command::ChangeLanguage,
                Command::ChangeEncoding,
                Command::ChangeLineEnding,
                Command::ChangeIndentation,
            ],
        ],
    ),
    Menu(
        "Find",
        "Suchen",
        &[
            &[
                Command::Find,
                Command::FindNext,
                Command::FindPrevious,
                Command::Replace,
            ],
            &[
                Command::ReplaceMatch,
                Command::ReplaceAll,
                Command::ExcludeMatch,
            ],
            &[
                Command::ToggleMatchCase,
                Command::ToggleWholeWords,
                Command::ToggleRegex,
                Command::ToggleInSelection,
                Command::TogglePreserveCase,
            ],
            &[
                Command::FindInFolder,
                Command::ReplaceInFolder,
                Command::NextResult,
                Command::PreviousResult,
            ],
        ],
    ),
    Menu(
        "View",
        "Ansicht",
        &[
            &[Command::CommandPalette],
            &[
                Command::ToggleFileTree,
                Command::ToggleChanges,
                Command::ToggleIgnoredFiles,
            ],
            &[Command::OpenBeside, Command::MoveTab, Command::OtherSide],
            &[
                Command::LargerFont,
                Command::SmallerFont,
                Command::ResetFontSize,
            ],
            &[Command::ToggleWrapping, Command::SwitchPreview],
        ],
    ),
    Menu(
        "Go",
        "Gehe zu",
        &[
            &[
                Command::QuickOpen,
                Command::SearchEverywhere,
                Command::GoToLine,
                Command::Outline,
            ],
            &[Command::Back, Command::Forward],
            &[Command::NextDifference, Command::PreviousDifference],
            &[Command::NextTab, Command::PreviousTab, Command::SwitchTab],
        ],
    ),
    Menu(
        "Run",
        "Ausführen",
        &[
            &[Command::Run, Command::Debug, Command::Stop],
            &[
                Command::Resume,
                Command::StepOver,
                Command::StepInto,
                Command::StepOut,
            ],
            &[Command::ToggleBreakpoint, Command::RemoveBreakpoints],
            &[
                Command::ToggleDebugger,
                Command::EditRuns,
                Command::AddDebugger,
            ],
        ],
    ),
    Menu(
        "Git",
        "Git",
        &[
            &[
                Command::Commit,
                Command::CommitAndPush,
                Command::AmendCommit,
            ],
            &[Command::Push, Command::Pull, Command::Fetch],
            &[
                Command::Branches,
                Command::NewBranch,
                Command::MergeBranch,
                Command::RenameBranch,
                Command::DeleteBranch,
            ],
            &[
                Command::CompareWithCommit,
                Command::RevertChange,
                Command::NextChange,
                Command::PreviousChange,
            ],
            &[
                Command::OpenChanged,
                Command::DiscardChanges,
                Command::ShowCommit,
            ],
            &[
                Command::OpenOnServer,
                Command::NewRequest,
                Command::ShowRequests,
                Command::CheckOutRequest,
            ],
            &[Command::CreateRepository, Command::Clone, Command::SignIn],
        ],
    ),
    Menu(
        "Terminal",
        "Terminal",
        &[
            &[
                Command::ToggleTerminal,
                Command::NewTerminal,
                Command::OpenInTerminal,
            ],
            &[Command::ClearTerminal, Command::CloseTerminal],
        ],
    ),
    Menu(
        "Help",
        "Hilfe",
        &[
            &[Command::WhatIsNew, Command::CopyFacts, Command::Licenses],
            &[Command::CheckForUpdates, Command::InstallUpdate],
            &[Command::Register, Command::Unregister],
            &[Command::About],
        ],
    ),
];

/// The menus with their names in `language` and all their commands, by which the
/// page of the settings shows the keys.
pub(super) fn menus(language: Language) -> impl Iterator<Item = (Cow<'static, str>, Vec<Command>)> {
    MENUS.iter().map(move |Menu(english, german, groups)| {
        let commands = groups.iter().flat_map(|group| group.iter().copied());
        (language.pick(english, german), commands.collect())
    })
}

/// A button of the window at the right end of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

impl WindowButton {
    const ALL: [Self; 3] = [Self::Minimize, Self::Maximize, Self::Close];

    const fn part(self) -> TitlePart {
        match self {
            Self::Minimize => TitlePart::Minimize,
            Self::Maximize => TitlePart::Maximize,
            Self::Close => TitlePart::Close,
        }
    }
}

/// The width of a button of the window, the side of its icon, the side of the
/// icon of the editor and the room to its left, in pixels at 100 %.
const BUTTON: f32 = 46.0;
const SIGN: f32 = 16.0;
const LOGO: f32 = 20.0;
const EDGE: f32 = 12.0;
/// What the bar keeps free of menus, so that the window can be taken there, and
/// the room between what starts programs and the buttons of the window.
const FREE: f32 = 60.0;
const BESIDE: f32 = 10.0;

/// The red that Windows gives the button that closes a window under the
/// pointer, and the sign on it.
const CLOSING: Color = Color::rgb(0xC4, 0x2B, 0x1C);
const ON_CLOSING: Color = Color::rgb(0xFF, 0xFF, 0xFF);

/// Where the parts of the bar lie.
struct Layout {
    logo: Rect,
    /// The names of the menus that have room, each with its area.
    menus: Vec<(Rect, String)>,
    /// The buttons of the window, where the editor draws them.
    buttons: Vec<(WindowButton, Rect)>,
    /// What starts programs, left of those.
    starter: Option<Starter>,
    /// What the window holds, and where that begins; none without room.
    caption: Option<(f32, String)>,
}

impl Workspace {
    /// Lays out the title bar of a window whose islands have the part
    /// `viewport`; `None` where the system draws the bar.
    fn title_layout(&self, viewport: &Viewport) -> Option<Layout> {
        let chrome = viewport.chrome;
        if chrome.title <= 0.0 {
            return None;
        }
        let scaled = |pixels: f32| (pixels * viewport.scale).round();
        let font = &viewport.interface;
        let inside = viewport.area().width;
        let (start, end) = (-chrome.rail, inside + chrome.gap);
        let middle = |height: f32| -chrome.title + ((chrome.title - height) / 2.0).round();
        let mut right = end;
        let mut buttons = Vec::new();
        if viewport.is_maximized.is_some() {
            for button in WindowButton::ALL.into_iter().rev() {
                right -= scaled(BUTTON);
                let area = Rect {
                    x: right,
                    y: -chrome.title,
                    width: scaled(BUTTON),
                    height: chrome.title,
                };
                buttons.push((button, area));
            }
        }
        let logo = Rect {
            x: start + scaled(EDGE),
            y: middle(scaled(LOGO)),
            width: scaled(LOGO),
            height: scaled(LOGO),
        };
        let mut left = logo.x + logo.width + chrome.inset;
        let height = font.line_height + chrome.air;
        let mut menus = Vec::new();
        if viewport.is_maximized.is_some() {
            for Menu(english, german, _) in &MENUS {
                let name = self.language.pick(english, german).into_owned();
                let width = ((label::width(font, &name) + 2.4) * font.cell_width).round();
                if left + width + scaled(FREE) > right {
                    break;
                }
                let area = Rect {
                    x: left,
                    y: middle(height),
                    width,
                    height,
                };
                menus.push((area, name));
                left += width;
            }
        }
        // What starts programs gets what the menus leave.
        let room = (left + scaled(FREE), right - scaled(BESIDE));
        let starter = self.starter_in(room, (-chrome.title, chrome.title), viewport);
        let right = starter.as_ref().map_or(right, Starter::left);
        // In the middle of the window, and otherwise of what is free.
        let caption = self.caption();
        let width = label::width(font, &caption) * font.cell_width;
        let (from, to) = (left + font.cell_width, right - font.cell_width);
        let centered = |from: f32, to: f32| f32::midpoint(from, to) - width / 2.0;
        let x = centered(start, end);
        let x = if x >= from && x + width <= to {
            Some(x)
        } else {
            (to - from >= width).then(|| centered(from, to))
        };
        Some(Layout {
            logo,
            menus,
            buttons,
            starter,
            caption: x.map(|x| (x.round(), caption)),
        })
    }

    /// What the bar says: the folder of the window or else its file, and the
    /// name of the editor.
    fn caption(&self) -> String {
        let root = self.tree.as_ref().map(|tree| tree.root.as_path());
        let folder = root.map(|root| root.file_name().unwrap_or(root.as_os_str()));
        let folder = folder.map(|name| name.to_string_lossy().into_owned());
        let file = || Some(self.tabs.active()?.name(self.language));
        match folder.or_else(file) {
            Some(name) => format!("{name} \u{B7} Bracefly"),
            None => "Bracefly".to_owned(),
        }
    }

    /// Draws the bar into `frame`.
    pub(super) fn draw_title(&self, viewport: &Viewport, frame: &mut Frame) {
        let Some(layout) = self.title_layout(viewport) else {
            return;
        };
        let (palette, font) = (viewport.palette(), viewport.interface);
        // The names fade in a window without the focus, as in others.
        let (name, dim) = if self.has_focus {
            (palette.name, palette.secondary)
        } else {
            (palette.dim, palette.dim)
        };
        let Rect { x, y, width, .. } = layout.logo;
        frame.icons.push(Mark {
            icon: Icon::Logo,
            x,
            y,
            size: width,
            color: palette.name,
        });
        if viewport.describes {
            self.describe_title(&layout, viewport, frame);
        }
        for (index, (area, title)) in layout.menus.iter().enumerate() {
            let is_open = self.open_menu == Some(index);
            if is_open || (self.open_menu.is_none() && self.pointer.is_on(Spot::Menu(index))) {
                let ground = Quad::round(*area, palette.frame_hover, viewport.chrome.corner);
                frame.quads.push(ground);
            }
            let free = area.width - label::width(&font, title) * font.cell_width;
            let baseline = label::baseline_in(&font, area.y, area.height);
            let (glyphs, left) = (&mut frame.glyphs, area.x + free / 2.0);
            label::put(
                glyphs,
                &viewport.interface,
                title,
                left,
                baseline,
                name,
                f32::MAX,
            );
        }
        if let Some((left, text)) = &layout.caption {
            let title = viewport.chrome.title;
            let baseline = label::baseline_in(&font, -title, title);
            let glyphs = &mut frame.glyphs;
            label::put(
                glyphs,
                &viewport.interface,
                text,
                *left,
                baseline,
                dim,
                f32::MAX,
            );
        }
        if let Some(starter) = &layout.starter {
            self.draw_starter(starter, viewport, frame);
        }
        for (button, area) in &layout.buttons {
            let is_under_pointer = self.pointer.is_on(Spot::Window(*button));
            let is_closing = is_under_pointer && *button == WindowButton::Close;
            if is_under_pointer {
                let color = if is_closing {
                    CLOSING
                } else {
                    palette.frame_hover
                };
                frame.quads.push(Quad::new(*area, color));
            }
            let size = (SIGN * viewport.scale).round();
            let icon = match button {
                WindowButton::Minimize => Icon::Minimize,
                WindowButton::Maximize if viewport.is_maximized == Some(true) => Icon::Restore,
                WindowButton::Maximize => Icon::Maximize,
                WindowButton::Close => Icon::CloseWindow,
            };
            let color = if is_closing { ON_CLOSING } else { name };
            frame.icons.push(icon_in(area, icon, size, color));
        }
    }

    /// Says what the bar has but what starts programs.
    fn describe_title(&self, layout: &Layout, viewport: &Viewport, frame: &mut Frame) {
        let title = viewport.chrome.title;
        let menus = layout
            .menus
            .iter()
            .enumerate()
            .map(|(index, (area, name))| {
                let is_open = self.open_menu == Some(index);
                Part::new(Role::Menu, name.as_str(), *area).open(is_open)
            });
        let areas = layout.menus.iter().map(|(area, _)| *area);
        if let Some(area) = areas.reduce(around) {
            let bar = Part::new(Role::MenuBar, self.word("Menu Bar", "Menüleiste"), area);
            frame.parts.push(bar.with(menus));
        }
        if let Some((left, text)) = &layout.caption {
            let area = Rect {
                x: *left,
                y: -title,
                width: label::width(&viewport.interface, text) * viewport.interface.cell_width,
                height: title,
            };
            frame
                .parts
                .push(Part::new(Role::Label, text.as_str(), area));
        }
        for (index, (button, area)) in layout.buttons.iter().enumerate() {
            let (english, german) = match button {
                WindowButton::Minimize => ("Minimize", "Minimieren"),
                WindowButton::Maximize if viewport.is_maximized == Some(true) => {
                    ("Restore", "Verkleinern")
                }
                WindowButton::Maximize => ("Maximize", "Maximieren"),
                WindowButton::Close => ("Close", "Schließen"),
            };
            let name = self.word(english, german);
            let own = Part::new(Role::Button, name, *area).keyed(index);
            frame.parts.push(own.unnamed(""));
        }
    }

    /// The part of the bar at the point `(x, y)`; `None` below it.
    pub(super) fn title_part_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<TitlePart> {
        if y >= 0.0 {
            return None;
        }
        let layout = self.title_layout(viewport)?;
        let button =
            |(button, area): &(WindowButton, Rect)| contains(area, x, y).then_some(button.part());
        let starter = layout.starter.as_ref();
        let is_start = || starter.is_some_and(|starter| starter.part_at(x, y).is_some());
        let is_menu = || layout.menus.iter().any(|(area, _)| contains(area, x, y));
        let part = layout.buttons.iter().find_map(button);
        Some(part.unwrap_or_else(|| {
            if is_menu() || is_start() {
                TitlePart::Menu
            } else {
                TitlePart::Empty
            }
        }))
    }

    /// What in the bar shows that the pointer is there.
    pub(super) fn title_spot_at(&self, x: f32, y: f32, viewport: &Viewport) -> Option<Spot> {
        let layout = self.title_layout(viewport)?;
        let mut menus = layout.menus.iter();
        let menu = menus.position(|(area, _)| contains(area, x, y));
        let mut buttons = layout.buttons.iter();
        let button = buttons.find(|(_, area)| contains(area, x, y));
        let button = button.map(|(button, _)| Spot::Window(*button));
        let start = layout.starter.and_then(|starter| starter.part_at(x, y));
        menu.map(Spot::Menu).or(button).or(start.map(Spot::Start))
    }

    /// What starts programs, where it lies in this bar.
    pub(super) fn starter_in_title(&self, viewport: &Viewport) -> Option<Starter> {
        self.title_layout(viewport)?.starter
    }

    /// The part of it at the point `(x, y)`.
    fn start_part_in_title(&self, x: f32, y: f32, viewport: &Viewport) -> Option<StartPart> {
        self.starter_in_title(viewport)?.part_at(x, y)
    }

    /// The mouse over the bar and the key for its menus: a press on a name
    /// opens that menu, and the key the first one. `None` for every other
    /// event, otherwise whether anything changed.
    pub(super) fn title_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let index = match event {
            Event::MenuKey => 0,
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } if *y < 0.0 => {
                if let Some(part) = self.start_part_in_title(*x, *y, viewport) {
                    return Some(self.press_starter(part, viewport, platform));
                }
                let layout = self.title_layout(viewport)?;
                let mut menus = layout.menus.iter();
                let index = menus.position(|(area, _)| contains(area, *x, *y));
                let Some(index) = index else {
                    return Some(false);
                };
                index
            }
            Event::Scroll { y, .. } if *y < 0.0 => return Some(false),
            _ => return None,
        };
        // It closes an open box as well.
        self.press_elsewhere(viewport, platform);
        self.chooser = None;
        let menus = self.bar_menus(viewport, platform);
        if !menus.is_empty() {
            platform.show_menus(menus, index, matches!(event, Event::MenuKey));
        }
        Some(true)
    }

    /// The menus that have room in the bar, with their places in the window.
    fn bar_menus(&mut self, viewport: &Viewport, platform: &dyn Platform) -> Vec<BarMenu> {
        let Some(layout) = self.title_layout(viewport) else {
            return Vec::new();
        };
        let (left, top) = super::origin(viewport);
        let shells = self.shells_menu(platform);
        let menus = layout.menus.into_iter().zip(&MENUS);
        let menus = menus.map(|((area, _), Menu(_, _, groups))| {
            let groups = groups.iter().map(|group| self.entries(group));
            let mut entries = super::menus::joined(groups);
            // The shells to choose from stand below the command for the usual
            // one.
            let is_new = |entry: &MenuEntry| {
                matches!(
                    entry,
                    MenuEntry::Command {
                        command: Command::NewTerminal,
                        ..
                    }
                )
            };
            if let Some(place) = entries.iter().position(is_new) {
                entries.splice(place + 1..=place, shells.clone());
            }
            BarMenu {
                area: Rect {
                    x: area.x + left,
                    y: area.y + top,
                    ..area
                },
                entries,
            }
        });
        menus.collect()
    }

    /// Whether `command` can do something now, for the menus of the bar, which
    /// show those that cannot dimmed instead of leaving them out.
    pub(super) fn can_run(&self, command: Command) -> bool {
        let has_text = self.active_text().is_some();
        let has_field = self.is_in(Lower::Search) || self.has_page_field();
        let in_terminal = self.is_in_terminal();
        let tabs = self.tabs.len();
        match command {
            Command::Copy if in_terminal => self.has_terminal_selection(),
            Command::Paste | Command::SelectAll if in_terminal => true,
            Command::Undo | Command::Redo | Command::Cut if in_terminal => false,
            Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Copy
            | Command::Paste
            | Command::SelectAll => (has_text || has_field) && !self.has_list_keys(),
            Command::DuplicateLine
            | Command::DeleteLine
            | Command::MoveLineUp
            | Command::MoveLineDown
            | Command::IndentLines
            | Command::UnindentLines
            | Command::CompleteWord
            | Command::ShowParameters
            | Command::CommentLine
            | Command::BlockComment
            | Command::ExtendSelection
            | Command::ShrinkSelection
            | Command::AddNextOccurrence
            | Command::RemoveLastOccurrence
            | Command::SelectAllOccurrences
            | Command::AddCursorAbove
            | Command::AddCursorBelow => has_text && self.keys == Keys::Text,
            Command::ChangeLanguage
            | Command::ChangeEncoding
            | Command::ChangeLineEnding
            | Command::ChangeIndentation
            | Command::Find
            | Command::FindNext
            | Command::FindPrevious
            | Command::Replace
            | Command::ToggleWrapping
            | Command::GoToLine => has_text,
            Command::SwitchPreview => self.can_preview(self.tabs.active_index()),
            Command::CheckForUpdates => self.editor.borrow().has_updates(),
            Command::InstallUpdate => self.editor.borrow().has_ready_update(),
            Command::Outline => self.has_outline(),
            Command::Format => self.can_format(),
            Command::Save | Command::CloseTab | Command::CloseAllTabs => tabs > 0,
            Command::CloseOtherTabs
            | Command::NextTab
            | Command::PreviousTab
            | Command::SwitchTab => self.tabs.of(self.tabs.side()).len() > 1,
            Command::OpenBeside => self.can_open_beside(),
            Command::MoveTab => tabs > 1,
            Command::OtherSide => self.tabs.has_two(),
            Command::FileHistory => self.has_history(),
            Command::NextDifference | Command::PreviousDifference => self.has_differences(),
            Command::NextChange | Command::PreviousChange => self.has_changes(),
            Command::RevertChange => self.has_change_at_cursor(),
            Command::CompareWithCommit => self.can_compare_with_commit(),
            Command::Commit | Command::ToggleChanges => self.uses_git(),
            Command::CommitAndPush => self.can_commit(),
            Command::AmendCommit | Command::NewBranch | Command::RenameBranch => {
                self.can_use_server()
            }
            Command::Push | Command::Pull | Command::Fetch => self.can_use_server(),
            Command::Branches => self.has_repository() || self.is_cloning() || self.needs_trust(),
            Command::MergeBranch | Command::DeleteBranch => self.can_change_branches(),
            Command::OpenChanged | Command::DiscardChanges => self.chosen_change().is_some(),
            Command::ShowCommit => self.can_show_commit(),
            Command::OpenOnServer | Command::NewRequest => self.has_server(),
            Command::ShowRequests => self.has_server() && !self.is_signing_in(),
            Command::CheckOutRequest => self.can_check_out_request(),
            Command::CreateRepository => self.can_create_repository(),
            Command::Clone => self.can_clone(),
            Command::SignIn => self.uses_git() && !self.is_signing_in(),
            Command::ReopenClosedTab => !self.closed.is_empty(),
            Command::ToggleFileTree | Command::ToggleIgnoredFiles => self.tree.is_some(),
            Command::NextResult | Command::PreviousResult => self.panel.has_results(),
            Command::ClearTerminal | Command::CloseTerminal => self.terminals.has_any(),
            Command::OpenInTerminal => self.folder_of_the_keys().is_some(),
            Command::Run
            | Command::Debug
            | Command::Stop
            | Command::Resume
            | Command::StepOver
            | Command::StepInto
            | Command::StepOut
            | Command::ToggleBreakpoint
            | Command::RemoveBreakpoints
            | Command::EditRuns
            | Command::AddDebugger => self.can_run_command(command),
            other => self.offers(other),
        }
    }

    /// The entries of `commands`, in the window's language.
    pub(super) fn entries(&self, commands: &[Command]) -> Vec<MenuEntry> {
        let entry = |command: &Command| MenuEntry::Command {
            command: *command,
            name: commands::name(*command, self.language)
                .unwrap_or_default()
                .into_owned(),
            is_on: self.switched_on(*command),
            can_run: self.can_run(*command),
        };
        commands.iter().map(entry).collect()
    }
}

#[cfg(test)]
mod tests;
