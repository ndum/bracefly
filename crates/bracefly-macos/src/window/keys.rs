//! The keys of a window beside the text input of the system: gestures of the modifier keys,
//! shortcuts, the keys of a terminal, those of a shortcut that the user looks for, and the
//! end of what an input method composes.

use super::EditorView;
use crate::input::{Held, Raw, arrow, command_of_place, keys_pressed, milliseconds, raw};
use crate::menu::{in_language, shortcut_label};
use bracefly_core::composition::Composition;
use bracefly_core::gesture::DoublePress;
use bracefly_core::ui::{Command, Event, Language, Modifiers};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSArray;

/// Whether the menu bar is only asked what the keys of an event run, and what it says.
/// It knows the keys of its items on the layout of the user alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Lookup {
    #[default]
    Off,
    Nothing,
    Found(Command),
}

/// The modifier keys of shortcuts, in the order in which macOS writes them.
const MODIFIERS: [NSEventModifierFlags; 4] = [
    NSEventModifierFlags::Control,
    NSEventModifierFlags::Option,
    NSEventModifierFlags::Shift,
    NSEventModifierFlags::Command,
];

/// Those of [`MODIFIERS`] that are held with `event`.
fn held(event: &NSEvent) -> [bool; 4] {
    MODIFIERS.map(|modifier| event.modifierFlags().contains(modifier))
}

/// The command of `event`, if it is Control and Tab, or that with Shift.
fn switches_tabs(event: &NSEvent) -> Option<Command> {
    // 48 is kVK_Tab.
    let flags = event.modifierFlags();
    if event.keyCode() != 48 || !flags.contains(NSEventModifierFlags::Control) {
        return None;
    }
    Some(if flags.contains(NSEventModifierFlags::Shift) {
        Command::SwitchTabBack
    } else {
        Command::SwitchTab
    })
}

/// The command of a shortcut that the menu bar does not have, or not at the place that it
/// has on the layout of the user.
pub(super) fn command_beside_menu(event: &NSEvent) -> Option<Command> {
    let held = held(event);
    // ⌃ ⌥ E is In Selection in the search and Preserve Case in the row of
    // Replace; letters go by their labels.
    if held == [true, true, false, false] {
        let key = event.charactersIgnoringModifiers();
        let is_it = key.is_some_and(|key| key.to_string().eq_ignore_ascii_case("e"));
        return is_it.then_some(Command::InSelectionOrPreserveCase);
    }
    // The menus have these keys as well, but on another layout the system gives them
    // other places, and Shift makes other characters of them than a menu knows.
    let held = match held {
        [false, false, false, true] => Held::Command,
        [false, true, false, true] => Held::OptionCommand,
        [false, false, true, true] => Held::ShiftCommand,
        [true, false, true, false] => Held::ControlShift,
        [false, true, false, false] => Held::Option,
        _ => return None,
    };
    command_of_place(held, event.keyCode())
}

impl EditorView {
    /// Ends the gestures of the modifier keys, because `event` came in between.
    fn end_presses(&self, event: &NSEvent) {
        let time = milliseconds(event.timestamp());
        for gesture in [&self.ivars().double_shift, &self.ivars().double_option] {
            let mut presses = gesture.get();
            presses.other_key(time);
            gesture.set(presses);
        }
    }

    /// Tells the app which keys went down, and what they run otherwise, while it waits
    /// for those of a shortcut; returns whether it does. Escape alone, which ends the
    /// waiting, goes its usual way.
    pub(super) fn key_is_looked_up(&self, event: &NSEvent) -> bool {
        let is_key_window = || self.window().is_some_and(|window| window.isKeyWindow());
        let waits = self.waits_for_keys() && is_key_window();
        // They run nothing either while they are held longer. The key that made the app
        // wait can still be held, too, and is not the one that the user looks for.
        let was_looked_up = &self.ivars().was_looked_up;
        if event.isARepeat() && (waits || was_looked_up.get()) {
            return true;
        }
        was_looked_up.set(false);
        if !waits {
            return false;
        }
        let (code, held) = (event.keyCode(), held(event));
        // 53 is kVK_Escape.
        if code == 53 && held == [false; 4] {
            return false;
        }
        // Option pressed twice and held gives the arrows another meaning.
        let twice = self.ivars().double_option.get();
        let gesture = arrow(code).and_then(|key| twice.event(key));
        self.end_presses(event);
        let typed = event.charactersByApplyingModifiers(NSEventModifierFlags::empty());
        let typed = typed.map(|typed| crate::plain(&typed));
        let keys = keys_pressed(code, &typed.unwrap_or_default(), held);
        let (keys, command) = match gesture {
            Some(Event::Command(command)) => (format!("⌥, {keys}"), Some(command)),
            Some(_) => (format!("⌥, {keys}"), None),
            None => (keys, self.command_of_keys(event)),
        };
        was_looked_up.set(true);
        let language = self.ask_app(|app| app.language());
        let keys = in_language(keys, language.unwrap_or(Language::English));
        self.dispatch(&Event::Pressed { keys, command });
        true
    }

    /// The command that the keys of `event` run, which does not run for this.
    fn command_of_keys(&self, event: &NSEvent) -> Option<Command> {
        if let Some(command) = switches_tabs(event) {
            return Some(command);
        }
        let lookup = &self.ivars().lookup;
        lookup.set(Lookup::Nothing);
        if let Some(bar) = NSApplication::sharedApplication(self.mtm()).mainMenu() {
            bar.performKeyEquivalent(event);
        }
        match lookup.replace(Lookup::Off) {
            Lookup::Found(command) => Some(command),
            Lookup::Off | Lookup::Nothing => command_beside_menu(event),
        }
    }

    /// Shift was pressed twice, which searches everywhere.
    pub(super) fn shift_pressed_twice(&self) {
        let command = Command::SearchEverywhere;
        let keys = shortcut_label(command).filter(|_| self.waits_for_keys());
        self.dispatch(&match keys {
            Some(keys) => Event::Pressed {
                keys: keys.to_owned(),
                command: Some(command),
            },
            None => Event::Command(command),
        });
    }

    /// Tells the gestures of the modifier keys that another key went down. One
    /// that Option pressed twice and held gives a meaning does what it means
    /// and leaves the gesture as it is; returns whether it was one.
    pub(super) fn key_in_gestures(&self, event: &NSEvent) -> bool {
        let time = milliseconds(event.timestamp());
        let mut shift = self.ivars().double_shift.get();
        shift.other_key(time);
        self.ivars().double_shift.set(shift);
        let mut option = self.ivars().double_option.get();
        if let Some(core_event) = arrow(event.keyCode()).and_then(|key| option.event(key)) {
            self.dispatch(&core_event);
            return true;
        }
        option.other_key(time);
        self.ivars().double_option.set(option);
        false
    }

    /// Runs what the shortcut of `command` means now: while a terminal has the
    /// keys, those of the tabs are for the terminals. No program knows a key
    /// that comes this way.
    pub(super) fn run_shortcut(&self, command: Command) {
        let meant = self.ivars().state.try_borrow().map(|state| {
            let app = state.as_ref().map(|state| &state.app);
            app.and_then(|app| app.of_shortcut(command, false))
        });
        // While a call holds the app, the command waits as it is.
        if let Some(command) = meant.unwrap_or(Some(command)) {
            self.dispatch(&Event::Command(command));
        }
    }

    /// Runs `command` of the menu bar, chosen there or by its key, unless somebody only
    /// asks what the key runs.
    pub(super) fn run_from_menu(&self, command: Command) {
        if self.ivars().lookup.get() != Lookup::Off {
            self.ivars().lookup.set(Lookup::Found(command));
            return;
        }
        let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
        // kVK_Return, kVK_ANSI_KeypadEnter and kVK_Space choose an item of the
        // open menu.
        let is_its_key = |event: Retained<NSEvent>| {
            event.r#type() == NSEventType::KeyDown && !matches!(event.keyCode(), 36 | 76 | 49)
        };
        if event.is_some_and(is_its_key) {
            self.run_shortcut(command);
        } else {
            self.dispatch(&Event::Command(command));
        }
    }

    /// Hands a key to the program in the terminal that has the keys; returns
    /// false for one that the window takes as always. A composition under way,
    /// such as a dead key, keeps the key.
    pub(super) fn key_for_terminal(&self, event: &NSEvent) -> bool {
        let is_key_window = || self.window().is_some_and(|window| window.isKeyWindow());
        if !self.has_raw_keys() || self.is_composing() || !is_key_window() {
            return false;
        }
        // What is typed between two presses of Shift ends that gesture.
        self.end_presses(event);
        let flags = event.modifierFlags();
        let modifiers = Modifiers {
            shift: flags.contains(NSEventModifierFlags::Shift),
            control: flags.contains(NSEventModifierFlags::Control),
            alt: flags.contains(NSEventModifierFlags::Option),
        };
        let with_command = flags.contains(NSEventModifierFlags::Command);
        match raw(event.keyCode(), with_command, modifiers) {
            Raw::Window => return false,
            // fn with a letter is for the system.
            Raw::Text | Raw::Control if flags.contains(NSEventModifierFlags::Function) => {
                return false;
            }
            Raw::Key(key) => self.dispatch(&Event::Key { key, modifiers }),
            Raw::Sign(sign) => self.dispatch(&Event::Text(sign.to_string())),
            Raw::Control => {
                let typed = event.characters().map(|typed| crate::plain(&typed));
                if let Some(mut typed) = typed.filter(|typed| !typed.is_empty()) {
                    // With Space it is the sign with the number zero.
                    if typed == " " {
                        "\0".clone_into(&mut typed);
                    }
                    // Alt puts an escape before it.
                    let escape = if modifiers.alt { "\u{1B}" } else { "" };
                    self.dispatch(&Event::Text(format!("{escape}{typed}")));
                }
            }
            Raw::Text => self.interpretKeyEvents(&NSArray::from_slice(&[event])),
        }
        true
    }

    /// Switches tabs for Control and Tab, back with Shift; returns whether it
    /// was that key.
    pub(super) fn key_switches_tabs(&self, event: &NSEvent) -> bool {
        let command = switches_tabs(event);
        if let Some(command) = command {
            self.run_shortcut(command);
        }
        command.is_some()
    }

    /// Takes an arrow key or its like, alone or with Shift; returns whether it
    /// was one. AppKit would look it up in the menu bar first and ask for every
    /// item there whether it applies, which takes longer than all that the
    /// editor does until the frame.
    pub(super) fn key_in_no_menu(&self, event: &NSEvent) -> bool {
        let others = NSEventModifierFlags::Control
            | NSEventModifierFlags::Option
            | NSEventModifierFlags::Command;
        // From kVK_Home to kVK_ForwardDelete with kVK_PageUp in between,
        // kVK_End, kVK_PageDown, and from kVK_LeftArrow to kVK_UpArrow.
        let ours = matches!(event.keyCode(), 0x73..=0x75 | 0x77 | 0x79 | 0x7B..=0x7E)
            && !event.modifierFlags().intersects(others)
            && self.window().is_some_and(|window| window.isKeyWindow());
        if ours {
            self.keyDown(event);
        }
        ours
    }

    /// Ends the gestures of the modifier keys: the mouse came in between, or
    /// the window lost the keys.
    pub(super) fn end_gestures(&self) {
        self.ivars().double_option.set(DoublePress::default());
        self.ivars().double_shift.set(DoublePress::default());
    }

    /// Whether an input method composes something, or a dead key waits for its
    /// letter.
    pub(super) fn is_composing(&self) -> bool {
        self.ivars().marked.borrow().is_some()
    }

    /// Takes what is composed now, and has the app show it.
    pub(super) fn compose(&self, composed: Option<Composition>) {
        let before = self.ivars().marked.replace(composed.clone());
        if before != composed {
            self.dispatch(&Event::Composition(composed));
        }
    }

    /// Types what is composed as it stands; returns whether there was anything.
    pub(super) fn type_composition(&self) -> bool {
        let composed = self.ivars().marked.borrow().clone();
        let Some(composed) = composed else {
            return false;
        };
        self.compose(None);
        self.dispatch(&Event::Text(composed.text().to_owned()));
        true
    }

    /// The same because the user does something else, and has the input method
    /// forget it.
    pub(super) fn finish_composition(&self) {
        if self.type_composition()
            && let Some(context) = self.inputContext()
        {
            context.discardMarkedText();
        }
    }
}
