//! The menu that the secondary button opens.

use super::{EditorView, MENU};
use crate::menu_bar;
use bracefly_core::ui::{Command, MenuEntry};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSControlStateValueOn, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSString};

use super::view_with;
/// Shows the context menu with `entries` at `at` in pixels from the top left
/// corner of the editor view until it closes; the chosen entry comes back
/// through the main queue as a command, and Paste at once.
pub(crate) fn pop_up_menu(
    mtm: MainThreadMarker,
    window: u64,
    entries: &[MenuEntry],
    (x, y): (f32, f32),
) {
    let Some(view) = view_with(window) else {
        return;
    };
    let mut commands = Vec::new();
    let menu = menu_of(mtm, &view, entries, &mut commands);
    MENU.with(|menu| *menu.borrow_mut() = commands);
    let scale = view
        .window()
        .map_or(1.0, |window| window.backingScaleFactor());
    let height = view.bounds().size.height;
    // AppKit counts from the bottom, the core from the top.
    let location = NSPoint::new(f64::from(x) / scale, height - f64::from(y) / scale);
    let place: &NSView = &view;
    menu.popUpMenuPositioningItem_atLocation_inView(None, location, Some(place));
}

/// A menu of `entries` whose actions go to `view`; their commands join
/// `commands`, and the tag of an entry is the place of its command there.
fn menu_of(
    mtm: MainThreadMarker,
    view: &EditorView,
    entries: &[MenuEntry],
    commands: &mut Vec<Command>,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for entry in entries {
        match entry {
            MenuEntry::Command {
                command,
                name,
                is_on,
                can_run,
            } => {
                // By this action macOS knows that the user wants to paste, and lets the
                // program read the clipboard without asking.
                let action = if *command == Command::Paste {
                    sel!(paste:)
                } else {
                    sel!(contextMenuEntry:)
                };
                let item = menu_bar::menu_item(mtm, name, action);
                item.setEnabled(*can_run);
                item.setTag(isize::try_from(commands.len()).unwrap_or_default());
                if *is_on {
                    item.setState(NSControlStateValueOn);
                }
                let target: &AnyObject = view;
                // SAFETY: the view implements the action and outlives the
                // menu, which lives only through the call that shows it.
                unsafe { item.setTarget(Some(target)) };
                menu.addItem(&item);
                commands.push(*command);
            }
            MenuEntry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            MenuEntry::Menu(name, entries) => {
                let item = NSMenuItem::new(mtm);
                item.setTitle(&NSString::from_str(name));
                item.setSubmenu(Some(&menu_of(mtm, view, entries, commands)));
                menu.addItem(&item);
            }
        }
    }
    menu
}
