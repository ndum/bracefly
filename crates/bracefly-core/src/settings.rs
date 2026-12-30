//! The settings: what counts, what the settings file says of it, and what is
//! wrong in that file. All there is to set stands in [`table`]; what the page of
//! the settings shows of each and how it changes it is in [`shown`].
//!
//! The file is TOML and belongs to the user. It holds what differs from the
//! defaults, and in the table `[programs]` the programs that they name for the
//! languages. A wrong value or an unknown name costs only its own line; the
//! default counts there, and every other line counts as it stands.

mod shown;
mod table;

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use crate::file::LineEnding;
use crate::fonts;
use crate::lex::Limits;
use crate::programs::Named;
use crate::theme::{Appearance, schemes};
use crate::toml::{self, Problem, Value};
use crate::ui::{Language, Style};
pub(crate) use shown::{Edit, as_in_the_editor};
use table::{ALWAYS, AUTOMATIC, FONT_SIZES, Kind, NEVER, OFF, SYSTEM, setting};
pub(crate) use table::{Group, SETTINGS, Section, Setting};

/// The settings in force. The numbers are kept as they stand in the file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    color_scheme: &'static str,
    language: &'static str,
    interface_font_size: f64,
    show_ignored_files: bool,
    font: Arc<str>,
    font_size: f64,
    line_height: f64,
    ligatures: bool,
    show_line_numbers: bool,
    highlight_current_line: bool,
    show_whitespace: &'static str,
    wrap_lines: &'static str,
    ruler: f64,
    complete_words: bool,
    close_brackets: bool,
    tab_width: f64,
    use_tabs: bool,
    auto_save: bool,
    auto_save_delay: f64,
    format_on_save: bool,
    trim_trailing_whitespace: bool,
    insert_final_newline: bool,
    local_history: bool,
    restore_windows: bool,
    end_of_line: &'static str,
    updates: &'static str,
    highlight_file_limit: f64,
    highlight_line_limit: f64,
    shell: Arc<str>,
    terminal_scrollback: f64,
    copy_on_select: bool,
    terminal_colors: &'static str,
    terminal_font: Arc<str>,
    terminal_font_size: f64,
    git: bool,
    /// The programs that the user names, in the order of their names.
    programs: Arc<[Named]>,
}

/// The table of the file with those.
const PROGRAMS: &str = "programs";

impl Default for Settings {
    /// What holds while the user has set nothing.
    fn default() -> Self {
        Self {
            color_scheme: SYSTEM,
            language: SYSTEM,
            interface_font_size: 13.0,
            show_ignored_files: true,
            font: Arc::from(fonts::CODE_FONT),
            font_size: 14.0,
            line_height: 1.5,
            ligatures: false,
            show_line_numbers: true,
            highlight_current_line: true,
            show_whitespace: "selection",
            wrap_lines: "prose",
            ruler: 0.0,
            complete_words: true,
            close_brackets: true,
            tab_width: 4.0,
            use_tabs: false,
            auto_save: true,
            auto_save_delay: 1.0,
            format_on_save: false,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            local_history: true,
            restore_windows: true,
            end_of_line: "lf",
            updates: AUTOMATIC,
            highlight_file_limit: 20.0,
            highlight_line_limit: 20_000.0,
            shell: Arc::from(""),
            terminal_scrollback: 10_000.0,
            copy_on_select: false,
            terminal_colors: "",
            terminal_font: Arc::from(""),
            terminal_font_size: 0.0,
            git: true,
            programs: Arc::default(),
        }
    }
}

/// Where something is done that can also be done nowhere or everywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Where {
    Never,
    /// Only where it is usual.
    #[default]
    Usual,
    Always,
}

/// What the settings say for every file, where neither the user nor its
/// `.editorconfig` files say otherwise of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a setting of its own"
)]
pub(crate) struct ForFiles {
    /// The cells from one tab stop to the next and of a level.
    pub(crate) tab_width: usize,
    /// Whether a level is a tab instead of spaces.
    pub(crate) use_tabs: bool,
    /// Up to which size it is highlighted.
    pub(crate) limits: Limits,
    /// Whether its lines show their numbers, and those with a cursor a ground.
    pub(crate) numbers: bool,
    pub(crate) current_line: bool,
    /// Where its blanks show as signs: usually in a selection.
    pub(crate) blanks: Where,
    /// Where its long lines wrap: usually in prose.
    pub(crate) wraps: Where,
    /// The column after which a line stands; none for zero.
    pub(crate) ruler: usize,
    /// Whether a typed bracket or quote gets its closing one.
    pub(crate) closes_brackets: bool,
    /// Whether a save takes the blanks at the end of changed lines away, and lets
    /// the text end with a line break.
    pub(crate) trims: bool,
    pub(crate) ends_with_break: bool,
    /// The line ending of a new one.
    pub(crate) line_ending: LineEnding,
}

impl Default for ForFiles {
    fn default() -> Self {
        Settings::default().for_files()
    }
}

/// `number`, which is within the bounds of a setting, as the file holds it.
fn number_value(number: f64) -> Value {
    #[expect(clippy::cast_possible_truncation, reason = "within its bounds")]
    let whole = number as i64;
    if number.fract() == 0.0 {
        Value::Integer(whole)
    } else {
        Value::Float(number)
    }
}

impl Setting {
    /// Its value in `settings`, as the file holds it.
    fn value(&self, settings: &Settings) -> Value {
        let mut settings = settings.clone();
        match &self.kind {
            Kind::Number { place, .. } | Kind::Size(place) => number_value(*place(&mut settings)),
            Kind::Switch { place, .. } => Value::Boolean(*place(&mut settings)),
            Kind::Font { place, .. } | Kind::Shell(place) => {
                Value::String(place(&mut settings).to_string())
            }
            Kind::Choice { place, .. } | Kind::Scheme(place) => {
                Value::String((*place(&mut settings)).to_owned())
            }
        }
    }

    /// Gives it `value` in `settings`, if it takes that.
    fn set(&self, settings: &mut Settings, value: &Value) -> bool {
        match &self.kind {
            Kind::Number {
                bounds: (from, to),
                is_whole,
                place,
                ..
            } => {
                let number = value.as_number();
                let number = number.filter(|number| (from..=to).contains(&number));
                let number = number.filter(|number| !is_whole || number.fract() == 0.0);
                number.map(|number| *place(settings) = number)
            }
            Kind::Size(place) => {
                let number = value.as_number();
                let (from, to) = FONT_SIZES;
                let takes = |number: &f64| *number == 0.0 || (from..=to).contains(number);
                number.filter(takes).map(|number| *place(settings) = number)
            }
            Kind::Switch { place, .. } => value.as_bool().map(|is_on| *place(settings) = is_on),
            Kind::Font { follows, place } => {
                let name = value.as_str();
                // One of nothing but spaces is no name.
                let name = name.map(|name| if name.trim().is_empty() { "" } else { name });
                let name = name.filter(|name| *follows || !name.is_empty());
                name.map(|name| *place(settings) = Arc::from(name))
            }
            Kind::Scheme(place) => {
                let name = value.as_str().and_then(|name| match name {
                    "" => Some(""),
                    name => schemes::named(name).map(|(name, _)| *name),
                });
                name.map(|name| *place(settings) = name)
            }
            Kind::Shell(place) => value
                .as_str()
                .map(|name| *place(settings) = Arc::from(name)),
            Kind::Choice { words, place, .. } => {
                let word = words.iter().find(|word| value.as_str() == Some(**word));
                word.map(|word| *place(settings) = word)
            }
        }
        .is_some()
    }

    /// What it takes, in `language`.
    fn takes(&self, language: Language) -> String {
        match &self.kind {
            Kind::Number {
                bounds: (from, to),
                is_whole,
                ..
            } => {
                let number = if *is_whole {
                    language.pick("a whole number", "eine ganze Zahl")
                } else {
                    language.pick("a number", "eine Zahl")
                };
                let (start, end) = (language.pick("from", "von"), language.pick("to", "bis"));
                format!("{number} {start} {from} {end} {to}")
            }
            Kind::Switch { .. } => language
                .pick("true or false", "true oder false")
                .into_owned(),
            Kind::Font { follows, .. } => {
                let (english, german) = if *follows {
                    (
                        "the name of a monospaced font, or \"\"",
                        "der Name einer nichtproportionalen Schriftart oder \"\"",
                    )
                } else {
                    (
                        "the name of a monospaced font",
                        "der Name einer nichtproportionalen Schriftart",
                    )
                };
                language.pick(english, german).into_owned()
            }
            Kind::Size(_) => {
                let (from, to) = FONT_SIZES;
                let (english, german) = (
                    format!("a number from {from} to {to}, or 0"),
                    format!("eine Zahl von {from} bis {to} oder 0"),
                );
                language.pick(&english, &german).into_owned()
            }
            Kind::Scheme(_) => {
                let names = schemes::SCHEMES.iter();
                let names: Vec<String> = names.map(|(name, _)| format!("\"{name}\"")).collect();
                format!("{} {} \"\"", names.join(", "), language.pick("or", "oder"))
            }
            Kind::Shell(_) => language
                .pick(
                    "a name from the list of shells, the path of a program, or \"\"",
                    "ein Name aus der Liste der Shells, der Pfad eines Programms oder \"\"",
                )
                .into_owned(),
            Kind::Choice {
                words: [first, second, third],
                ..
            } => {
                let or = language.pick("or", "oder");
                format!("\"{first}\", \"{second}\" {or} \"{third}\"")
            }
        }
    }
}

/// What is wrong on `line`, where `name` is of no setting, or of one that takes
/// no such value.
fn problem(line: usize, name: &str) -> Problem {
    let is_program = name.split('.').next() == Some(PROGRAMS);
    let texts = match setting(name) {
        None if is_program => [
            format!("Invalid value for {name}. Allowed: the path or the name of a program."),
            format!("Ungültiger Wert für {name}. Erlaubt: der Pfad oder der Name eines Programms."),
        ],
        Some(setting) => {
            let takes = |language: Language| setting.takes(language);
            let german = takes(Language::German);
            [
                format!(
                    "Invalid value for {name}. Allowed: {}.",
                    takes(Language::English)
                ),
                format!("Ungültiger Wert für {name}. Erlaubt: {german}."),
            ]
        }
        None => [
            format!("Unknown setting: {name}."),
            format!("Unbekannte Einstellung: {name}."),
        ],
    };
    let [english, german] = texts;
    Problem::new(line, english, german)
}

/// What has a value in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The setting of this name.
    Setting(&'static str),
    /// This program in the table of them.
    Program(String),
}

/// What changed in the editor, and its value or nothing for the default, which
/// does not stand in the file.
pub(crate) type Change = (Place, Option<Value>);

impl Settings {
    /// The settings that the file with `text` gives, and the lines of it that
    /// do not count, from the first one on.
    ///
    /// # Errors
    ///
    /// As [`toml::parse`].
    pub(crate) fn read(text: &str) -> Result<(Self, Vec<Problem>), toml::Error> {
        let (table, entries) = toml::read(text)?;
        let mut settings = Self::default();
        let mut problems = Vec::new();
        let programs = toml::get(&table, PROGRAMS).and_then(Value::as_table);
        let named = |name: &str| -> Option<Named> {
            let program = toml::get(programs?, name)?.as_str()?.trim();
            (!program.is_empty()).then(|| (name.to_owned(), program.to_owned()))
        };
        let mut own = Vec::new();
        let mut header: Option<Vec<String>> = None;
        for entry in entries {
            let mut path = header.clone().unwrap_or_default();
            if entry.is_header() {
                path.clear();
                header = Some(entry.key.clone());
            }
            path.extend(entry.key.iter().cloned());
            let is_right = match path.as_slice() {
                [table] if table == PROGRAMS => programs.is_some_and(|programs| {
                    // Written on one line it has all of them.
                    let all = programs.iter().map(|(name, _)| named(name));
                    let all: Option<Vec<Named>> = all.collect();
                    entry.is_header() || all.map(|all| own.extend(all)).is_some()
                }),
                [table, name] if table == PROGRAMS && !entry.is_header() => {
                    named(name).map(|named| own.push(named)).is_some()
                }
                // No setting is a table, so the keys of one are not looked at.
                [first, ..] if header.is_some() && !entry.is_header() && first != PROGRAMS => true,
                _ => {
                    let name = path.join(".");
                    let found = setting(&name).zip(toml::get(&table, &name));
                    found.is_some_and(|(setting, value)| setting.set(&mut settings, value))
                }
            };
            if !is_right {
                problems.push(problem(entry.line, &path.join(".")));
            }
        }
        own.sort_unstable();
        settings.programs = own.into();
        Ok((settings, problems))
    }

    /// The programs that the user names for the languages and their tools.
    pub(crate) fn programs(&self) -> &[Named] {
        &self.programs
    }

    /// Whether the user names one for the program `name`.
    pub(crate) fn has_program(&self, name: &str) -> bool {
        self.programs.iter().any(|(known, _)| known == name)
    }

    /// The same with `program` for the one that the editor calls `name`, or
    /// without one of the user's.
    pub(crate) fn with_program(self, name: &str, program: Option<&str>) -> Self {
        let mut programs = self.programs.to_vec();
        programs.retain(|(known, _)| known != name);
        programs.extend(program.map(|program| (name.to_owned(), program.to_owned())));
        programs.sort_unstable();
        Self {
            programs: programs.into(),
            ..self
        }
    }

    /// What changed from `before` to these settings.
    pub(crate) fn changes_since(&self, before: &Self) -> Vec<Change> {
        let usual = Self::default();
        let changed = SETTINGS
            .iter()
            .filter(|setting| setting.value(self) != setting.value(before));
        let settings = changed.map(|setting| {
            let value = setting.value(self);
            let is_default = value == setting.value(&usual);
            let place = Place::Setting(setting.name);
            (place, (!is_default).then_some(value))
        });
        let is_new = |named: &&Named| !before.programs.contains(named);
        let new = self.programs.iter().filter(is_new);
        let new = new.map(|(name, program)| (name, Some(Value::String(program.clone()))));
        let is_gone = |(name, _): &&Named| !self.programs.iter().any(|(own, _)| own == name);
        let gone = before.programs.iter().filter(is_gone);
        let programs = new.chain(gone.map(|(name, _)| (name, None)));
        let programs = programs.map(|(name, value)| (Place::Program(name.clone()), value));
        settings.chain(programs).collect()
    }

    /// Gives the settings what `changes` say.
    pub(crate) fn apply(&mut self, changes: &[Change]) {
        let usual = Self::default();
        for (place, value) in changes {
            match place {
                Place::Setting(name) => {
                    if let Some(setting) = setting(name) {
                        let value = value.clone().unwrap_or_else(|| setting.value(&usual));
                        setting.set(self, &value);
                    }
                }
                Place::Program(name) => {
                    let program = value.as_ref().and_then(Value::as_str);
                    *self = std::mem::take(self).with_program(name, program);
                }
            }
        }
    }

    /// The text of the size `by` pixels larger, as far as sizes go. With the keys
    /// `in_terminal` that is the text of the terminals, if they have a size of their
    /// own.
    pub(crate) fn larger_font(mut self, by: f64, in_terminal: bool) -> Self {
        let size = if in_terminal && self.has_terminal_size() {
            &mut self.terminal_font_size
        } else {
            &mut self.font_size
        };
        let (smallest, largest) = FONT_SIZES;
        *size = (*size + by).clamp(smallest, largest);
        self
    }

    /// The size of the text at its default, or that of the terminals as in the editor
    /// again.
    pub(crate) fn usual_font(mut self, in_terminal: bool) -> Self {
        if in_terminal && self.has_terminal_size() {
            self.terminal_font_size = 0.0;
        } else {
            self.font_size = Self::default().font_size;
        }
        self
    }

    /// Whether the text of the terminals has a size of its own.
    const fn has_terminal_size(&self) -> bool {
        self.terminal_font_size > 0.0
    }

    /// The size of the text of the terminals.
    const fn terminal_size(&self) -> f64 {
        if self.has_terminal_size() {
            self.terminal_font_size
        } else {
            self.font_size
        }
    }

    /// The name of the colour scheme of the terminals; nothing for the colours of the
    /// editor.
    pub(crate) const fn terminal_colors(&self) -> &'static str {
        self.terminal_colors
    }

    /// How the windows look.
    #[expect(clippy::cast_possible_truncation, reason = "small numbers")]
    pub(crate) fn style(&self) -> Style {
        let has_own = !self.terminal_font.is_empty();
        Style {
            font: Arc::clone(&self.font),
            font_size: self.font_size as f32,
            line_height: self.line_height as f32,
            has_ligatures: self.ligatures,
            terminal_font: Arc::clone(if has_own {
                &self.terminal_font
            } else {
                &self.font
            }),
            terminal_font_size: self.terminal_size() as f32,
            interface_font_size: self.interface_font_size as f32,
            appearance: match self.color_scheme {
                "light" => Some(Appearance::Light),
                "dark" => Some(Appearance::Dark),
                _ => None,
            },
        }
    }

    /// The tag of the language of the interface; none for that of the system.
    pub(crate) fn language(&self) -> Option<&'static str> {
        (self.language != SYSTEM).then_some(self.language)
    }

    /// How long after its last change a file is saved by itself; none when that
    /// is off.
    pub(crate) fn save_pause(&self) -> Option<Duration> {
        self.auto_save.then(|| self.typing_pause())
    }

    /// The same pause, also while automatic saving is off: a text that is not
    /// saved is copied after it.
    pub(crate) fn typing_pause(&self) -> Duration {
        Duration::from_secs_f64(self.auto_save_delay)
    }

    /// The shell of a new terminal: its name or the path of its program, and
    /// nothing for the first one that the computer has.
    pub(crate) fn shell(&self) -> &str {
        self.shell.trim()
    }

    /// Whether words that complete what is typed show by themselves.
    pub(crate) const fn completes_words(&self) -> bool {
        self.complete_words
    }

    /// Whether a text is formatted before a save by hand.
    pub(crate) const fn formats_on_save(&self) -> bool {
        self.format_on_save
    }

    /// Whether the earlier states of files are kept.
    pub(crate) const fn keeps_history(&self) -> bool {
        self.local_history
    }

    /// Whether the windows show the state of their repositories and work with
    /// them.
    pub(crate) const fn uses_git(&self) -> bool {
        self.git
    }

    /// Whether the tree shows what `.gitignore` excludes.
    pub(crate) const fn shows_ignored_files(&self) -> bool {
        self.show_ignored_files
    }

    /// What the settings say for every file.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole numbers within their bounds"
    )]
    pub(crate) fn for_files(&self) -> ForFiles {
        let place = |word: &str| match word {
            NEVER => Where::Never,
            ALWAYS => Where::Always,
            _ => Where::Usual,
        };
        ForFiles {
            tab_width: self.tab_width as usize,
            use_tabs: self.use_tabs,
            limits: Limits {
                text: self.highlight_file_limit as usize * 1024 * 1024,
                line: self.highlight_line_limit as usize,
            },
            numbers: self.show_line_numbers,
            current_line: self.highlight_current_line,
            blanks: place(self.show_whitespace),
            wraps: place(self.wrap_lines),
            ruler: self.ruler as usize,
            closes_brackets: self.close_brackets,
            trims: self.trim_trailing_whitespace,
            ends_with_break: self.insert_final_newline,
            line_ending: match self.end_of_line {
                "crlf" => LineEnding::CrLf,
                SYSTEM => LineEnding::of_the_system(),
                _ => LineEnding::Lf,
            },
        }
    }

    /// Whether the editor looks for newer versions of itself.
    pub(crate) fn looks_for_updates(&self) -> bool {
        self.updates != OFF
    }

    /// Whether it also puts them in place.
    pub(crate) fn installs_updates(&self) -> bool {
        self.updates == AUTOMATIC
    }

    /// Whether the editor starts with the windows of the last time.
    pub(crate) const fn restores_windows(&self) -> bool {
        self.restore_windows
    }

    /// How many lines a terminal keeps above its screen.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole number within its bounds"
    )]
    pub(crate) const fn terminal_scrollback(&self) -> usize {
        self.terminal_scrollback as usize
    }

    /// Whether what the mouse selects in a terminal is copied at once.
    pub(crate) const fn copies_selection(&self) -> bool {
        self.copy_on_select
    }
}

/// `text`, that of a settings file, after `changes`; every other line stays as
/// it is.
///
/// # Errors
///
/// As [`toml::parse`], also when only the changed text cannot be read, because
/// a table has the name of a setting there.
pub(crate) fn changed(text: &str, changes: &[Change]) -> Result<String, toml::Error> {
    let mut text = text.to_owned();
    for (place, value) in changes {
        let value = value.as_ref();
        text = match place {
            Place::Setting(name) => toml::change(&text, name, value)?,
            Place::Program(name) => toml::change_in(&text, PROGRAMS, name, value)?,
        };
    }
    toml::parse(&text)?;
    Ok(text)
}

/// The width of the comments in a new file.
const COMMENT: usize = 80;

/// `text` as a comment, in more than one line where it is long: a line ends behind a
/// comma then.
fn commented(text: &str) -> String {
    let mut lines = vec!["#".to_owned()];
    for part in text.split_inclusive(", ") {
        let line = lines.last_mut().expect("a line");
        let width = line.chars().count() + 1 + part.trim_end().chars().count();
        let is_begun = line.len() > 1;
        if is_begun && width > COMMENT {
            lines.push(format!("# {}", part.trim_end()));
        } else {
            line.push(' ');
            line.push_str(part.trim_end());
        }
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The text of a new settings file: what each setting does and takes, and the
/// setting with its default behind a `#`, all in `language`.
pub(crate) fn new_file(language: Language) -> String {
    let head = language.pick(
        "# Bracefly settings. Every setting is listed with its default value. To change\n\
         # one, remove the # in front of its name and enter another value. Changes take\n\
         # effect as soon as this file is saved.\n",
        "# Einstellungen von Bracefly. Jede Einstellung ist mit ihrem Standardwert\n\
         # aufgeführt. Zum Ändern das # vor dem Namen entfernen und einen anderen Wert\n\
         # eintragen. Änderungen gelten, sobald diese Datei gespeichert ist.\n",
    );
    let mut text = head.into_owned();
    let settings = Settings::default();
    let allowed = language.pick("Allowed", "Erlaubt");
    for setting in &SETTINGS {
        let about = language.pick(setting.about.0, setting.about.1);
        let usual = setting.value(&settings);
        let _ = write!(
            text,
            "\n# {about}.\n{}# {}",
            commented(&format!("{allowed}: {}.", setting.takes(language))),
            toml::write(&vec![(setting.name.to_owned(), usual)], ""),
        );
    }
    text.push_str(&language.pick(
        "\n\
         # Programs to use instead of those found in PATH, for all projects: the name\n\
         # used by the editor, and a path or another program name. The settings list\n\
         # them under Languages.\n\
         # [programs]\n\
         # java = \"/path/to/java\"\n",
        "\n\
         # Programme, die statt der im PATH gefundenen verwendet werden, für alle\n\
         # Projekte: der Name, den der Editor verwendet, und ein Pfad oder ein anderer\n\
         # Programmname. In den Einstellungen stehen sie unter Sprachen.\n\
         # [programs]\n\
         # java = \"/Pfad/zu/java\"\n",
    ));
    text
}

#[cfg(test)]
mod tests;
