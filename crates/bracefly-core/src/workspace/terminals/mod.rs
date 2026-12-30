//! The terminals of a window: an island below the text, in the place of the
//! panel of the folder search, with a tab for each shell that runs. They stay
//! when the island is hidden and end with their tab or with the window.
//!
//! While a terminal has the keys, they are for the program in it, also those of
//! most shortcuts: only what no program can tell apart, and what shows and
//! hides the parts of the window, stays with the editor. The mouse selects, as
//! long as no program asks for it, and a selection is copied by the key that
//! would stop the program otherwise. How it all looks is in [`draw`].

mod draw;
mod output;
mod pointer;
#[cfg(test)]
mod tests;

pub(super) use draw::shown;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::bars::List;
use super::closing::Goes;
use super::fields::contains;
use super::{Keys, Workspace};
use crate::frame::{Rect, Viewport};
use crate::programs::command;
use crate::scroll::Extent;
use crate::terminal::screen::{Place, Screen, Tones};
use crate::terminal::{self, Launch, Shell, Size, Terminal};
use crate::theme::schemes::{self, Scheme};
use crate::ui::{
    Binding, Command, Event, Key, Language, MenuEntry, Modifiers, MouseAction, Platform,
};
use crate::workspace::lower::Lower;

/// A shell that ends sooner than this after its start has told why, so its
/// terminal stays.
const SOON: Duration = Duration::from_secs(2);
/// How long a selection that is held beyond an edge takes for each line.
const PACE: Duration = Duration::from_millis(40);

/// How much one press of the mouse selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unit {
    #[default]
    Character,
    Word,
    Line,
}

/// What is selected in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    /// What the press selected, which stays selected during a drag.
    first: (Place, Place),
    /// All of it, from its start to its end.
    all: (Place, Place),
    unit: Unit,
}

impl Selection {
    fn is_empty(&self) -> bool {
        self.all.0 == self.all.1
    }
}

/// What the main button holds in a terminal.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// A selection, with the last place of the pointer and, while that is
    /// beyond an edge, when the lines go on.
    Selection((f32, f32), Option<Instant>),
    /// Nothing of the editor's: the program knows of the button, and which cell
    /// it was told last.
    Program((usize, usize)),
}

/// A terminal with what shows of it.
#[derive(Debug)]
struct Tab {
    number: u64,
    /// The name of its shell, with a number for the second one of a kind.
    name: String,
    terminal: Terminal,
    begun: Instant,
    /// The first line that shows while it is scrolled back.
    first: Option<u64>,
    /// The part of a line or a notch that the wheel turned beyond the last one.
    rest: f32,
    selection: Option<Selection>,
    /// Whether it says that its shell has ended.
    has_said_the_end: bool,
    /// What has its shell empty the screen; nothing for a program.
    clearing: &'static [u8],
    /// Whether its shell knows of the marks around a pasted text.
    knows_marks: bool,
}

/// The terminals of a window.
#[derive(Debug, Default)]
pub(super) struct Terminals {
    tabs: Vec<Tab>,
    active: usize,
    /// That of the program which runs or is debugged. It stands in the panel
    /// for that and not in the row of tabs.
    output: Option<Tab>,
    /// Whether that one shows, and not one of the tabs.
    shows_output: bool,
    /// The shells of the user, once they were asked for.
    shells: Option<Vec<Shell>>,
    held: Option<Held>,
    /// The terminal whose program thinks that it has the keys.
    focused: Option<u64>,
}

/// A button in the head of the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    /// One more terminal.
    Add,
    /// The list of the shells.
    More,
    /// Hides them all.
    Hide,
}

/// What lies at a point of the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Tab(usize),
    /// The cross of a tab.
    Close(usize),
    Button(Button),
    /// The lines of the terminal.
    Text,
    /// Nothing that answers.
    Empty,
}

/// The colours that a program can ask for.
fn tones(scheme: &Scheme) -> Tones {
    let tone = |color: crate::frame::Color| [color.r, color.g, color.b];
    Tones {
        front: tone(scheme.text),
        back: tone(scheme.ground),
        cursor: tone(scheme.cursor),
        named: scheme.numbered.map(tone),
    }
}

impl Tab {
    /// One that begins now.
    fn new(number: u64, name: String, terminal: Terminal, clearing: &'static [u8]) -> Self {
        Self {
            number,
            name,
            terminal,
            begun: Instant::now(),
            first: None,
            rest: 0.0,
            selection: None,
            has_said_the_end: false,
            clearing,
            knows_marks: true,
        }
    }

    /// Scrolls by `lines`, down with a positive number, in a terminal that
    /// shows `rows` of them; returns whether it moved.
    fn scroll(&mut self, lines: i64, rows: usize) -> bool {
        let (all, top) = {
            let emulator = self.terminal.look();
            (emulator.screen.lines(), emulator.screen.top())
        };
        let last = all.end.saturating_sub(rows as u64).max(all.start).min(top);
        let first = self.first.unwrap_or(last);
        let wanted = first.saturating_add_signed(lines).clamp(all.start, last);
        self.first = (wanted < last).then_some(wanted);
        wanted != first
    }

    /// The number of the first line that shows.
    fn first(&self, screen: &Screen) -> u64 {
        let first = self.first.unwrap_or_else(|| screen.top());
        first.clamp(screen.lines().start, screen.top())
    }

    /// Sends what the user typed: the lines come into sight for it, and nothing
    /// stays selected. Returns whether that shows. What the program makes of it
    /// comes a moment later as news, and a frame before that would only hold up
    /// the one with it.
    fn send(&mut self, bytes: Vec<u8>) -> bool {
        self.terminal.send(bytes);
        let was_scrolled = self.first.take().is_some();
        let selection = self.selection.take();
        was_scrolled || selection.is_some_and(|selection| !selection.is_empty())
    }

    /// Says below what the shell or the program wrote that it has ended, once.
    fn say_the_end(&mut self, end: &str) {
        if !std::mem::replace(&mut self.has_said_the_end, true) {
            let text = format!("\r\n\x1B[0;2m{end}\x1B[0m\x1B[?25l");
            self.terminal.look().feed(text.as_bytes());
        }
    }

    /// Gives the terminal another size. One that is scrolled back stays as far
    /// from its end where its lines get other numbers. Nothing stays selected
    /// then, because the old numbers mean no line any more.
    fn resize(&mut self, size: Size) {
        let back = self.first.map(|first| {
            let top = self.terminal.look().screen.top();
            top.saturating_sub(first)
        });
        if !self.terminal.resize(size) {
            return;
        }
        self.first = back.and_then(|back| {
            let emulator = self.terminal.look();
            let top = emulator.screen.top();
            let first = top.saturating_sub(back).max(emulator.screen.lines().start);
            (first < top).then_some(first)
        });
    }

    /// The selection on `screen`, also an empty one, which the next press with
    /// Shift goes on from. There is none any more once its lines are gone,
    /// because there are too many or somebody had them forgotten.
    fn selection_on(&self, screen: &Screen) -> Option<Selection> {
        let start = screen.lines().start;
        self.selection
            .filter(|selection| selection.all.0.line >= start)
    }

    /// What is selected.
    fn selected(&self) -> Option<Selection> {
        let selection = self.selection_on(&self.terminal.look().screen)?;
        (!selection.is_empty()).then_some(selection)
    }
}

impl Terminals {
    /// Ends every terminal, because the window closed.
    pub(super) fn end(&mut self) {
        *self = Self::default();
    }

    /// They are hidden, and their programs go on.
    pub(super) fn let_go(&mut self) {
        self.held = None;
    }

    /// Whether there is one.
    pub(super) const fn has_any(&self) -> bool {
        !self.tabs.is_empty()
    }

    fn active(&self) -> Option<&Tab> {
        if self.shows_output {
            self.output.as_ref()
        } else {
            self.tabs.get(self.active)
        }
    }

    fn active_mut(&mut self) -> Option<&mut Tab> {
        if self.shows_output {
            self.output.as_mut()
        } else {
            self.tabs.get_mut(self.active)
        }
    }

    /// The one with this number.
    fn numbered(&self, number: u64) -> Option<&Tab> {
        let mut all = self.tabs.iter().chain(&self.output);
        all.find(|tab| tab.number == number)
    }

    /// A name for one more terminal with the shell `name`.
    fn name_for(&self, name: &str) -> String {
        let is_free = |wanted: &String| self.tabs.iter().all(|tab| tab.name != *wanted);
        let numbered = (2..).map(|number| format!("{name} {number}"));
        let mut names = std::iter::once(name.to_owned()).chain(numbered);
        names.find(is_free).unwrap_or_default()
    }

    /// The names of the programs that run in the shells at the moment.
    fn running(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let output = self.output.iter().filter(|tab| !tab.terminal.has_ended());
        let output = output.map(|tab| tab.name.clone());
        let shells = self.tabs.iter().filter_map(|tab| tab.terminal.runs());
        for name in output.chain(shells) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

impl Workspace {
    /// Hands `event` to the terminals: their commands and their news always,
    /// the mouse over their island, and the keys while they have them; `None`
    /// when the event goes on as usual, otherwise whether anything changed.
    pub(super) fn terminal_event(
        &mut self,
        event: &Event,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        if let Event::Command(command) = event
            && let Some(changed) = self.terminal_command(*command, viewport, platform)
        {
            return Some(changed);
        }
        if self.has_terminal_keys() {
            match event {
                Event::Key { key, modifiers } => {
                    return self.terminal_key(*key, *modifiers, platform);
                }
                Event::Text(text) => {
                    let tab = self.terminals.active_mut()?;
                    return Some(tab.send(text.clone().into_bytes()));
                }
                _ => {}
            }
        }
        let places = self.terminal_places(viewport)?;
        match event {
            Event::Mouse {
                action,
                x,
                y,
                modifiers,
            } => {
                let at = (*x, *y);
                if let MouseAction::Press { clicks } = action {
                    self.terminals.held = None;
                    if !contains(&places.area, *x, *y) {
                        return None;
                    }
                    return Some(self.press_in_island(*clicks, at, *modifiers, viewport, platform));
                }
                let held = self.terminals.held?;
                Some(self.drag_in_terminal(held, at, *modifiers, &places))
            }
            Event::MiddlePress { x, y } if contains(&places.area, *x, *y) => {
                match places.target((*x, *y)) {
                    Target::Tab(index) | Target::Close(index) => {
                        Some(self.close_terminal(index, platform))
                    }
                    _ => Some(false),
                }
            }
            Event::Scroll { wheel, x, y } if contains(&places.area, *x, *y) => {
                Some(self.scroll_terminal(wheel, (*x, *y), &places))
            }
            _ => None,
        }
    }

    /// The terminal `number` has something new to show, or its shell has ended:
    /// then its tab closes, unless the shell ended so soon that what it said is
    /// worth reading. Returns whether the window changed.
    pub(super) fn terminal_told(&mut self, number: u64, viewport: &Viewport) -> bool {
        if self
            .terminals
            .output
            .as_ref()
            .is_some_and(|tab| tab.number == number)
        {
            // What its end means is up to whoever started it.
            return self.shows_output();
        }
        let mut tabs = self.terminals.tabs.iter();
        let Some(index) = tabs.position(|tab| tab.number == number) else {
            return false;
        };
        let language = self.language;
        let tab = &mut self.terminals.tabs[index];
        if tab.terminal.has_ended() {
            if tab.begun.elapsed() >= SOON {
                self.drop_terminal(index);
                return true;
            }
            tab.say_the_end(&language.pick(
                "Process finished. Press Enter to close.",
                "Prozess beendet. Mit Enter schließen.",
            ));
        }
        let is_active = index == self.terminals.active && !self.terminals.shows_output;
        is_active && self.terminal_places(viewport).is_some()
    }

    /// A command of the terminals, or one that means something of their own
    /// while they have the keys.
    fn terminal_command(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        match command {
            Command::ToggleTerminal => {
                return Some(self.toggle_terminal(viewport, platform));
            }
            Command::NewTerminal => {
                return Some(self.start_terminal(None, None, viewport, platform));
            }
            Command::StartShell(index) => {
                return Some(self.start_terminal(Some(index.into()), None, viewport, platform));
            }
            Command::OpenInTerminal => {
                let folder = self.folder_of_the_keys();
                let may = { folder.as_ref() }.is_none_or(|own| self.may_follow(own, platform));
                return Some(may && self.start_terminal(None, folder, viewport, platform));
            }
            Command::CloseTerminal => {
                let active = self.terminals.active;
                let has_any = self.terminals.has_any();
                return Some(has_any && self.close_terminal(active, platform));
            }
            Command::ClearTerminal => return Some(self.clear_terminal()),
            Command::NextTerminal | Command::PreviousTerminal => {
                let count = self.terminals.tabs.len();
                let steps = if command == Command::NextTerminal {
                    1
                } else {
                    count.saturating_sub(1)
                };
                let next = (self.terminals.active + steps).checked_rem(count);
                return Some(next.is_some_and(|next| self.show_terminal(next)));
            }
            _ => {}
        }
        if !self.has_terminal_keys() || self.terminals.active().is_none() {
            return None;
        }
        match command {
            Command::Copy => Some(self.copy_from_terminal(platform)),
            Command::Paste => Some(self.paste_into_terminal(platform)),
            Command::SelectAll => {
                let tab = self.terminals.active_mut()?;
                let all = {
                    let lines = tab.terminal.look().screen.lines();
                    let place = |line: u64, column: usize| Place { line, column };
                    (place(lines.start, 0), place(lines.end - 1, usize::MAX))
                };
                tab.selection = Some(Selection {
                    first: all,
                    all,
                    unit: Unit::Line,
                });
                Some(true)
            }
            // The shells know this one by Control+U.
            Command::Binding(Binding::DeleteToLineStart) => {
                Some(self.terminals.active_mut()?.send(vec![0x15]))
            }
            // Home, End and the Page keys of macOS, which only scroll there.
            other if other.list_key().is_some() => self.scroll_by_key(other.list_key()?),
            _ => None,
        }
    }

    /// What the shortcut of `command` means while a terminal has the keys:
    /// those of the tabs are for the terminals, and `None` is one that goes to
    /// the program in it. That gets every key that `is_known` to programs but
    /// those that it could not tell from others and those of the parts of the
    /// window.
    pub(super) fn shortcut_in_terminal(&self, command: Command, is_known: bool) -> Option<Command> {
        let is_output = self.terminals.shows_output;
        let has_several = self.terminals.tabs.len() > 1 && !is_output;
        match command {
            Command::CloseTab if is_output => Some(Command::ToggleDebugger),
            Command::CloseTab => Some(Command::CloseTerminal),
            Command::ReopenClosedTab => Some(Command::NewTerminal),
            Command::SwitchTab if has_several => Some(Command::NextTerminal),
            Command::SwitchTabBack if has_several => Some(Command::PreviousTerminal),
            Command::NextTab if has_several && !is_known => Some(Command::NextTerminal),
            Command::PreviousTab if has_several && !is_known => Some(Command::PreviousTerminal),
            // On macOS this key takes back the line up to the cursor.
            Command::DeleteLine if !is_known => Some(Command::Binding(Binding::DeleteToLineStart)),
            Command::Copy if is_known && !self.has_terminal_selection() => None,
            Command::Copy
            | Command::Paste
            | Command::ToggleTerminal
            | Command::ToggleFileTree
            | Command::CommandPalette
            | Command::QuickOpen
            | Command::SearchEverywhere
            | Command::FindInFolder
            | Command::ReplaceInFolder
            | Command::Settings
            | Command::SwitchTab
            | Command::SwitchTabBack
            | Command::Back
            | Command::Forward
            | Command::LargerFont
            | Command::SmallerFont
            | Command::ToggleDebugger
            | Command::Run
            | Command::Debug
            | Command::Stop => Some(command),
            // While the program stands it reads no keys.
            Command::Resume | Command::StepOver | Command::StepInto | Command::StepOut
                if self.is_standing() =>
            {
                Some(command)
            }
            _ => (!is_known).then_some(command),
        }
    }

    /// Whether a terminal shows below the text: one of the tabs, or that of the
    /// program that runs.
    pub(super) fn shows_terminal(&self) -> bool {
        self.shows(Lower::Terminals) || self.shows_output()
    }

    /// The colours of the terminals: those of the scheme that the settings name, or
    /// those of the editor.
    pub(super) fn scheme(&self, viewport: &Viewport) -> Scheme {
        let editor = self.editor.borrow();
        let name = editor.settings.in_force().terminal_colors();
        schemes::scheme_or(name, viewport.palette())
    }

    /// Whether it has the keys.
    pub(super) fn has_terminal_keys(&self) -> bool {
        self.keys == Keys::Lower && self.shows_terminal()
    }

    /// Whether it has them and nothing lies over it that takes them.
    pub(super) fn is_in_terminal(&self) -> bool {
        self.has_terminal_keys() && !self.is_covered()
    }

    /// Gives the active terminal the keys.
    fn enter_terminal(&mut self) -> bool {
        if self.terminals.shows_output {
            self.terminals.held = None;
            self.enter_lower();
            return true;
        }
        self.show_terminal(self.terminals.active)
    }

    /// The shells of the user, which are asked for once.
    pub(super) fn shells(&mut self, platform: &dyn Platform) -> &[Shell] {
        let shells = &mut self.terminals.shells;
        shells.get_or_insert_with(|| platform.shells())
    }

    /// The folder that Open in Terminal is for: the one that is chosen in the
    /// tree or that of the chosen or the active file.
    pub(super) fn folder_of_the_keys(&self) -> Option<PathBuf> {
        let chosen = self.tree.as_ref().filter(|_| self.keys == Keys::Tree);
        if let Some(row) = chosen.and_then(|tree| tree.rows.get(tree.chosen)) {
            return if row.folder {
                Some(row.path.clone())
            } else {
                row.path.parent().map(PathBuf::from)
            };
        }
        self.active_path()?.parent().map(PathBuf::from)
    }

    /// The names of these shells, for the page of the settings, which asked for
    /// them.
    pub(super) fn shell_names(&self) -> Vec<String> {
        let shells = self.terminals.shells.iter().flatten();
        shells.map(|shell| shell.name.clone()).collect()
    }

    /// The name of the first one, which counts where the settings name none.
    pub(super) fn first_shell(&self) -> &str {
        let mut shells = self.terminals.shells.iter().flatten();
        shells.next().map_or("", |shell| &shell.name)
    }

    /// Whether a new terminal gets the shell `name`.
    pub(super) fn is_shell_set(&self, name: &str) -> bool {
        let settings = self.settings();
        let set = Some(settings.shell()).filter(|set| !set.is_empty());
        set.unwrap_or(self.first_shell()).eq_ignore_ascii_case(name)
    }

    /// The shell that a new terminal gets: the one that the settings name, by
    /// its name in the list or by the path of its program, or else the first.
    fn usual_shell(&mut self, platform: &dyn Platform) -> Option<Shell> {
        let settings = self.settings();
        let wanted = settings.shell();
        let shells = self.shells(platform);
        let mut named = shells.iter();
        if let Some(shell) = named.find(|shell| shell.name.eq_ignore_ascii_case(wanted)) {
            return Some(shell.clone());
        }
        let program = PathBuf::from(wanted);
        if let Some(name) = program.file_stem().filter(|_| program.is_absolute()) {
            return Some(Shell {
                name: name.to_string_lossy().into_owned(),
                arguments: Vec::new(),
                program,
            });
        }
        shells.first().cloned()
    }

    /// Starts a shell in a terminal of its own and gives it the keys: number
    /// `shell` in the list or the usual one, in `folder` or in that of the
    /// window. Returns whether it runs.
    fn start_terminal(
        &mut self,
        shell: Option<usize>,
        folder: Option<PathBuf>,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let shell = match shell {
            Some(number) => self.shells(platform).get(number).cloned(),
            None => self.usual_shell(platform),
        };
        let Some(shell) = shell else {
            return false;
        };
        let folder = folder.or_else(|| self.usual_folder());
        let folder = folder.filter(|folder| folder.is_dir());
        let size = self.size_for_terminals(viewport);
        let launch = Launch {
            program: &shell.program,
            arguments: &shell.arguments,
            is_shell: true,
            folder: folder.as_deref(),
            variables: &variables(),
            size: Some(size),
        };
        let number = self.editor.borrow_mut().next_id();
        let sender = platform.sender();
        let tell = move || sender(Event::Terminal(number));
        let started = platform.start(&launch).and_then(|running| {
            let tones = tones(&self.scheme(viewport));
            Ok(Terminal::new(running, size, tones, tell)?)
        });
        let most = self.settings().terminal_scrollback();
        let terminal = match started {
            Ok(terminal) => {
                terminal.look().screen.keep(most);
                terminal
            }
            Err(error) => {
                let language = self.language;
                let english = format!("{} could not be started:", shell.name);
                let german = format!("{} konnte nicht gestartet werden:", shell.name);
                let failed = language.pick(&english, &german);
                platform.show_error(&error.after(&failed, language));
                return false;
            }
        };
        let name = self.terminals.name_for(&shell.name);
        self.terminals.tabs.push(Tab {
            knows_marks: knows_marks(&shell.program),
            ..Tab::new(number, name, terminal, clearing(&shell))
        });
        self.show_terminal(self.terminals.tabs.len() - 1)
    }

    /// The folder in which programs begin where nobody names another one: that
    /// of the window or of the active file.
    pub(super) fn usual_folder(&self) -> Option<PathBuf> {
        let root = self.tree.as_ref().map(|tree| tree.root.clone());
        root.or_else(|| self.active_path()?.parent().map(PathBuf::from))
    }

    /// Starts the usual shell in `folder` and types `words` there, as it takes
    /// them, without running them. Returns whether it runs.
    pub(super) fn type_in_terminal(
        &mut self,
        words: &[String],
        folder: PathBuf,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        let shell = self.usual_shell(platform);
        let name = shell.as_ref().and_then(|shell| shell.program.file_stem());
        let name = name.unwrap_or_default().to_string_lossy().into_owned();
        let mut words = words.to_vec();
        // The command prompt looks for a program in the folder first, where another one
        // of this name can lie.
        if name.eq_ignore_ascii_case("cmd")
            && let Some(first) = words.first_mut()
            && let Some(program) = (platform.environment())().find(first)
        {
            *first = program.to_string_lossy().into_owned();
        }
        let has_begun = self.start_terminal(None, Some(folder), viewport, platform);
        if let Some(tab) = self.terminals.active_mut().filter(|_| has_begun) {
            tab.send(command::typed(&words, &name).into_bytes());
        }
        has_begun
    }

    /// Shows terminal `index` and gives it the keys. The files are saved, as
    /// when the window loses the focus: what one runs next works with them.
    fn show_terminal(&mut self, index: usize) -> bool {
        self.terminals.active = index;
        self.terminals.held = None;
        self.show_lower(Lower::Terminals);
        self.enter_lower();
        for index in 0..self.tabs.len() {
            self.save_soon(index);
        }
        true
    }

    /// Shows the terminals and gives them the keys, with a first one where
    /// there is none, or hides them when they have the keys already.
    fn toggle_terminal(&mut self, viewport: &Viewport, platform: &mut dyn Platform) -> bool {
        if self.is_in(Lower::Terminals) {
            return self.hide_lower();
        }
        if self.terminals.has_any() {
            return self.show_terminal(self.terminals.active);
        }
        self.start_terminal(None, None, viewport, platform)
    }

    /// Shows the terminals or hides them, whoever has the keys, for the button
    /// at the side.
    pub(super) fn press_terminal_button(
        &mut self,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        if self.shows(Lower::Terminals) {
            self.hide_lower()
        } else {
            self.toggle_terminal(viewport, platform)
        }
    }

    /// Closes terminal `index`, after a question when a program runs in its
    /// shell; returns whether it did.
    fn close_terminal(&mut self, index: usize, platform: &mut dyn Platform) -> bool {
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        if let Some(program) = tab.terminal.runs() {
            let language = self.language;
            let (program, name) = (named(&program, language), language.quoted(&tab.name));
            let english = format!(
                "Close the terminal {name}?\n\
                 \n\
                 {program} is still running in it."
            );
            let german = format!(
                "Terminal {name} schließen?\n\
                 \n\
                 Darin wird noch {program} ausgeführt."
            );
            let question = language.pick(&english, &german);
            let action = language.pick("Close", "Schließen");
            let cancel = language.pick("Cancel", "Abbrechen");
            if !platform.confirm(&question, &action, &cancel) {
                return false;
            }
        }
        self.drop_terminal(index);
        true
    }

    /// Takes terminal `index` away. After the last one the text has the keys.
    fn drop_terminal(&mut self, index: usize) {
        let terminals = &mut self.terminals;
        terminals.tabs.remove(index);
        terminals.held = None;
        if index < terminals.active || terminals.active == terminals.tabs.len() {
            terminals.active = terminals.active.saturating_sub(1);
        }
        if !terminals.has_any() && self.shows(Lower::Terminals) {
            self.hide_lower();
        }
    }

    /// Asks before the window or its folder closes over programs that run in the
    /// terminals; returns whether it may.
    pub(super) fn may_end_terminals(&self, goes: Goes, platform: &mut dyn Platform) -> bool {
        let running = self.terminals.running();
        if running.is_empty() {
            return true;
        }
        let language = self.language;
        let names: Vec<String> = running.iter().map(|name| named(name, language)).collect();
        let (what, names) = (goes.name(language), names.join(", "));
        let english = format!(
            "Close the {what}?\n\
             \n\
             Still running in the terminal: {names}."
        );
        let german = format!(
            "{what} schließen?\n\
             \n\
             Im Terminal wird noch ausgeführt: {names}."
        );
        let question = language.pick(&english, &german);
        let action = language.pick("Close", "Schließen");
        let cancel = language.pick("Cancel", "Abbrechen");
        platform.confirm(&question, &action, &cancel)
    }

    /// Forgets the lines above the screen, and asks the shell for an empty one
    /// when it waits for a command.
    fn clear_terminal(&mut self) -> bool {
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let is_second = {
            let mut emulator = tab.terminal.look();
            emulator.screen.forget_past();
            emulator.screen.is_second()
        };
        if !is_second && tab.terminal.runs().is_none() {
            tab.send(tab.clearing.to_vec());
        }
        tab.first = None;
        true
    }

    fn copy_from_terminal(&mut self, platform: &mut dyn Platform) -> bool {
        let is_there = self.copy_selected(platform);
        if let Some(tab) = self.terminals.active_mut().filter(|_| is_there) {
            // The same key stops the program the next time.
            tab.selection = None;
        }
        is_there
    }

    /// Puts what is selected in the terminal on the clipboard; returns whether it is
    /// there.
    fn copy_selected(&mut self, platform: &mut dyn Platform) -> bool {
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let Some(Selection { all, .. }) = tab.selected() else {
            return false;
        };
        let text = tab.terminal.look().screen.text(all.0, all.1);
        platform.set_clipboard_text(&text)
    }

    /// Has every terminal keep as many lines above its screen as the settings
    /// say.
    pub(super) fn keep_lines(&self) {
        let most = self.settings().terminal_scrollback();
        let tabs = self.terminals.tabs.iter().chain(&self.terminals.output);
        for tab in tabs {
            tab.terminal.look().screen.keep(most);
        }
    }

    /// Pastes the text of the clipboard. Where the shell would run each line of
    /// it at once, the user is asked.
    fn paste_into_terminal(&mut self, platform: &mut dyn Platform) -> bool {
        let language = self.language;
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let Some(text) = platform.clipboard_text().filter(|text| !text.is_empty()) else {
            return false;
        };
        let mut modes = *tab.terminal.look().screen.modes();
        // Whatever a program or a file writes can switch the marks on. A shell that does not
        // know them would run each line all the same.
        modes.marks_pasted &= tab.knows_marks || tab.terminal.runs().is_some();
        // Every end of a line runs what stands before it, whichever of the signs it is.
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        if !modes.marks_pasted {
            // The user runs the last line.
            text.truncate(text.trim_end().len());
        }
        let lines = text.trim_end().lines().count();
        if !modes.marks_pasted && text.contains('\n') {
            let english = format!(
                "Paste {lines} lines into the terminal?\n\
                 \n\
                 The shell may execute them immediately."
            );
            let german = format!(
                "{lines} Zeilen ins Terminal einfügen?\n\
                 \n\
                 Die Shell führt sie möglicherweise sofort aus."
            );
            let question = language.pick(&english, &german);
            let action = language.pick("Paste", "Einfügen");
            let cancel = language.pick("Cancel", "Abbrechen");
            if !platform.confirm_with_care(&question, &action, &cancel) {
                return false;
            }
        }
        tab.send(terminal::pasted(&text, &modes))
    }

    /// A key while a terminal has the keys.
    fn terminal_key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        platform: &mut dyn Platform,
    ) -> Option<bool> {
        let Modifiers {
            shift,
            control,
            alt,
        } = modifiers;
        match (key, control, shift, alt) {
            (Key::Insert, false, true, false) => return Some(self.paste_into_terminal(platform)),
            (Key::Insert, true, false, false) => return Some(self.copy_from_terminal(platform)),
            (Key::PageUp | Key::PageDown, false, true, false)
            | (Key::Home | Key::End, true, true, false) => {
                if let Some(changed) = self.scroll_by_key(key) {
                    return Some(changed);
                }
            }
            // ⌘ ↑ and ⌘ ↓ lead to the ends, which the system says like this.
            (Key::Home | Key::End, true, false, false) if platform.has_keys_of_macos() => {
                return Some(self.scroll_by_key(key).unwrap_or(false));
            }
            _ => {}
        }
        let has_ended = self.terminals.active()?.terminal.has_ended();
        if has_ended {
            // Nobody is there to get a key: the usual one ends what is left.
            if !matches!(key, Key::Enter | Key::Escape) {
                return Some(false);
            }
            if self.terminals.shows_output {
                return Some(self.hide_lower());
            }
            self.drop_terminal(self.terminals.active);
            return Some(true);
        }
        let tab = self.terminals.active_mut()?;
        let modes = *tab.terminal.look().screen.modes();
        // The shells of macOS know the words by the older keys only.
        let word = match key {
            Key::Left if alt && !shift && !control => Some(b'b'),
            Key::Right if alt && !shift && !control => Some(b'f'),
            _ => None,
        };
        let bytes = match word.filter(|_| platform.has_keys_of_macos()) {
            Some(letter) => vec![0x1B, letter],
            None => terminal::key(key, modifiers, &modes)?,
        };
        Some(tab.send(bytes))
    }

    /// Scrolls by a page or to an end. A program that fills the screen has no
    /// lines above it and gets the key itself.
    fn scroll_by_key(&mut self, key: Key) -> Option<bool> {
        let tab = self.terminals.active_mut()?;
        let rows = tab.terminal.size().rows;
        if tab.terminal.look().screen.is_second() {
            return None;
        }
        let page = i64::from(rows).max(2) - 1;
        let rows = usize::from(rows);
        Some(match key {
            Key::PageUp => tab.scroll(-page, rows),
            Key::PageDown => tab.scroll(page, rows),
            Key::Home => tab.scroll(i64::MIN, rows),
            _ => tab.scroll(i64::MAX, rows),
        })
    }

    /// Tells the programs which of them has the keys, where they asked for it.
    /// Runs after every event.
    pub(super) fn follow_terminals(&mut self) {
        let has_keys = self.is_in_terminal() && self.has_focus;
        let active = self.terminals.active().map(|tab| tab.number);
        let now = active.filter(|_| has_keys);
        let before = std::mem::replace(&mut self.terminals.focused, now);
        if before == now {
            return;
        }
        for (number, sign) in [(before, b"\x1B[O"), (now, b"\x1B[I")] {
            let tab = number.and_then(|number| self.terminals.numbered(number));
            if let Some(tab) = tab
                && tab.terminal.look().screen.modes().wants_focus
            {
                tab.terminal.send(sign.to_vec());
            }
        }
    }

    /// The menu of the shells for the title bar, where there is a choice.
    pub(super) fn shells_menu(&mut self, platform: &dyn Platform) -> Option<MenuEntry> {
        let entries = self.shell_entries(platform);
        let name = self
            .language
            .pick("New Terminal With", "Neues Terminal mit")
            .into_owned();
        (entries.len() > 1).then_some(MenuEntry::Menu(name, entries))
    }

    /// The shells as entries of a menu, which start one each.
    fn shell_entries(&mut self, platform: &dyn Platform) -> Vec<MenuEntry> {
        let shells = self.shells(platform).iter().zip(0..);
        let entry = |(shell, index): (&Shell, u8)| MenuEntry::Command {
            command: Command::StartShell(index),
            name: shell.name.clone(),
            is_on: false,
            can_run: true,
        };
        shells.map(entry).collect()
    }

    /// The menu of the terminal for the secondary button, which gives it the
    /// keys.
    pub(super) fn terminal_menu(&mut self) -> Vec<MenuEntry> {
        self.enter_terminal();
        let own: [&[Command]; 2] = if self.terminals.shows_output {
            [
                &[Command::Run, Command::Debug, Command::Stop],
                &[Command::ToggleDebugger],
            ]
        } else {
            [
                &[
                    Command::NewTerminal,
                    Command::ClearTerminal,
                    Command::CloseTerminal,
                ],
                &[Command::ToggleTerminal],
            ]
        };
        super::menus::joined([
            self.entries(&[Command::Copy, Command::Paste, Command::SelectAll]),
            self.entries(own[0]),
            self.entries(own[1]),
        ])
    }

    /// Whether something is selected in the active terminal.
    pub(super) fn has_terminal_selection(&self) -> bool {
        self.terminals
            .active()
            .is_some_and(|tab| tab.selected().is_some())
    }

    /// How far the user scrolled the active terminal, for the scroll bars:
    /// which one it is, and the first line that shows. At its end that is
    /// always the same, though its lines go on.
    pub(super) fn terminal_scroll(&self) -> Option<(u64, usize)> {
        let tab = self.terminals.active()?;
        let first = tab.first.and_then(|first| usize::try_from(first).ok());
        Some((tab.number, first.unwrap_or(usize::MAX)))
    }

    /// The lines of the active terminal as a list with a scroll bar.
    pub(super) fn terminal_list(&self, viewport: &Viewport) -> Option<List> {
        let places = self.terminal_places(viewport)?;
        let tab = self.terminals.active()?;
        let emulator = tab.terminal.look();
        let lines = emulator.screen.lines();
        let count = usize::try_from(lines.end - lines.start).unwrap_or(usize::MAX);
        let first = usize::try_from(tab.first(&emulator.screen) - lines.start).unwrap_or(0);
        let rows = usize::from(places.size.rows);
        let area = places.area;
        Some(List {
            rows: Rect {
                y: places.text.y,
                height: area.y + area.height - places.text.y,
                ..area
            },
            extent: Extent::of_rows(first, rows, count),
        })
    }

    /// Scrolls the active terminal so that line `first` of all shows first.
    pub(super) fn scroll_terminal_to(&mut self, first: f64) -> bool {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a line of the terminal, not below zero"
        )]
        let first = first.round().max(0.0) as u64;
        let Some(tab) = self.terminals.active_mut() else {
            return false;
        };
        let (start, top) = {
            let emulator = tab.terminal.look();
            (emulator.screen.lines().start, emulator.screen.top())
        };
        let wanted = Some(start.saturating_add(first)).filter(|first| *first < top);
        std::mem::replace(&mut tab.first, wanted) != wanted
    }
}

/// What tells the programs in a terminal which one that is.
fn variables() -> Vec<(String, Option<String>)> {
    let all = [
        ("TERM_PROGRAM", "Bracefly"),
        ("TERM_PROGRAM_VERSION", crate::VERSION),
        ("COLORTERM", "truecolor"),
    ];
    let variable = |(name, value): (&str, &str)| (name.to_owned(), Some(value.to_owned()));
    all.map(variable).to_vec()
}

/// What has `shell` empty its screen while it waits for a command: a sign that
/// all know but the command prompt of Windows. That gets its keys for what
/// stands behind and before the cursor, and then its command.
fn clearing(shell: &Shell) -> &'static [u8] {
    let name = shell.program.file_stem();
    if name.is_some_and(|name| name.eq_ignore_ascii_case("cmd")) {
        b"\x1B[1;5F\x1B[1;5Hcls\r"
    } else {
        b"\x0C"
    }
}

/// Whether the shell at `program` knows of the marks that a terminal puts around a pasted
/// text, so that none of its lines runs by itself. Bash does, but not the old one that
/// comes with macOS.
fn knows_marks(program: &Path) -> bool {
    const OTHERS: [&str; 9] = [
        "cmd",
        "powershell",
        "pwsh",
        "sh",
        "dash",
        "ksh",
        "mksh",
        "csh",
        "tcsh",
    ];
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    let is_old = cfg!(target_os = "macos") && program == Path::new("/bin/bash");
    !is_old && !OTHERS.iter().any(|other| name.eq_ignore_ascii_case(other))
}

/// The program `name` in a question; one that the system does not name is
/// just a program.
fn named(name: &str, language: Language) -> String {
    if name.is_empty() {
        language.pick("A program", "ein Programm").into_owned()
    } else {
        language.quoted(name)
    }
}
