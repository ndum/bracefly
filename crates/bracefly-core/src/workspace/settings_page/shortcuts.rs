//! The keyboard shortcuts on the page of the settings: the commands of the menus
//! with their keys, and what finds them. Words find them by their names and by the
//! menus, and by the names of the keys in English and in German. After a press on
//! the button beside the field the next keys that are pressed find the command that
//! they run, which does not run then.
//!
//! Words that are all names of keys are a shortcut: a key alone finds every shortcut
//! with it, modifiers alone find every one that has them, and both together find the
//! one that they are.

use std::borrow::Cow;

use super::super::input::Input;
use super::super::{Keys, Workspace};
use super::content::{Field, Writer, counted, draw_field};
use super::{Focus, Page, Part, Row, Target};
use crate::access::{self, Role};
use crate::commands;
use crate::frame::{Rect, Viewport};
use crate::scroll::Offset;
use crate::settings::Section;
use crate::ui::{Command, Event, Key, Language, MouseAction};
use crate::workspace::controls::Control;
use crate::workspace::fields::contains;
use crate::workspace::sheet::Style;
use crate::workspace::title;

/// The height of the row of a command with its keys, that of the field and the button,
/// the room above both and between them, and the least width of the field beside the
/// button, in pixels at 100 % for letters of 13 pixels.
const COMMAND: f32 = 34.0;
const FIELD: f32 = 32.0;
const ABOVE: f32 = 14.0;
const BETWEEN: f32 = 8.0;
const LEAST: f32 = 200.0;

/// The keys with a name whose sign a Mac shows.
const TAB: char = '\u{21E5}';
const BACKSPACE: char = '\u{232B}';
const DELETE: char = '\u{2326}';
const INSERT: char = '\u{2380}';
const UP: char = '\u{2191}';
const DOWN: char = '\u{2193}';
const LEFT: char = '\u{2190}';
const RIGHT: char = '\u{2192}';

/// A key of a shortcut, whatever it is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Cap {
    Control,
    Alt,
    Shift,
    Command,
    /// A key by its sign or by the small letter that it types.
    Sign(char),
    Function(u8),
}

impl Cap {
    /// The key that is called `name`, in small letters, on a keyboard for Windows or
    /// for a Mac, in English or in German.
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "\u{2303}" | "ctrl" | "control" | "strg" | "steuerung" => Self::Control,
            "\u{2325}" | "alt" | "option" | "opt" | "wahl" | "wahltaste" => Self::Alt,
            "\u{21E7}" | "shift" | "umschalt" | "umschalttaste" => Self::Shift,
            "\u{2318}" | "cmd" | "command" | "befehl" | "befehlstaste" => Self::Command,
            "tab" | "tabulator" => Self::Sign(TAB),
            "space" | "leertaste" => Self::Sign(' '),
            "backspace" | "rücktaste" => Self::Sign(BACKSPACE),
            "delete" | "del" | "entf" => Self::Sign(DELETE),
            "insert" | "ins" | "einfg" => Self::Sign(INSERT),
            "up" | "hoch" | "oben" => Self::Sign(UP),
            "down" | "runter" | "unten" => Self::Sign(DOWN),
            "left" | "links" => Self::Sign(LEFT),
            "right" | "rechts" => Self::Sign(RIGHT),
            _ => {
                let number = name
                    .strip_prefix('f')
                    .and_then(|number| number.parse().ok());
                if let Some(number @ 1..=24) = number {
                    return Some(Self::Function(number));
                }
                let mut characters = name.chars();
                return match (characters.next(), characters.next()) {
                    (Some(sign), None) => Some(Self::Sign(sign)),
                    _ => None,
                };
            }
        })
    }

    const fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::Control | Self::Alt | Self::Shift | Self::Command
        )
    }

    /// Whether somebody who searches this key means `own`: the big key that deletes
    /// backwards is called Delete on a Mac.
    fn means(self, own: Self) -> bool {
        self == own || self == Self::Sign(DELETE) && own == Self::Sign(BACKSPACE)
    }
}

/// The keys that `text` names, sorted; `None` when something in it names none. A plus
/// or a hyphen joins two of them, and where it joins nothing it is a key itself.
fn caps_in(text: &str) -> Option<Vec<Cap>> {
    let mut caps = Vec::new();
    let mut rest = text.trim();
    // The first character of the key before, until something joins the next one to it.
    let mut before: Option<char> = None;
    while let Some(first) = rest.chars().next() {
        let behind = &rest[first.len_utf8()..];
        if first.is_whitespace() {
            rest = behind;
            continue;
        }
        let joins = match first {
            // Signs stand side by side, so at the end of them it is a key.
            '+' | '-' => before.is_some_and(|own| own.is_alphanumeric() || !behind.is_empty()),
            ',' => before.is_some() && behind.starts_with(char::is_whitespace),
            _ => false,
        };
        if joins {
            (rest, before) = (behind, None);
            continue;
        }
        let end = if first.is_alphanumeric() {
            let is_other = |own: char| !own.is_alphanumeric();
            rest.find(is_other).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (name, behind) = rest.split_at(end);
        caps.push(Cap::named(&name.to_lowercase())?);
        (rest, before) = (behind, Some(first));
    }
    caps.sort_unstable();
    Some(caps)
}

/// Whether the keys `searched` find the shortcut with the keys `own`.
fn find_caps(searched: &[Cap], own: &[Cap]) -> bool {
    let modifiers = { searched.iter() }.filter(|cap| cap.is_modifier()).count();
    if modifiers > 0 && modifiers < searched.len() {
        let mut pairs = searched.iter().zip(own);
        return searched.len() == own.len() && pairs.all(|(searched, own)| searched.means(*own));
    }
    // Shift pressed twice has it twice.
    let mut rest = own.to_vec();
    searched.iter().all(|searched| {
        let place = rest.iter().position(|own| searched.means(*own));
        place.map(|place| rest.remove(place)).is_some()
    })
}

/// What is looked for among the commands.
pub(super) enum Query {
    /// These words in small letters, each with the keys that it names, and the keys
    /// that all of them name together.
    Words(Vec<(String, Option<Vec<Cap>>)>, Option<Vec<Cap>>),
    /// The keys that were pressed, and what they run.
    Pressed(Option<Vec<Cap>>, Option<Command>),
}

impl Query {
    /// What the user typed; nothing finds everything.
    pub(super) fn typed(text: &str) -> Self {
        let words = text.split_whitespace();
        let words = words.map(|word| (word.to_lowercase(), caps_in(word)));
        Self::Words(words.collect(), caps_in(text))
    }

    /// Whether it finds `command`, of which `said` is said and which has the keys `own`.
    fn finds(&self, command: Command, said: &str, own: Option<&[Cap]>) -> bool {
        let is_own = |caps: &Option<Vec<Cap>>| {
            let pair = caps.as_deref().zip(own);
            pair.is_some_and(|(caps, own)| find_caps(caps, own))
        };
        match self {
            Self::Words(words, all) => {
                let said = said.to_lowercase();
                // Where all of them are keys, a letter among them is no word.
                let mut found = words.iter().map(|(word, caps)| {
                    said.contains(word.as_str()) || all.is_none() && is_own(caps)
                });
                found.all(|is_found| is_found) || is_own(all)
            }
            Self::Pressed(caps, run) => {
                *run == Some(command) || caps.is_some() && caps.as_deref() == own
            }
        }
    }
}

/// The shortcuts that the page knows, and what is looked for among them.
#[derive(Debug, Default)]
pub(super) struct Shortcuts {
    /// The commands that have one, how the system writes it, and its keys.
    known: Vec<(Command, String, Vec<Cap>)>,
    /// What stands in the field.
    pub(super) find: Input,
    /// Whether the page waits for the keys of a shortcut.
    waits: bool,
    /// What the keys in the field run when they were pressed and not typed.
    pressed: Option<Pressed>,
}

/// What the keys that were pressed run, if anything.
#[derive(Clone, Copy, Debug)]
struct Pressed(Option<Command>);

impl Shortcuts {
    /// Learns how the system writes the shortcuts.
    pub(super) fn learn(&mut self, all: impl Iterator<Item = (Command, String)>) {
        let with_caps = |(command, label): (Command, String)| {
            let caps = caps_in(&label).unwrap_or_default();
            (command, label, caps)
        };
        self.known = all.map(with_caps).collect();
    }

    fn known(&self, command: Command) -> Option<&(Command, String, Vec<Cap>)> {
        self.known.iter().find(|(own, ..)| *own == command)
    }

    /// The shortcut of `command`.
    pub(super) fn label(&self, command: Command) -> Option<&str> {
        self.known(command).map(|(_, label, _)| label.as_str())
    }

    /// Whether `query` finds `command`, of which `said` is said.
    pub(super) fn finds(&self, query: &Query, command: Command, said: &str) -> bool {
        let caps = self.known(command).map(|(.., caps)| caps.as_slice());
        query.finds(command, said, caps)
    }

    /// What is looked for.
    fn query(&self) -> Query {
        let text = self.find.text();
        match self.pressed {
            Some(Pressed(command)) => Query::Pressed(caps_in(&text), command),
            None => Query::typed(&text),
        }
    }

    pub(super) const fn waits(&self) -> bool {
        self.waits
    }

    /// Whether something else than all shortcuts shows, or is about to.
    const fn is_searching(&self) -> bool {
        self.waits || !self.find.is_empty()
    }

    /// Forgets what was looked for; returns whether there was anything.
    pub(super) fn clear(&mut self) -> bool {
        let was_searching = self.is_searching();
        (self.waits, self.pressed) = (false, None);
        self.find = Input::default();
        was_searching
    }

    /// The text of the field changed.
    pub(super) const fn typed(&mut self) {
        self.pressed = None;
    }

    /// Waits for keys, or no longer.
    pub(super) fn wait(&mut self) {
        self.clear();
        self.waits = true;
    }

    /// Looks for `keys`, which were pressed and run `command`. Shift with the keys that
    /// go to the tab used last goes the other way.
    fn press(&mut self, keys: &str, command: Option<Command>) {
        self.find.set(keys);
        let command = match command {
            Some(Command::SwitchTabBack) => Some(Command::SwitchTab),
            _ => command,
        };
        (self.waits, self.pressed) = (false, Some(Pressed(command)));
    }
}

impl Page {
    /// The field with a search that has the keys.
    pub(super) const fn search_mut(&mut self) -> Option<&mut Input> {
        match self.focus {
            Focus::Find => Some(&mut self.find),
            Focus::Row(Row::Shortcut) => Some(&mut self.shortcuts.find),
            Focus::Sections | Focus::Row(_) => None,
        }
    }

    /// Whether the shortcuts show with their own search.
    pub(super) fn shows_shortcuts(&self) -> bool {
        self.section == Section::Keys && self.find.is_empty()
    }
}

impl Workspace {
    /// Whether the page waits for the keys of a shortcut and gets the next ones.
    pub(in crate::workspace) fn waits_for_shortcut(&self) -> bool {
        let page = self.page().filter(|_| self.keys == Keys::Text);
        page.is_some_and(|page| page.shortcuts.waits()) && !self.is_covered()
    }

    /// Looks for the shortcut `keys` of `command`, if the page waits for one.
    fn take_pressed(&mut self, keys: &str, command: Option<Command>) -> bool {
        if !self.waits_for_shortcut() {
            return false;
        }
        if let Some(page) = self.page_mut() {
            page.shortcuts.press(keys, command);
            page.down = Offset::default();
        }
        true
    }

    /// Takes the keys that the page waits for, and lets it wait no longer once the user
    /// does something else, which Escape is for alone. A press on the page itself ends
    /// it once what it is on is known, because the button does so, too. `None` for an
    /// event that goes on its way, otherwise whether anything changed.
    pub(in crate::workspace) fn event_while_waiting(
        &mut self,
        event: &Event,
        viewport: &Viewport,
    ) -> Option<bool> {
        if let Event::Pressed { keys, command } = event {
            return Some(self.take_pressed(keys, *command));
        }
        if !self.page().is_some_and(|page| page.shortcuts.waits()) {
            return None;
        }
        let goes_on = match event {
            Event::Mouse {
                action: MouseAction::Press { .. },
                x,
                y,
                ..
            } => {
                let area = self.page_area_on(&self.active_island(viewport));
                area.is_some_and(|(area, _)| contains(&area, *x, *y))
            }
            Event::Mouse { .. } | Event::Scroll { .. } => true,
            _ => false,
        };
        if goes_on {
            return None;
        }
        self.stop_waiting();
        matches!(
            event,
            Event::Key {
                key: Key::Escape,
                ..
            }
        )
        .then_some(true)
    }

    /// Lets the page wait for the keys of a shortcut, which its field shows then.
    pub(super) fn wait_for_shortcut(&mut self) -> bool {
        let Some(page) = self.page_mut() else {
            return false;
        };
        page.shortcuts.wait();
        page.focus = Focus::Row(Row::Shortcut);
        page.by_keys = true;
        page.down = Offset::default();
        true
    }

    /// Lets the page wait no longer for a shortcut, whether it shows or not; returns
    /// whether it did.
    pub(in crate::workspace) fn stop_waiting(&mut self) -> bool {
        let page = self.settings_tab();
        let page = page.filter(|page| page.shortcuts.waits());
        page.is_some_and(|page| page.shortcuts.clear())
    }
}

impl Writer<'_> {
    /// The section of the shortcuts: what finds them, and the commands of each menu that
    /// it finds.
    pub(super) fn shortcuts(&mut self) {
        let language = self.around.language;
        let shortcuts = &self.page.shortcuts;
        let query = shortcuts.query();
        let mut menus = Vec::new();
        for (menu, mut commands) in title::menus(language) {
            commands.retain(|command| {
                let name = commands::name(*command, language).unwrap_or_default();
                shortcuts.finds(&query, *command, &format!("{name} {menu}"))
            });
            if !commands.is_empty() {
                menus.push((menu, commands));
            }
        }
        let count = menus.iter().map(|(_, commands)| commands.len()).sum();
        let about = self.said_of_shortcuts(count);
        let is_live = shortcuts.is_searching();
        self.title(&Section::Keys.name(language), &about, is_live);
        self.lookup();
        for (menu, commands) in menus {
            self.commands(&menu, commands.into_iter());
        }
    }

    /// The sentence below the title: how to go on, or how many commands were found.
    fn said_of_shortcuts(&self, count: usize) -> Cow<'static, str> {
        let language = self.around.language;
        let shortcuts = &self.page.shortcuts;
        let (english, german) = if shortcuts.waits() {
            (
                "Press the shortcut to look up. Esc cancels.",
                "Das gesuchte Tastenkürzel drücken. Esc bricht ab.",
            )
        } else if !shortcuts.is_searching() {
            return Section::Keys.about(language);
        } else if count > 0 {
            return found_commands(count, language).into();
        } else if shortcuts.pressed.is_some() {
            (
                "No command has this shortcut",
                "Kein Befehl hat dieses Tastenkürzel",
            )
        } else {
            ("No results", "Keine Ergebnisse")
        };
        language.pick(english, german)
    }

    /// The field that finds shortcuts, and beside it, or below it where there is little
    /// room, the button that waits for the keys of one.
    fn lookup(&mut self) {
        let (page, around) = (self.page, self.around);
        let (shortcuts, language) = (&page.shortcuts, around.language);
        let waits = shortcuts.waits();
        let control = |waits: bool| Control::Button {
            text: if waits {
                language.pick("Cancel", "Abbrechen")
            } else {
                language.pick("Press Shortcut", "Tastenkürzel drücken")
            },
            target: Target::Row(Row::Press, Part::Main),
        };
        // The field keeps its width while the button says something else.
        let sheet = &mut self.sheet;
        let widths = [true, false].map(|waits| control(waits).width(sheet));
        let width = widths[0].max(widths[1]).min(self.width);
        let (height, between) = (sheet.px(FIELD), sheet.px(BETWEEN));
        let beside = self.width - width - between;
        let is_beside = beside >= sheet.px(LEAST);
        let field = Rect {
            x: self.left,
            y: self.top + sheet.px(ABOVE),
            width: if is_beside { beside } else { self.width },
            height,
        };
        let button = if is_beside {
            Rect {
                x: field.x + beside + between,
                width,
                ..field
            }
        } else {
            Rect {
                y: field.y + height + between,
                width,
                ..field
            }
        };
        let hint = if waits {
            language.pick("Press a shortcut\u{2026}", "Tastenkürzel drücken \u{2026}")
        } else {
            language.pick(
                "Search by command or shortcut",
                "Befehl oder Tastenkürzel suchen",
            )
        };
        let own = Field {
            input: &shortcuts.find,
            has_keys: around.has_keys && page.focus == Focus::Row(Row::Shortcut),
            name: &hint,
            target: Target::Row(Row::Shortcut, Part::Itself),
        };
        draw_field(&own, sheet, field);
        sheet.stop(own.target, field);
        let control = control(waits);
        control.draw(sheet, button);
        sheet.stop(Target::Row(Row::Press, Part::Itself), button);
        let has_ring = self.has_ring(Row::Press);
        let sheet = &mut self.sheet;
        if has_ring {
            sheet.ring(button, control.corner());
        }
        if sheet.viewport.describes {
            let part = control.described(sheet, button, ("", ""));
            sheet.tell(button, || part.keyed("press").focused(has_ring));
        }
        self.top = button.y + height;
    }

    /// A card with `commands` and their keys below `heading`.
    pub(super) fn commands(&mut self, heading: &str, commands: impl Iterator<Item = Command>) {
        let language = self.around.language;
        let mut card = self.card(heading);
        for command in commands {
            let height = self.sheet.px(COMMAND);
            let area = self.sheet.next_row(&mut card, height);
            if !self.sheet.shows(area.y, area.height) {
                continue;
            }
            let text = commands::name(command, language).unwrap_or_default();
            let keys: Control<'_, Target> = match self.page.shortcuts.label(command) {
                Some(shortcut) => Control::Keys(shortcut),
                None => Control::Note(language.pick("none", "keine")),
            };
            let side = self.sheet.px(16.0);
            let (width, height) = (keys.width(&self.sheet), keys.height(&self.sheet));
            let own = Rect {
                x: area.x + area.width - side - width,
                y: area.y + ((area.height - height) / 2.0).round(),
                width,
                height,
            };
            let name = Rect {
                width: (own.x - side - area.x).max(0.0),
                ..area
            };
            let (x, color) = (area.x + side, self.sheet.palette.name);
            self.sheet.write(&text, Style::PLAIN, x, name, color);
            let shortcut = match &keys {
                Control::Keys(own) => (*own).to_owned(),
                Control::Note(own) => own.clone().into_owned(),
                _ => String::new(),
            };
            self.sheet.tell(area, || {
                let own = access::Part::new(Role::Label, text.as_ref(), area);
                own.keyed(&text).valued(shortcut)
            });
            keys.draw(&mut self.sheet, own);
        }
        self.top = self.sheet.end(&card);
    }
}

/// How many commands were found.
pub(super) fn found_commands(count: usize, language: Language) -> String {
    counted(
        count,
        ["command", "Befehl"],
        ["commands", "Befehle"],
        language,
    )
}

#[cfg(test)]
mod tests {
    use super::{Cap, Query, Shortcuts, caps_in};
    use crate::ui::Command;

    #[test]
    fn a_shortcut_is_read_however_it_is_written() {
        use Cap::{Alt, Control, Function, Shift, Sign};
        let command = Cap::Command;
        for (text, caps) in [
            // As the systems write them.
            ("Ctrl+Shift+F", vec![Control, Shift, Sign('f')]),
            ("Strg+Umschalt+F", vec![Control, Shift, Sign('f')]),
            ("\u{21E7}\u{2318}F", vec![Shift, command, Sign('f')]),
            ("\u{2325}F12", vec![Alt, Function(12)]),
            ("\u{2303}Space", vec![Control, Sign(' ')]),
            ("Strg+Leertaste", vec![Control, Sign(' ')]),
            ("\u{2318}\u{232B}", vec![command, Sign('\u{232B}')]),
            ("Alt+Einfg", vec![Alt, Sign('\u{2380}')]),
            ("Shift, Shift", vec![Shift, Shift]),
            ("\u{21E7}, \u{21E7}", vec![Shift, Shift]),
            (
                "\u{2325}, \u{2325}\u{2191}",
                vec![Alt, Alt, Sign('\u{2191}')],
            ),
            (
                "Ctrl, Ctrl+\u{2191}",
                vec![Control, Control, Sign('\u{2191}')],
            ),
            // The signs that join keys can be keys themselves.
            ("Ctrl++", vec![Control, Sign('+')]),
            ("Ctrl+-", vec![Control, Sign('-')]),
            ("\u{2318}-", vec![command, Sign('-')]),
            ("\u{2318}+", vec![command, Sign('+')]),
            ("\u{2318},", vec![command, Sign(',')]),
            ("\u{2303}\u{21E7},", vec![Control, Shift, Sign(',')]),
            // As people write them.
            ("cmd shift f", vec![Shift, command, Sign('f')]),
            ("Command-Shift-F", vec![Shift, command, Sign('f')]),
            ("\u{2318}+S", vec![command, Sign('s')]),
            ("  wahl  f12 ", vec![Alt, Function(12)]),
            ("ctrl + s", vec![Control, Sign('s')]),
            ("\u{2318} + S", vec![command, Sign('s')]),
            ("cmd ,", vec![command, Sign(',')]),
            // Halfway there.
            ("ctrl+", vec![Control]),
            ("ctrl +", vec![Control]),
            ("ctrl-shift-", vec![Control, Shift]),
        ] {
            let mut caps = caps;
            caps.sort_unstable();
            assert_eq!(caps_in(text), Some(caps), "{text}");
        }
        for text in ["save", "cmd save", "f99", "ctrl+page"] {
            assert_eq!(caps_in(text), None, "{text}");
        }
    }

    /// Some commands with their keys on a Mac.
    fn mac() -> Shortcuts {
        let mut shortcuts = Shortcuts::default();
        let all = [
            (Command::Save, "\u{2318}S"),
            (Command::Paste, "\u{2318}V"),
            (Command::Find, "\u{2318}F"),
            (Command::FindInFolder, "\u{21E7}\u{2318}F"),
            (Command::StepInto, "F7"),
            (Command::NextDifference, "F7"),
            (Command::PreviousDifference, "\u{21E7}F7"),
            (Command::DeleteLine, "\u{2318}\u{232B}"),
            (Command::SwitchTab, "\u{2303}\u{21E5}"),
            (Command::SearchEverywhere, "\u{21E7}, \u{21E7}"),
        ];
        shortcuts.learn(all.into_iter().map(|(own, label)| (own, label.to_owned())));
        shortcuts
    }

    /// The commands that `query` finds among all of them and one without keys.
    fn found(query: &Query) -> Vec<Command> {
        let shortcuts = mac();
        let known = shortcuts.known.iter().map(|(command, ..)| *command);
        let all = known.chain([Command::SaveAs]);
        all.filter(|command| {
            let name = crate::commands::name(*command, crate::ui::Language::English);
            shortcuts.finds(query, *command, &name.expect("a name"))
        })
        .collect()
    }

    #[test]
    fn words_find_commands_and_keys_find_shortcuts() {
        use Command::{
            DeleteLine, Find, FindInFolder, NextDifference, Paste, PreviousDifference, Save,
            SaveAs, SearchEverywhere, StepInto, SwitchTab,
        };
        for (typed, commands) in [
            ("save", vec![Save, SaveAs]),
            ("SAVE AS", vec![SaveAs]),
            // A whole shortcut is that one alone.
            ("cmd f", vec![Find]),
            ("\u{2318}F", vec![Find]),
            ("Befehl+F", vec![Find]),
            ("f shift cmd", vec![FindInFolder]),
            // A key finds all that have it, and so do modifiers.
            ("f7", vec![StepInto, NextDifference, PreviousDifference]),
            ("shift f7", vec![PreviousDifference]),
            (
                "umschalt",
                vec![FindInFolder, PreviousDifference, SearchEverywhere],
            ),
            ("umschalt befehl", vec![FindInFolder]),
            ("shift shift", vec![SearchEverywhere]),
            // Words and keys together.
            ("find cmd+shift", vec![FindInFolder]),
            ("difference f7", vec![NextDifference, PreviousDifference]),
            // What is a key and a word finds both.
            ("tab", vec![SwitchTab]),
            ("delete", vec![DeleteLine]),
            ("cmd delete", vec![DeleteLine]),
            ("cmd entf", vec![DeleteLine]),
            // No letter of a shortcut counts as a word.
            ("cmd e", vec![]),
            ("zzz", vec![]),
        ] {
            assert_eq!(found(&Query::typed(typed)), commands, "{typed}");
        }
        assert_eq!(found(&Query::typed(" ")).len(), 11);
        assert!(found(&Query::typed("v")).contains(&Paste));
    }

    #[test]
    fn pressed_keys_find_what_they_run() {
        let pressed = |keys: &str, command| found(&Query::Pressed(caps_in(keys), command));
        assert_eq!(pressed("\u{2318}F", Some(Command::Find)), [Command::Find]);
        // Two commands can share keys, of which one runs at a time.
        assert_eq!(
            pressed("F7", Some(Command::StepInto)),
            [Command::StepInto, Command::NextDifference]
        );
        // A second key of a command stands nowhere.
        assert_eq!(pressed("\u{2318}-", Some(Command::Save)), [Command::Save]);
        // A letter alone is no word here.
        assert_eq!(pressed("S", None), []);
        assert_eq!(pressed("Page Up", None), []);
    }
}
