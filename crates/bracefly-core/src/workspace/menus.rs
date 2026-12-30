//! The context menus that the system draws: that of the file tree, that of the
//! text, that of a tab, and that of the window for every other place. The
//! commands of a menu act on what is chosen, so the secondary button first
//! chooses what it points at: a row of the tree, a tab, or a place in the text.
//! A selection that it points into stays, and the menu is for it. A field of a
//! box, a bar or the tree has the commands of the text that work in it. From
//! the keyboard the menu is that of the tree or the text, whichever has the
//! keys.

use super::bars::Part;
use super::chooser::Chooser;
use super::dialog::Dialog;
use super::input::Input;
use super::lower::Lower;
use super::naming::Field;
use super::overlay::row_height;
use super::preview::Mode;
use super::search::Bar;
use super::{Keys, Workspace};
use crate::frame::Viewport;
use crate::ui::{Command, Event, MenuEntry, Modifiers, MouseAction, Platform, PointerShape};

/// Where a menu opens, in physical pixels from the corner of the islands, and
/// what it offers.
type Menu = ((f32, f32), Vec<MenuEntry>);

/// The point of the window for one that counts from the corner of its islands.
pub(super) fn in_window((x, y): (f32, f32), viewport: &Viewport) -> (f32, f32) {
    let (left, top) = super::origin(viewport);
    (left + x, top + y)
}

impl Workspace {
    /// Shows the context menu asked for at the point `at`, or from the
    /// keyboard; returns whether the window changed.
    pub(super) fn context_menu(
        &mut self,
        at: Option<(f32, f32)>,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let menu = match at {
            Some(at) => self.menu_at(at, viewport, platform),
            None => self.menu_of_the_keys(viewport, platform),
        };
        let Some((at, entries)) = menu else {
            return false;
        };
        platform.show_context_menu(&entries, in_window(at, viewport));
        true
    }

    /// The menu of the text for the field that the secondary button points at,
    /// which gets the keys; `None` for every other event. The caret goes where
    /// a click puts it, unless something is selected in the field.
    pub(super) fn field_menu(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Event::ContextMenu(Some((x, y))) = *event else {
            return None;
        };
        // The text itself and a terminal show the pointer of a text, too.
        let is_text = match self.part_at(x, y, viewport) {
            Some(Part::Text(side)) => self.page_area_on(&self.island(side, viewport)).is_none(),
            Some(Part::Lower) => self.shows_terminal(),
            _ => false,
        };
        if is_text || self.shape_at(x, y, viewport) != PointerShape::Text {
            return None;
        }
        let before = self.field_of_the_keys();
        let before = before.map(|field| (std::ptr::from_ref(field), field.clone()));
        let press = Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x,
            y,
            modifiers: Modifiers::default(),
        };
        self.handle_event(&press, viewport, platform);
        if let Some((place, before)) = before
            && let Some(field) = self.field_of_the_keys()
            && std::ptr::eq(place, field)
            && !before.selected().is_empty()
        {
            *field = before;
        }
        platform.show_context_menu(&joined(self.editing()), in_window((x, y), viewport));
        Some(true)
    }

    /// The field that has the keys, on which the commands of a text work.
    pub(super) fn field_of_the_keys(&mut self) -> Option<&mut Input> {
        if self.dialog.is_some() {
            return self.dialog.as_mut().and_then(Dialog::field_mut);
        }
        if self.chooser.is_some() {
            return self.chooser.as_mut().map(Chooser::input_mut);
        }
        if self.field.is_some() {
            return self.field.as_mut().map(Field::input_mut);
        }
        if self.is_in(Lower::Search) {
            return Some(self.panel.field_mut());
        }
        if self.has_page_field() {
            return self.page_field();
        }
        self.bar_field_mut()
    }

    /// The menu for the point `(x, y)`, once what lies there is chosen;
    /// `None` over a scroll bar.
    fn menu_at(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<Menu> {
        let tab = self.tab_at(x, y, viewport);
        let part = self.part_at(x, y, viewport);
        if self.bar_at(x, y, viewport).is_some() {
            return None;
        }
        if part == Some(Part::Lower) && self.shows_terminal() {
            self.leave_search();
            return Some(((x, y), self.terminal_menu()));
        }
        let on = match part {
            Some(Part::Text(side)) if self.text_on(side).is_some() => self.tabs.shown(side),
            _ => None,
        };
        if tab.is_none() && part != Some(Part::Tree) && on.is_none() {
            return Some(((x, y), self.window_menu(platform)));
        }
        // As with a press of the main button, the search bar lets go of the
        // keys.
        self.set_search_note(None);
        self.leave_search();
        let entries = if let Some(index) = tab {
            self.choose_tab(index);
            self.tab_menu()
        } else if part == Some(Part::Tree) {
            if let Some(index) = self.tree_row_at(y, viewport)
                && let Some(tree) = &mut self.tree
            {
                tree.choose(index, Self::tree_rows(viewport));
            }
            self.keys = Keys::Tree;
            self.tree_menu()?
        } else {
            if let Some(index) = on.filter(|index| *index != self.tabs.active_index()) {
                self.activate(index);
                self.leave_search();
            }
            self.point_into_text((x, y), viewport, platform);
            self.text_menu()
        };
        Some(((x, y), entries))
    }

    /// The menu of what has the keys, below the chosen row of the tree or
    /// below the cursor of the text, which come into sight for it. Without a
    /// text it is that of the window, in the corner of the page.
    fn menu_of_the_keys(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<Menu> {
        let font = viewport.interface;
        match self.keys {
            Keys::Tree => {
                let tree = self.tree.as_mut().filter(|tree| tree.visible)?;
                tree.choose(tree.chosen, Self::tree_rows(viewport));
                #[expect(clippy::cast_precision_loss, reason = "rows of a window")]
                let rows = (tree.chosen - tree.first + 1) as f32;
                let top = viewport.chrome.head;
                let at = (2.0 * font.cell_width, top + rows * row_height(viewport));
                Some((at, self.tree_menu()?))
            }
            // It shows a menu of its own.
            Keys::Changes => None,
            Keys::Text => {
                let Some((area, text)) = self.text_area(viewport) else {
                    let (page, _) = self.area_below_bars(&self.active_island(viewport));
                    let at = (page.x + 2.0 * font.cell_width, page.y + font.line_height);
                    return Some((at, self.window_menu(platform)));
                };
                let tab = self.tabs.active()?;
                if tab.bar.as_ref().is_some_and(Bar::has_keys) {
                    return None;
                }
                let (x, y) = tab.doc_mut().view_of(tab.id).below_cursor(&text);
                Some(((area.x + x, area.y + y), self.text_menu()))
            }
            Keys::Lower => {
                if !self.shows_terminal() {
                    return None;
                }
                let area = self.terminal_area(viewport)?;
                let at = (
                    area.x + 2.0 * font.cell_width,
                    area.y + viewport.chrome.head,
                );
                Some((at, self.terminal_menu()))
            }
        }
    }

    /// Gives the text the keys, and puts its cursor at the point `(x, y)` of
    /// the window unless a cursor or a selection is there.
    fn point_into_text(
        &mut self,
        (x, y): (f32, f32),
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) {
        self.keys = Keys::Text;
        let area = self.text_area(viewport).zip(self.tabs.active());
        let Some(((area, text), tab)) = area else {
            return;
        };
        let (x, y) = (x - area.x, y - area.y);
        let is_chosen = tab.doc_mut().view_of(tab.id).is_chosen_at((x, y), &text);
        if is_chosen {
            return;
        }
        // What a click there does.
        let island = self.active_island(viewport);
        for action in [MouseAction::Press { clicks: 1 }, MouseAction::Release] {
            let event = Event::Mouse {
                action,
                x,
                y,
                modifiers: Modifiers::default(),
            };
            self.forward_to(&island, &event, platform);
        }
    }

    /// Whether `command` switches something that is on now: the tree, the
    /// wrapping of the active file, or an option of the search that would take
    /// the command.
    pub(super) fn switched_on(&self, command: Command) -> bool {
        if !self.offers(command) {
            return false;
        }
        let in_panel = self.is_in(Lower::Search);
        let options = if in_panel {
            self.panel.options()
        } else {
            self.search.query().1
        };
        match command {
            Command::ToggleFileTree => self.shows_files(),
            Command::ToggleChanges => self.changes.is_open,
            Command::AmendCommit => self.amends(),
            Command::ToggleTerminal => self.shows(Lower::Terminals),
            Command::ToggleDebugger => self.shows(Lower::Run),
            Command::ToggleWrapping => {
                let tab = self.active_text();
                tab.is_some_and(|tab| tab.doc().view.wraps())
            }
            Command::SwitchPreview => self.mode_on(self.tabs.side()) != Mode::Text,
            Command::ToggleMatchCase => options.case,
            Command::ToggleWholeWords => options.words,
            Command::ToggleRegex => options.regex,
            Command::ToggleInSelection => {
                let bar = self.tabs.active().and_then(|tab| tab.bar.as_ref());
                bar.is_some_and(Bar::has_scope)
            }
            Command::TogglePreserveCase if in_panel => self.panel.preserves_case(),
            Command::TogglePreserveCase => self.search.replacement().1,
            _ => false,
        }
    }

    /// The menu of the file tree for its chosen row: the search is for folders,
    /// and the root keeps its name and its place, but can close.
    fn tree_menu(&self) -> Option<Vec<MenuEntry>> {
        let tree = self.tree.as_ref()?;
        let row = tree.rows.get(tree.chosen);
        let is_folder = row.is_some_and(|row| row.folder);
        let is_inside = row.is_some_and(|row| row.depth > 0);
        let is_root = row.is_some_and(|row| row.depth == 0);
        let search = [Command::FindInFolder, Command::ReplaceInFolder];
        Some(joined([
            self.entries(&[Command::NewFile, Command::NewFolder]),
            self.entries(if is_folder { &search } else { &[] }),
            self.entries(&[Command::OpenInTerminal]),
            self.entries(if row.is_some_and(|row| !row.folder) {
                &HISTORY
            } else {
                &[]
            }),
            self.entries(if is_inside { &OF_A_FILE } else { &[] }),
            self.entries(if is_root {
                &[Command::CloseFolder]
            } else {
                &[]
            }),
        ]))
    }

    /// The menu of the active tab: the commands of its file are there when the
    /// tree has it.
    fn tab_menu(&self) -> Vec<MenuEntry> {
        let mut closing = vec![Command::CloseTab];
        if self.can_run(Command::CloseOtherTabs) {
            closing.push(Command::CloseOtherTabs);
        }
        if self.tabs.len() > 1 {
            closing.push(Command::CloseAllTabs);
        }
        let is_in_tree = self.active_in_tree().is_some();
        joined([
            self.entries(&closing),
            self.entries_for_sides(),
            self.entries(if self.active_path().is_some() {
                &HISTORY
            } else {
                &[]
            }),
            self.entries(if is_in_tree { &OF_A_FILE } else { &[] }),
        ])
    }

    /// The commands that work on a text and in a field, in their two groups.
    pub(super) fn editing(&self) -> [Vec<MenuEntry>; 2] {
        [
            self.entries(&[Command::Cut, Command::Copy, Command::Paste]),
            self.entries(&[Command::SelectAll]),
        ]
    }

    /// The menu of the text.
    fn text_menu(&self) -> Vec<MenuEntry> {
        let mut view = self.entries(&[Command::ToggleWrapping]);
        view.push(self.zoom());
        let [clipboard, all] = self.editing();
        let change = [Command::RevertChange, Command::CompareWithCommit];
        joined([
            clipboard,
            all,
            self.entries(if self.has_change_at_cursor() {
                &change
            } else {
                &[]
            }),
            self.entries(&[Command::Find, Command::Replace, Command::GoToLine]),
            view,
            self.entries(&OF_THE_EDITOR),
        ])
    }

    /// The menu of the window, for the places that have none of their own.
    /// Where Open is for folders only, Open File is beside it.
    fn window_menu(&self, platform: &dyn Platform) -> Vec<MenuEntry> {
        let mut files = vec![Command::NewFile, Command::Open];
        if !platform.has_keys_of_macos() {
            files.push(Command::OpenFile);
        }
        if !self.closed.is_empty() {
            files.push(Command::ReopenClosedTab);
        }
        let tree = [Command::ToggleFileTree];
        let mut view = self.entries(if self.tree.is_some() { &tree } else { &[] });
        view.push(self.zoom());
        joined([self.entries(&files), view, self.entries(&OF_THE_EDITOR)])
    }

    /// The menu that changes the size of the text.
    fn zoom(&self) -> MenuEntry {
        let sizes = [
            Command::LargerFont,
            Command::SmallerFont,
            Command::ResetFontSize,
        ];
        MenuEntry::Menu("Zoom".to_owned(), self.entries(&sizes))
    }
}

/// What leads to the earlier states of a file.
const HISTORY: [Command; 1] = [Command::FileHistory];
/// The commands for a file or a folder of the tree.
const OF_A_FILE: [Command; 2] = [Command::Rename, Command::MoveToTrash];
/// The commands that lead to all others and to the settings.
const OF_THE_EDITOR: [Command; 2] = [Command::CommandPalette, Command::Settings];

/// A menu of the `groups` that have entries, with a line between them.
pub(super) fn joined(groups: impl IntoIterator<Item = Vec<MenuEntry>>) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !entries.is_empty() {
            entries.push(MenuEntry::Separator);
        }
        entries.extend(group);
    }
    entries
}
