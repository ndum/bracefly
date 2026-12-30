//! The menu bar as AppKit shows it, made from the list in [`crate::menu`] in
//! the language of the interface.

use std::cell::Cell;

use bracefly_core::ui::{Command, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use crate::menu::{self, Adds, Entry, Item, MenuKey};

thread_local! {
    /// The language that the menu bar shows.
    static SHOWN: Cell<Option<Language>> = const { Cell::new(None) };
}

/// Shows the menu bar in `language`, made anew when it shows another one.
pub(crate) fn show(mtm: MainThreadMarker, language: Language) {
    if SHOWN.replace(Some(language)) == Some(language) {
        return;
    }
    let application = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    let mut tag = 0;
    for menu in menu::BAR {
        let (item, submenu) = with_menu(mtm, &menu.title(language));
        for entry in menu.entries {
            submenu.addItem(&item_for(mtm, *entry, tag, language));
            tag += 1;
        }
        match menu.adds {
            Some(Adds::Windows) => application.setWindowsMenu(Some(&submenu)),
            Some(Adds::Search) => application.setHelpMenu(Some(&submenu)),
            None => {}
        }
        bar.addItem(&item);
    }
    application.setMainMenu(Some(&bar));
}

/// The shortcut of `command` as the menu bar shows it: the system moves the
/// signs of the US layout to other keys on the layout of the user.
pub(crate) fn shortcut_label(mtm: MainThreadMarker, command: Command) -> Option<String> {
    let label = menu::shortcut_label(command)?;
    let key = item_of(mtm, command).map(|item| item.keyEquivalent().to_string());
    Some(menu::with_key(label, &key.unwrap_or_default()).into_owned())
}

/// The item of the menu bar for `command`; the system adds its own behind it.
fn item_of(mtm: MainThreadMarker, command: Command) -> Option<Retained<NSMenuItem>> {
    let (menu, tag) = menu::place(command)?;
    let bar = NSApplication::sharedApplication(mtm).mainMenu()?;
    let menu = bar.itemAtIndex(isize::try_from(menu).ok()?)?.submenu()?;
    menu.itemWithTag(isize::try_from(tag).ok()?)
}

/// The command of the item of the menu bar that sent an action.
pub(crate) fn command_of(sender: Option<&AnyObject>) -> Option<Command> {
    let item = sender?.downcast_ref::<NSMenuItem>()?;
    menu::command(usize::try_from(item.tag()).ok()?)
}

/// An item that sends `action` through the responder chain.
pub(crate) fn menu_item(mtm: MainThreadMarker, title: &str, action: Sel) -> Retained<NSMenuItem> {
    // SAFETY: the item's nil target sends the action to the first responder
    // that implements it, which takes the sender as its argument.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            &NSString::new(),
        )
    }
}

/// The item for `entry`, the entry number `tag` of the menu bar.
fn item_for(
    mtm: MainThreadMarker,
    entry: Entry,
    tag: isize,
    language: Language,
) -> Retained<NSMenuItem> {
    if entry == Entry::Services {
        let (item, submenu) = with_menu(mtm, &menu::services(language));
        NSApplication::sharedApplication(mtm).setServicesMenu(Some(&submenu));
        return item;
    }
    let Some(Item { title, action, key }) = entry.item(language) else {
        return NSMenuItem::separatorItem(mtm);
    };
    let item = menu_item(mtm, &title, Sel::register(action));
    item.setTag(tag);
    if let Some(key) = key {
        give_key(&item, key);
    }
    item
}

/// Gives `item` the key `key` with exactly its modifiers.
fn give_key(item: &NSMenuItem, (key, modifiers): MenuKey) {
    let mut flags = NSEventModifierFlags::empty();
    for sign in modifiers.chars() {
        flags |= match sign {
            '⌃' => NSEventModifierFlags::Control,
            '⌥' => NSEventModifierFlags::Option,
            '⇧' => NSEventModifierFlags::Shift,
            _ => NSEventModifierFlags::Command,
        };
    }
    item.setKeyEquivalent(&NSString::from_str(key.encode_utf8(&mut [0; 4])));
    item.setKeyEquivalentModifierMask(flags);
}

/// An item with an empty menu below it, both with the title `title`.
fn with_menu(mtm: MainThreadMarker, title: &str) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    let title = NSString::from_str(title);
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &title);
    let item = NSMenuItem::new(mtm);
    item.setTitle(&title);
    item.setSubmenu(Some(&menu));
    (item, menu)
}
