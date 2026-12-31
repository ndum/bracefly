//! The terminal of the program that runs or is debugged. It stands in the panel
//! for that, and one program at a time has it.

use std::ffi::OsString;
use std::path::Path;

use super::{Tab, Workspace, tones, variables};
use crate::debug::plan::Order;
use crate::frame::Viewport;
use crate::system_error::SystemError;
use crate::terminal::{Launch, Terminal};
use crate::ui::{Event, Platform};

impl Workspace {
    /// Whether the terminal of the program shows.
    pub(in crate::workspace) const fn shows_output(&self) -> bool {
        self.terminals.shows_output
    }

    /// Has the terminal of the program show or not, once the panel below the
    /// text is another one or another part of it.
    pub(in crate::workspace) const fn show_output(&mut self, shows: bool) {
        let shows = shows && self.terminals.output.is_some();
        if self.terminals.shows_output != shows {
            self.terminals.held = None;
            self.terminals.shows_output = shows;
        }
    }

    /// Whether a program writes into it, or did, and not the editor itself.
    pub(in crate::workspace) fn has_program_in_output(&self) -> bool {
        let output = self.terminals.output.as_ref();
        output.is_some_and(|tab| tab.terminal.has_program())
    }

    /// Starts `order`, a part of what is called `name`, in `folder` with what
    /// `more` changes in its environment, in the place of what ran in the
    /// terminal before. Returns the number of the terminal.
    ///
    /// # Errors
    ///
    /// Why the system did not start it; the terminal is then as it was.
    pub(in crate::workspace) fn run_in_output(
        &mut self,
        (name, order): (&str, &Order),
        folder: &Path,
        more: Vec<(String, Option<String>)>,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> Result<(), SystemError> {
        let size = self.size_for_terminals(viewport);
        let arguments: Vec<OsString> = order.arguments.iter().map(OsString::from).collect();
        let mut variables = variables();
        variables.extend(more);
        let launch = Launch {
            program: &order.program,
            arguments: &arguments,
            is_shell: false,
            folder: Some(folder),
            variables: &variables,
            size: Some(size),
        };
        let number = self.editor.borrow_mut().next_id();
        let sender = platform.sender();
        let tell = move || sender(Event::Terminal(number));
        let running = platform.start(&launch)?;
        let terminal = Terminal::new(running, size, tones(&self.scheme(viewport)), tell)?;
        self.set_output(Tab::new(number, name.to_owned(), terminal, b""));
        Ok(())
    }

    fn set_output(&mut self, tab: Tab) {
        self.terminals.held = None;
        tab.terminal
            .look()
            .screen
            .keep(self.settings().terminal_scrollback());
        self.terminals.output = Some(tab);
        self.follow_page_of_run();
    }

    /// Takes away what the last program left, because another one begins that
    /// is called `name` and has no terminal of its own yet.
    pub(in crate::workspace) fn begin_output(&mut self, name: &str, viewport: &Viewport) {
        let size = self.size_for_terminals(viewport);
        let number = self.editor.borrow_mut().next_id();
        let terminal = Terminal::without_program(size, tones(&self.scheme(viewport)));
        self.set_output(Tab::new(number, name.to_owned(), terminal, b""));
    }

    /// Writes `text` into the terminal.
    pub(in crate::workspace) fn say_in_output(&self, text: &str) {
        if let Some(tab) = &self.terminals.output {
            tab.terminal.show(text);
        }
    }

    /// The number that its program ended with, as far as that is known; `None` as
    /// long as that runs.
    pub(in crate::workspace) fn output_end(&self) -> Option<Option<i32>> {
        let terminal = &self.terminals.output.as_ref()?.terminal;
        terminal.has_ended().then(|| terminal.code())
    }

    /// Ends the program in it; that it has ended comes as news.
    pub(in crate::workspace) fn end_output(&self) {
        if let Some(tab) = &self.terminals.output {
            tab.terminal.end();
        }
    }

    /// Nobody writes into it any more: it says `end` below what is there.
    pub(in crate::workspace) fn finish_output(&mut self, end: &str) {
        if let Some(tab) = &mut self.terminals.output {
            tab.terminal.finish();
            tab.say_the_end(end);
        }
    }
}
