//! The interface between the core and the platform layers: the platform layer
//! hands the core a few kinds of events and asks it for frames.

mod command;
mod event;
mod language;
mod menu;
mod platform;

use std::sync::Arc;

use crate::fonts;
use crate::frame::{Frame, Viewport};
use crate::system_error::SystemError;
use crate::terminal::{Launch, Running};
use crate::theme::Appearance;
pub use command::{Binding, Command};
pub use event::{Event, HandOver, Key, Modifiers, MouseAction, Wheel, WheelUnit};
pub use language::Language;
pub use menu::{BarMenu, Listing, MenuEntry, TitlePart};
pub use platform::{Facts, Placement, Platform, SaveChoice, SaveQuestion, SettingsWrite};

/// Work for a thread of its own, which returns the event to hand to the app
/// when it is done, if any.
pub type Task = Box<dyn FnOnce() -> Option<Event> + Send>;

/// Starts a program as the platform layer does, from any thread.
pub type Starter = Arc<dyn Fn(&Launch<'_>) -> Result<Running, SystemError> + Send + Sync>;

/// How a window looks after the settings. Sizes count pixels at a scale of 1,
/// on macOS points.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// The name of the font of the text, which need not be installed.
    pub font: Arc<str>,
    /// The size of the font of the text.
    pub font_size: f32,
    /// The height of a line of the text as a multiple of that size.
    pub line_height: f32,
    /// Whether the text shows the ligatures of its font.
    pub has_ligatures: bool,
    /// The name of the font of the terminals, which need not be installed.
    pub terminal_font: Arc<str>,
    /// The size of the font of the terminals.
    pub terminal_font_size: f32,
    /// The size of the font of the interface.
    pub interface_font_size: f32,
    /// The colour scheme, when the user chose one instead of the system's.
    pub appearance: Option<Appearance>,
}

impl Default for Style {
    /// The default font and sizes and the colours of the system.
    fn default() -> Self {
        Self {
            font: Arc::from(fonts::CODE_FONT),
            font_size: 14.0,
            line_height: 1.5,
            has_ligatures: false,
            terminal_font: Arc::from(fonts::CODE_FONT),
            terminal_font_size: 14.0,
            interface_font_size: 13.0,
            appearance: None,
        }
    }
}

impl Style {
    /// Whether it names the same fonts as `other`.
    #[must_use]
    pub fn has_fonts_of(&self, other: &Self) -> bool {
        (&self.font, &self.terminal_font) == (&other.font, &other.terminal_font)
    }
}

/// The first paragraph of `message` and the rest of it: a box shows the first one
/// larger, because it says what the box is about.
#[must_use]
pub fn headline(message: &str) -> (&str, &str) {
    message.split_once("\n\n").unwrap_or((message, ""))
}

/// The shape of the mouse pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerShape {
    /// The bar between two characters: a press puts a cursor there.
    Text,
    /// The arrow.
    Arrow,
    /// An edge that moves to the left and to the right.
    Columns,
    /// An edge that moves up and down.
    Rows,
    /// The hand over a link.
    Link,
}

/// What a platform layer runs: something that draws frames and handles
/// events.
pub trait App {
    /// The frame for `viewport`.
    fn frame(&mut self, viewport: &Viewport) -> Frame;

    /// Takes back `frame`, which has been drawn: the memory of its longest
    /// list serves the next one. The system gives new memory page by page,
    /// which took up to a fifth of the time of a frame.
    fn reuse(&mut self, _frame: Frame) {}

    /// The shape of the pointer at the point `x`, `y` of the window, in
    /// physical pixels from its top left corner.
    fn pointer_shape(&self, x: f32, y: f32, viewport: &Viewport) -> PointerShape;

    /// Handles `event` in a window of `viewport`, with the services of
    /// `platform`; returns whether the window has to be drawn again.
    fn handle(&mut self, event: &Event, viewport: &Viewport, platform: &mut dyn Platform) -> bool;

    /// Called once when the window is open; returns whether the window has to
    /// be drawn again.
    fn started(&mut self, _platform: &mut dyn Platform) -> bool {
        false
    }

    /// Called when the user closes the window; returns whether it may close.
    /// One that stays only until its files are written closes itself then.
    fn close_requested(&mut self, _platform: &mut dyn Platform) -> bool {
        true
    }

    /// Called when the user ends the program from outside its windows, as from
    /// the Dock; returns whether this window lets it. All of them close then.
    fn may_quit(&mut self, platform: &mut dyn Platform) -> bool {
        self.close_requested(platform)
    }

    /// Called when the system asks whether it may end the session of the
    /// user; returns whether this window lets it. Nothing can be put off
    /// here.
    fn may_session_end(&mut self, platform: &mut dyn Platform) -> bool {
        self.close_requested(platform)
    }

    /// Called once the window has closed for good.
    fn closed(&mut self, _platform: &mut dyn Platform) {}

    /// Called when the system ends the session of the user, and with it the
    /// program without closing the window. An installer that replaces the
    /// program closes it after that ([`Self::closed`]), and nothing is asked
    /// any more.
    fn session_ends(&mut self, _platform: &mut dyn Platform) {}

    /// The number of the window among the windows of the editor, for
    /// [`Platform::raise_window`].
    fn window_id(&self) -> u64 {
        0
    }

    /// The title of the window.
    fn title(&self) -> String;

    /// How the window looks; the platform layer asks again after each call.
    fn style(&self) -> Style {
        Style::default()
    }

    /// The language of the interface, which the menu bar of macOS follows; the
    /// platform layer asks again after each call.
    fn language(&self) -> Language {
        Language::default()
    }

    /// Whether the text has the keys and something in it is selected, which is
    /// what a service of macOS can take with [`Command::Copy`].
    fn has_selection(&self) -> bool {
        false
    }

    /// What lies at the point `x`, `y` of the title bar that the app draws, in
    /// physical pixels of a window of `viewport`; `None` below it, or where the
    /// system draws the bar.
    fn title_part(&self, _x: f32, _y: f32, _viewport: &Viewport) -> Option<TitlePart> {
        None
    }

    /// Whether a terminal has the keys. It then gets those that mean nothing
    /// elsewhere as well, and what Control and Alt give as text.
    fn has_raw_keys(&self) -> bool {
        false
    }

    /// Whether the next keys are those of a shortcut that the user looks for. They
    /// come as [`Event::Pressed`] then, but for Escape alone, which is a key as
    /// always.
    fn waits_for_keys(&self) -> bool {
        false
    }

    /// What the shortcut of `command` means at the moment; `None` when it goes to
    /// the program in the terminal that has the keys. Programs know most keys,
    /// but none with ⌘, which `is_known` tells. A command from a menu or from the
    /// palette means itself in any case.
    fn of_shortcut(&self, command: Command, _is_known: bool) -> Option<Command> {
        Some(command)
    }

    /// Whether `command` would do something now. The menu bar of macOS dims by it
    /// what has no key; the others stay as they are, because it sends their keys.
    fn can_do(&self, _command: Command) -> bool {
        true
    }

    /// Whether `command` switches something that is on now, which the menu bar
    /// of macOS shows with a check mark.
    fn is_on(&self, _command: Command) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Command, Event, Key, Language, Modifiers, MouseAction, SaveQuestion, Wheel, WheelUnit,
        headline,
    };

    #[test]
    fn the_question_before_a_file_closes_speaks_the_language_of_the_interface() {
        let ask = |language: Language| {
            let question = SaveQuestion::new("Gr\u{F6}\u{DF}e.txt", language);
            let buttons = [question.save, question.discard, question.cancel];
            let [save, discard, cancel] = buttons.map(std::borrow::Cow::into_owned);
            (
                question.text,
                question.warning.into_owned(),
                [save, discard, cancel],
            )
        };
        let (text, warning, buttons) = ask(Language::English);
        assert_eq!(text, "Save the changes to Gr\u{F6}\u{DF}e.txt?");
        assert_eq!(warning, "Your changes will be lost if you don’t save them.");
        assert_eq!(buttons, ["Save", "Don\u{2019}t Save", "Cancel"]);
        let (text, warning, buttons) = ask(Language::German);
        assert_eq!(text, "Änderungen an Größe.txt speichern?");
        assert_eq!(warning, "Nicht gespeicherte Änderungen gehen verloren.");
        assert_eq!(buttons, ["Speichern", "Nicht speichern", "Abbrechen"]);
        // The name of a file keeps its spelling in Switzerland.
        assert_eq!(ask(Language::SwissGerman).0, text);
    }

    #[test]
    fn the_first_paragraph_of_a_message_is_its_headline() {
        for (message, parts) in [
            ("Delete it?", ("Delete it?", "")),
            (
                "Delete it?\n\nIt is gone then.",
                ("Delete it?", "It is gone then."),
            ),
            // What follows can have paragraphs of its own, and the first one lines.
            ("One\ntwo\n\nthree\n\nfour", ("One\ntwo", "three\n\nfour")),
        ] {
            assert_eq!(headline(message), parts);
        }
    }

    #[test]
    fn what_goes_on_and_how_far_is_written_as_the_language_does() {
        assert_eq!(Language::English.percent(5_u8), "5%");
        assert_eq!(Language::SwissGerman.percent(100_u32), "100 %");
        assert_eq!(Language::English.going_on("Loading"), "Loading\u{2026}");
        assert_eq!(Language::German.going_on("L\u{E4}dt"), "L\u{E4}dt \u{2026}");
    }

    #[test]
    fn a_turn_of_the_wheel_goes_one_way() {
        let turn = |down: f32, right: f32, lines: f32| {
            let unit = WheelUnit::Notches(lines);
            let wheel = Wheel { down, right, unit };
            (wheel.rows(10, 16.0), wheel.sideways(10, 16.0))
        };
        assert_eq!(turn(2.0, 0.0, 3.0), (6.0, 0.0));
        assert_eq!(turn(-0.25, 0.0, 3.0), (-0.75, 0.0));
        assert_eq!(turn(0.0, -1.0, 3.0), (0.0, -3.0));
        // Fingers go a little sideways while they go down, and the other way
        // round; the same both ways goes down.
        assert_eq!(turn(-1.5, 0.5, 1.0), (-1.5, 0.0));
        assert_eq!(turn(0.5, -1.5, 1.0), (0.0, -1.5));
        assert_eq!(turn(1.0, -1.0, 1.0), (1.0, 0.0));
        // Never more than a page for a notch: one line stays in sight.
        assert_eq!(turn(1.0, 0.0, 100.0), (9.0, 0.0));
        assert_eq!(turn(-0.5, 0.0, f32::INFINITY), (-4.5, 0.0));
        assert_eq!(turn(2.0, 0.0, f32::INFINITY), (18.0, 0.0));
        // The system can switch the wheel off.
        assert_eq!(turn(1.0, 0.0, 0.0), (0.0, 0.0));
        let page = Wheel {
            down: 1.0,
            right: 0.0,
            unit: WheelUnit::Notches(f32::INFINITY),
        };
        assert_eq!((page.rows(1, 16.0), page.rows(0, 16.0)), (1.0, 1.0));
    }

    #[test]
    fn fingers_scroll_as_far_as_they_move() {
        let moved = |down: f32, right: f32| Wheel {
            down,
            right,
            unit: WheelUnit::Pixels,
        };
        let down = moved(-24.0, 8.0);
        assert_eq!((down.rows(10, 16.0), down.sideways(10, 16.0)), (-1.5, 0.0));
        // The same way is less in higher rows, and a page does not bound it.
        assert_eq!(down.rows(10, 48.0), -0.5);
        assert_eq!(moved(800.0, 0.0).rows(10, 16.0), 50.0);
        assert_eq!(moved(0.0, 40.0).sideways(10, 16.0), 2.5);
        // A view without a font has no rows.
        assert_eq!(down.rows(10, 0.0), 0.0);
    }

    #[test]
    fn the_language_follows_the_system_and_the_region_the_spelling() {
        assert_eq!(Language::from_system("de-DE", "DE"), Language::German);
        assert_eq!(Language::from_system("de-DE", "CH"), Language::SwissGerman);
        assert_eq!(Language::from_system("de", "li"), Language::SwissGerman);
        assert_eq!(Language::from_system("de_AT", "AT"), Language::German);
        assert_eq!(Language::from_system("en-US", "CH"), Language::English);
        assert_eq!(Language::from_system("fr-CH", "CH"), Language::English);
        assert_eq!(Language::from_system("", ""), Language::English);
        assert_eq!(
            Language::SwissGerman.pick("Close", "Tab schließen"),
            "Tab schliessen"
        );
        assert_eq!(
            Language::German.pick("Close", "Tab schließen"),
            "Tab schließen"
        );
        assert_eq!(Language::English.pick("Close", "Tab schließen"), "Close");
    }

    #[test]
    fn typing_and_the_wheel_leave_a_composition_as_it_is() {
        let press = Event::Mouse {
            action: MouseAction::Press { clicks: 1 },
            x: 0.0,
            y: 0.0,
            modifiers: Modifiers::default(),
        };
        let key = Event::Key {
            key: Key::Left,
            modifiers: Modifiers::default(),
        };
        for event in [press, key, Event::Command(Command::Undo), Event::MenuKey] {
            assert!(event.ends_composition(), "{event:?}");
        }
        let wheel = Event::Scroll {
            wheel: Wheel {
                down: 1.0,
                right: 0.0,
                unit: WheelUnit::Notches(3.0),
            },
            x: 0.0,
            y: 0.0,
        };
        let typed = Event::Text("a".to_owned());
        for event in [typed, wheel, Event::Composition(None), Event::Tick] {
            assert!(!event.ends_composition(), "{event:?}");
        }
    }

    #[test]
    fn switzerland_writes_ss_but_in_names() {
        let swiss = |english, german| Language::SwissGerman.pick(english, german);
        assert_eq!(swiss("Close", "Schließen"), "Schliessen");
        let english = "Close Große Straße.txt?\n\nThe size counts.";
        let german = "Große Straße.txt schließen?\n\nDie Größe zählt, heißt es: „groß“.";
        assert_eq!(
            swiss(english, german),
            "Große Straße.txt schliessen?\n\nDie Grösse zählt, heisst es: „gross“."
        );
        assert_eq!(Language::German.pick(english, german), german);
        // What goes on has its name from there, too.
        let loading = swiss("Loading Maß.txt", "Maß.txt wird geladen, bis es heißt");
        let expected = "Maß.txt wird geladen, bis es heisst \u{2026}";
        assert_eq!(Language::SwissGerman.going_on(&loading), expected);
    }

    #[test]
    fn each_language_has_its_quotation_marks() {
        let quoted = |language: Language| language.quoted("Straße");
        assert_eq!(quoted(Language::English), "\u{201C}Straße\u{201D}");
        assert_eq!(quoted(Language::German), "\u{201E}Straße\u{201C}");
        assert_eq!(quoted(Language::SwissGerman), "\u{AB}Straße\u{BB}");
    }
}
