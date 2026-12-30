//! The menus that a window opens, with a message to itself, so that the app is free by then.

use super::{Menu, Menus};
use super::{Message, State};
use super::{opened, post_event};
use crate::menu::{command_of, context_menu, popup};
use crate::title_bar;
use bracefly_core::ui::Event;
use windows::Win32::Foundation::LRESULT;

/// Opens the menu that came with the message, and runs what the user chooses.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn open_menu(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        // SAFETY: the window boxed the menu for itself with this
        // message.
        let Some((entries, at)) = opened::<Menu>(message.code, lparam) else {
            return LRESULT(0);
        };
        // While the menu is open, the window gets its messages and
        // may even close: its state is not touched after it.
        let language = (*state).app.language();
        if let Some(command) = context_menu(window, &entries, at, language) {
            post_event(window, Event::Command(command));
        }
        LRESULT(0)
    }
}

/// The same with the menus of the title bar.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn open_menu_bar(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        // SAFETY: the window boxed the menus for itself with this
        // message.
        let Some((menus, first, by_key)) = opened::<Menus>(message.code, lparam) else {
            return LRESULT(0);
        };
        // As above, the state is not touched after they have opened.
        let language = (*state).app.language();
        let make = |menu: usize| popup(&menus[menu].entries, language);
        let tell = |open| post_event(window, Event::MenuOpen(open));
        let chosen = title_bar::run(window, &menus, first, by_key, make, tell);
        if let Some((menu, number)) = chosen
            && let Some(command) = command_of(&menus[menu].entries, number)
        {
            post_event(window, Event::Command(command));
        }
        LRESULT(0)
    }
}
