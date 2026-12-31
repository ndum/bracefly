//! The keys of a window: gestures of the modifier keys, shortcuts, characters, and what an
//! input method composes.

use bracefly_core::ui::{Command, Event};

use super::dispatch;
use super::pointer::hide_pointer;
use super::{BUSY, Deferred, Message, State};
use crate::keyboard::{
    forget_dead_key, is_down, key, label, modifiers, pressed, raw_key, raw_shortcut, scan_code,
    shortcut, types_character,
};
use crate::win32::{
    GetMessageTime, LRESULT, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_PROCESSKEY, VK_RWIN, VK_SHIFT,
};

/// A key goes down: a gesture, a shortcut, or a key of its own.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn down(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, lparam, .. } = message;
        let modifiers = modifiers();
        let code = VIRTUAL_KEY(u16::try_from(wparam.0).unwrap_or(0));
        (*state).shortcut_char = false;
        (*state).has_key = false;
        // Bit 30 of lparam: the key was already down, a repeat; bit
        // 29: Alt is down, and no Control with it.
        let repeat = (lparam.0 >> 30) & 1 == 1;
        // The app waits for the keys of a shortcut, which run nothing then.
        let waits = (*state).waits_for_keys();
        // They run nothing either while they are held longer. The key that made the app
        // wait can still be held, too, and is not the one that the user looks for.
        if repeat && (waits || (*state).was_looked_up) {
            swallow(state);
            return LRESULT(0);
        }
        (*state).was_looked_up = false;
        let alt = modifiers.alt || (lparam.0 >> 29) & 1 == 1;
        (*state).alt.press(code, alt, repeat);
        let time = GetMessageTime().cast_unsigned();
        let other = alt || is_down(VK_LWIN) || is_down(VK_RWIN);
        if code != VK_SHIFT || modifiers.control || other {
            (*state).double_shift.other_key(time);
        } else if !repeat {
            (*state).double_shift.press(time);
        }
        // An input method took the key.
        if code == VK_PROCESSKEY {
            (*state).double_control.other_key(time);
            return message.default();
        }
        if code == VK_CONTROL {
            if modifiers.shift || other {
                (*state).double_control.other_key(time);
            } else if !repeat {
                (*state).double_control.press(time);
            }
            return message.default();
        }
        let is_raw = (*state).has_raw_keys();
        let keys = if waits {
            pressed(code, modifiers, (*state).language)
        } else {
            None
        };
        // Control pressed twice and held gives the arrows another meaning.
        let twice = key(code, modifiers).filter(|_| !is_raw);
        if let Some(event) = twice.and_then(|key| (*state).double_control.event(key)) {
            match (keys, event) {
                (Some(keys), event) => {
                    // Control is among them.
                    let first = keys.split('+').next().unwrap_or_default();
                    let command = match event {
                        Event::Command(command) => Some(command),
                        _ => None,
                    };
                    look_up(state, format!("{first}, {keys}"), command);
                }
                (None, event) => dispatch(state, &event),
            }
            return LRESULT(0);
        }
        (*state).double_control.other_key(time);
        let typed = modifiers.control && modifiers.alt && types_character(code, lparam);
        let command = if typed {
            None
        } else {
            shortcut(code, scan_code(lparam), modifiers)
        };
        if let Some(keys) = keys {
            look_up(state, keys, command);
            return LRESULT(0);
        }
        // Nobody may ask an app now what the keys do. They wait with everything else.
        if BUSY.get()
            && let Some(command) = command
        {
            (*state).shortcut_char = true;
            (*state).has_key = true;
            let key = key(code, modifiers).map(|key| Event::Key { key, modifiers });
            (*state).deferred.push(Deferred::Shortcut(command, key));
            return LRESULT(0);
        }
        let command = if is_raw {
            let own = raw_shortcut(code, modifiers);
            own.or_else(|| (*state).app.of_shortcut(command?, true))
        } else {
            command.and_then(|command| (*state).app.of_shortcut(command, true))
        };
        if let Some(command) = command {
            (*state).shortcut_char = true;
            (*state).has_key = true;
            dispatch(state, &Event::Command(command));
            return LRESULT(0);
        }
        let key = match key(code, modifiers) {
            None if is_raw => raw_key(code, modifiers),
            key => key,
        };
        match key {
            Some(key) => {
                (*state).has_key = true;
                // With Alt some of them give a character as well, for which the system
                // would ring the bell.
                (*state).shortcut_char = modifiers.alt;
                dispatch(state, &Event::Key { key, modifiers });
                LRESULT(0)
            }
            None => message.default(),
        }
    }
}

/// Tells the app which `keys` were pressed while it waits for those of a shortcut, and
/// that they run `command` otherwise.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn look_up(state: *mut State, keys: String, command: Option<Command>) {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        swallow(state);
        (*state).has_key = true;
        dispatch(state, &Event::Pressed { keys, command });
    }
}

/// Lets the key whose message is being handled type nothing, neither a character of its
/// own nor an accent on the next one.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
unsafe fn swallow(state: *mut State) {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        (*state).shortcut_char = true;
        (*state).was_looked_up = true;
    }
    forget_dead_key();
}

/// A key goes up, which can end a gesture.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn up(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, .. } = message;
        let time = GetMessageTime().cast_unsigned();
        if wparam.0 == usize::from(VK_CONTROL.0) {
            (*state).double_control.release(time);
        }
        if wparam.0 == usize::from(VK_SHIFT.0) && (*state).double_shift.release(time) {
            let command = Command::SearchEverywhere;
            let keys = if (*state).waits_for_keys() {
                label(command, (*state).language)
            } else {
                None
            };
            match keys {
                Some(keys) => look_up(state, keys, Some(command)),
                None => dispatch(state, &Event::Command(command)),
            }
        }
        message.default()
    }
}

/// In a terminal a character with Alt comes behind an escape, as from the terminals with
/// real keys. Alt+Space stays with the system.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn raw_character(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, .. } = message;
        let unit = u16::try_from(wparam.0).unwrap_or(0);
        if !(*state).has_key
            && let Some(character) = char::from_u32(u32::from(unit))
        {
            dispatch(state, &Event::Text(format!("\u{1B}{character}")));
        }
        LRESULT(0)
    }
}

/// A character that Windows makes of a key.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn character(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { wparam, .. } = message;
        if (*state).was_looked_up {
            return LRESULT(0);
        }
        let unit = u16::try_from(wparam.0).unwrap_or(0);
        let units = match (unit, (*state).high_surrogate.take()) {
            (0xD800..=0xDBFF, _) => {
                (*state).high_surrogate = Some(unit);
                None
            }
            (0xDC00..=0xDFFF, Some(high)) => Some(vec![high, unit]),
            _ => Some(vec![unit]),
        };
        if let Some(units) = units {
            let mut text = String::from_utf16_lossy(&units);
            let is_raw = (*state).has_raw_keys();
            // Windows makes a space of Control+Space as well, which is
            // the sign with the number zero for a program, and nothing
            // to type behind the shortcut.
            if text == " " && modifiers().control && !modifiers().alt {
                if (*state).shortcut_char {
                    return LRESULT(0);
                }
                if is_raw {
                    "\0".clone_into(&mut text);
                }
            }
            // Control characters come as keys or as shortcuts, but for
            // a terminal, whose program knows them as such.
            let is_control = text.chars().any(char::is_control);
            if !is_control || (is_raw && !(*state).has_key) {
                dispatch(state, &Event::Text(text));
                hide_pointer(state);
            }
        }
        LRESULT(0)
    }
}

/// An input method composes something, or hands over what it made.
///
/// # Safety
///
/// `state` is that of the window that gets the message, which is being handled.
pub(super) unsafe fn compose(state: *mut State, message: Message) -> LRESULT {
    // SAFETY: as the caller says; no other reference to the state is alive meanwhile.
    unsafe {
        let Message { window, lparam, .. } = message;
        for event in crate::ime::events(window, lparam) {
            if let Event::Composition(composed) = &event {
                (*state).composed.clone_from(composed);
            }
            let is_typed = matches!(event, Event::Text(_));
            dispatch(state, &event);
            if is_typed {
                hide_pointer(state);
            }
        }
        LRESULT(0)
    }
}

/// Has what an input method composes typed at once, because the user does
/// something else: the messages for it come before this returns.
///
/// # Safety
///
/// `state` must be the live state of a window of this thread.
pub(super) unsafe fn finish_composition(state: *mut State) {
    // SAFETY: the caller guarantees that `state` is live.
    unsafe {
        if (*state).composed.is_some() {
            crate::ime::complete((*state).window);
        }
    }
}
