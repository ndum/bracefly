//! What there is to set: the sections and the groups of the settings, and for each
//! of them its name in the file, what it sets, and how the page shows it. A new
//! setting needs a row here and a field in [`Settings`].

use std::borrow::Cow;
use std::sync::Arc;

use super::Settings;
use crate::icons::Icon;
use crate::ui::{Command, Language};

/// The smallest and the largest size of the text, and how far one press goes.
pub(super) const FONT_SIZES: (f64, f64) = (6.0, 72.0);
pub(super) const FONT_STEP: f64 = 1.0;

/// The word for what the system says, and those for nowhere and everywhere.
pub(super) const SYSTEM: &str = "system";
pub(super) const NEVER: &str = "never";
pub(super) const ALWAYS: &str = "always";
/// The words for updates by themselves and for none.
pub(super) const AUTOMATIC: &str = "automatic";
pub(super) const OFF: &str = "off";

/// A text of the interface in English and in German, written with ß.
pub(super) type Words = (&'static str, &'static str);

/// The values that a setting takes, how the page names them, and where the
/// setting is kept.
pub(super) enum Kind {
    /// A number between two others.
    Number {
        bounds: (f64, f64),
        is_whole: bool,
        /// How far one press on the page goes.
        step: f64,
        /// What it counts, if that needs a word.
        unit: Words,
        place: fn(&mut Settings) -> &mut f64,
    },
    /// `false` or `true`, with names for both where they are not off and on.
    Switch {
        names: Option<[Words; 2]>,
        place: fn(&mut Settings) -> &mut bool,
    },
    /// The name of a font; whether it is installed shows when it is used. One that
    /// `follows` can be nothing, for that of the editor.
    Font {
        follows: bool,
        place: fn(&mut Settings) -> &mut Arc<str>,
    },
    /// The size of a font, or zero for that of the editor.
    Size(fn(&mut Settings) -> &mut f64),
    /// The name of a colour scheme for the terminals, or nothing for the colours of the
    /// editor.
    Scheme(fn(&mut Settings) -> &mut &'static str),
    /// The name of a shell or the path of its program, or nothing for the first
    /// one that the computer has.
    Shell(fn(&mut Settings) -> &mut Arc<str>),
    /// One of a few words, with the names of all.
    Choice {
        words: [&'static str; 3],
        names: [Words; 3],
        place: fn(&mut Settings) -> &mut &'static str,
    },
}

/// A section of the page, in the list at its left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    /// How the windows look.
    #[default]
    Look,
    /// How the text looks.
    Text,
    /// What the editor does while somebody types.
    Typing,
    /// The saving, and what is kept.
    Saving,
    /// The terminal.
    Terminal,
    /// The work with repositories.
    Git,
    /// The programs that run, format and debug the languages.
    Languages,
    /// All commands and their keys.
    Keys,
    /// The program itself.
    About,
}

impl Section {
    /// All of them, in their order.
    pub(crate) const ALL: [Self; 9] = [
        Self::Look,
        Self::Text,
        Self::Typing,
        Self::Saving,
        Self::Terminal,
        Self::Git,
        Self::Languages,
        Self::Keys,
        Self::About,
    ];

    /// Its name.
    pub(crate) fn name(self, language: Language) -> Cow<'static, str> {
        let (english, german) = match self {
            Self::Look => ("Appearance", "Darstellung"),
            Self::Text => ("Editor", "Editor"),
            Self::Typing => ("Typing", "Eingabe"),
            Self::Saving => ("Files", "Dateien"),
            Self::Terminal => ("Terminal", "Terminal"),
            Self::Git => ("Git", "Git"),
            Self::Languages => ("Languages", "Sprachen"),
            Self::Keys => ("Keyboard Shortcuts", "Tastenkürzel"),
            Self::About => ("About Bracefly", "Über Bracefly"),
        };
        language.pick(english, german)
    }

    /// What it is about.
    pub(crate) fn about(self, language: Language) -> Cow<'static, str> {
        let (english, german) = match self {
            Self::Look => (
                "Color scheme, language and font size of the interface",
                "Farbschema, Sprache und Schriftgröße der Oberfläche",
            ),
            Self::Text => (
                "Font, line height, line numbers and word wrap",
                "Schriftart, Zeilenhöhe, Zeilennummern und Zeilenumbruch",
            ),
            Self::Typing => (
                "Suggestions, brackets and indentation",
                "Vorschläge, Klammern und Einrückung",
            ),
            Self::Saving => (
                "Saving, local history, startup and large files",
                "Speichern, lokaler Verlauf, Start und große Dateien",
            ),
            Self::Terminal => (
                "Shell, behavior, colors and font",
                "Shell, Verhalten, Farben und Schriftart",
            ),
            Self::Git => (
                "Version control with the Git installed on this computer",
                "Versionsverwaltung mit dem auf diesem Computer installierten Git",
            ),
            Self::Languages => (
                "Run, format and debug. Programs of the project take precedence over those in \
                 PATH.",
                "Ausführen, Formatieren, Debuggen. Programme des Projekts haben Vorrang vor dem \
                 PATH.",
            ),
            Self::Keys => (
                "Based on the JetBrains keymap",
                "Nach dem Tastenschema von JetBrains",
            ),
            // It has no title, because the name of the program stands there.
            Self::About => ("", ""),
        };
        language.pick(english, german)
    }

    /// Its icon.
    pub(crate) const fn icon(self) -> Icon {
        match self {
            Self::Look => Icon::Look,
            Self::Text => Icon::Letter,
            Self::Typing => Icon::Keyboard,
            Self::Saving => Icon::Save,
            Self::Terminal => Icon::Terminal,
            Self::Git => Icon::Branch,
            Self::Languages => Icon::Languages,
            Self::Keys => Icon::Shortcut,
            Self::About => Icon::About,
        }
    }
}

/// Settings that belong together, in a card of a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Look,
    Tree,
    Font,
    Display,
    Typing,
    Indentation,
    Saving,
    History,
    Start,
    LargeFiles,
    Terminal,
    /// How the terminals look.
    TerminalLook,
    Git,
    /// The servers at which the user is signed in.
    Accounts,
    /// What the user describes in files of their own.
    Own,
    /// What the program says of itself.
    About,
}

impl Group {
    /// The section that it stands in.
    pub(crate) const fn section(self) -> Section {
        match self {
            Self::Look | Self::Tree => Section::Look,
            Self::Font | Self::Display => Section::Text,
            Self::Typing | Self::Indentation => Section::Typing,
            Self::Saving | Self::History | Self::Start | Self::LargeFiles => Section::Saving,
            Self::Terminal | Self::TerminalLook => Section::Terminal,
            Self::Git | Self::Accounts => Section::Git,
            Self::Own => Section::Languages,
            Self::About => Section::About,
        }
    }

    /// Its heading; nothing for one that needs none beside that of its section.
    pub(crate) fn name(self, language: Language) -> Cow<'static, str> {
        let (english, german) = match self {
            Self::Look | Self::Typing | Self::Saving | Self::Terminal | Self::Git | Self::About => {
                ("", "")
            }
            Self::Tree => ("File tree", "Dateibaum"),
            Self::Font => ("Font", "Schriftart"),
            Self::Display => ("Display", "Anzeige"),
            Self::Indentation => ("Indentation", "Einrückung"),
            Self::History => ("Local history", "Lokaler Verlauf"),
            Self::Start => ("Startup and new files", "Start und neue Dateien"),
            Self::LargeFiles => ("Large files", "Große Dateien"),
            Self::TerminalLook => ("Appearance", "Darstellung"),
            Self::Accounts => ("Accounts", "Konten"),
            Self::Own => ("Custom definitions", "Eigene Definitionen"),
        };
        language.pick(english, german)
    }
}

/// Something to set.
pub(crate) struct Setting {
    /// Its name in the file.
    pub(super) name: &'static str,
    /// What it sets, for the file.
    pub(super) about: Words,
    /// Its group, its name on the page, and a sentence below that. The sentence
    /// can be empty, and each `{}` in it stands for the shortcut of one of `keys`.
    pub(super) group: Group,
    pub(super) label: Words,
    pub(super) hint: Words,
    pub(super) keys: &'static [Command],
    pub(super) kind: Kind,
}

/// Every setting, in the order of a new file and of the page, where those of
/// a group follow each other.
pub(crate) static SETTINGS: [Setting; 35] = [
    Setting {
        name: "color_scheme",
        about: ("The color scheme", "Das Farbschema"),
        group: Group::Look,
        label: ("Color scheme", "Farbschema"),
        hint: (
            "Light, dark, or the system setting",
            "Hell, dunkel oder gemäß Systemeinstellung",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: [SYSTEM, "light", "dark"],
            names: [("System", "System"), ("Light", "Hell"), ("Dark", "Dunkel")],
            place: |settings| &mut settings.color_scheme,
        },
    },
    Setting {
        name: "language",
        about: (
            "The language of the interface",
            "Die Sprache der Oberfläche",
        ),
        group: Group::Look,
        label: ("Language", "Sprache"),
        hint: (
            "Language of the user interface",
            "Sprache der Benutzeroberfläche",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: [SYSTEM, "en", "de"],
            // Each language under its own name, so that everyone finds theirs.
            names: [
                ("System", "System"),
                ("English", "English"),
                ("Deutsch", "Deutsch"),
            ],
            place: |settings| &mut settings.language,
        },
    },
    Setting {
        name: "interface_font_size",
        about: (
            "The font size of the file tree, tabs, menus and dialogs",
            "Die Schriftgröße von Dateibaum, Tabs, Menüs und Dialogen",
        ),
        group: Group::Look,
        label: ("Interface font size", "Schriftgröße der Oberfläche"),
        hint: (
            "File tree, tabs, menus and dialogs",
            "Dateibaum, Tabs, Menüs und Dialoge",
        ),
        keys: &[],
        kind: Kind::Number {
            bounds: (8.0, 32.0),
            is_whole: false,
            step: 1.0,
            unit: ("", ""),
            place: |settings| &mut settings.interface_font_size,
        },
    },
    Setting {
        name: "show_ignored_files",
        about: (
            "Whether the file tree shows files excluded by .gitignore, dimmed",
            "Ob der Dateibaum durch .gitignore ausgeschlossene Dateien abgeblendet anzeigt",
        ),
        group: Group::Tree,
        label: ("Show ignored files", "Ignorierte Dateien anzeigen"),
        hint: (
            "Shows files excluded by .gitignore, dimmed",
            "Zeigt durch .gitignore ausgeschlossene Dateien abgeblendet an",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.show_ignored_files,
        },
    },
    Setting {
        name: "font",
        about: ("The font of the editor", "Die Schriftart des Editors"),
        group: Group::Font,
        label: ("Font", "Schriftart"),
        hint: (
            "Any installed monospaced font",
            "Jede installierte nichtproportionale Schriftart",
        ),
        keys: &[],
        kind: Kind::Font {
            follows: false,
            place: |settings| &mut settings.font,
        },
    },
    Setting {
        name: "font_size",
        about: (
            "The font size in pixels at 100% scaling, on macOS in points",
            "Die Schriftgröße in Pixeln bei 100 % Skalierung, unter macOS in Punkt",
        ),
        group: Group::Font,
        label: ("Font size", "Schriftgröße"),
        hint: (
            "Can also be changed with {} and {}",
            "Auch mit {} und {} änderbar",
        ),
        keys: &[Command::LargerFont, Command::SmallerFont],
        kind: Kind::Number {
            bounds: FONT_SIZES,
            is_whole: false,
            step: 1.0,
            unit: ("", ""),
            place: |settings| &mut settings.font_size,
        },
    },
    Setting {
        name: "line_height",
        about: (
            "The line height as a multiple of the font size",
            "Die Zeilenhöhe als Vielfaches der Schriftgröße",
        ),
        group: Group::Font,
        label: ("Line height", "Zeilenhöhe"),
        hint: ("Multiple of the font size", "Vielfaches der Schriftgröße"),
        keys: &[],
        kind: Kind::Number {
            bounds: (1.0, 3.0),
            is_whole: false,
            step: 0.1,
            unit: ("", ""),
            place: |settings| &mut settings.line_height,
        },
    },
    Setting {
        name: "ligatures",
        about: (
            "Whether character combinations such as -> are drawn as ligatures",
            "Ob Zeichenfolgen wie -> als Ligatur dargestellt werden",
        ),
        group: Group::Font,
        label: ("Ligatures", "Ligaturen"),
        hint: (
            "Draws character combinations such as -> and != as one symbol",
            "Stellt Zeichenfolgen wie -> und != als ein Symbol dar",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.ligatures,
        },
    },
    Setting {
        name: "show_line_numbers",
        about: (
            "Whether line numbers are shown",
            "Ob Zeilennummern angezeigt werden",
        ),
        group: Group::Display,
        label: ("Line numbers", "Zeilennummern"),
        hint: (
            "Click a line number to set a breakpoint",
            "Ein Klick auf eine Zeilennummer setzt einen Haltepunkt",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.show_line_numbers,
        },
    },
    Setting {
        name: "highlight_current_line",
        about: (
            "Whether the line with the cursor is highlighted",
            "Ob die Zeile mit dem Cursor hervorgehoben wird",
        ),
        group: Group::Display,
        label: ("Highlight the current line", "Aktuelle Zeile hervorheben"),
        hint: (
            "Gives the line with the cursor a different background",
            "Hinterlegt die Zeile mit dem Cursor farbig",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.highlight_current_line,
        },
    },
    Setting {
        name: "show_whitespace",
        about: (
            "Where spaces and tabs are shown as symbols",
            "Wo Leerzeichen und Tabulatoren als Symbole angezeigt werden",
        ),
        group: Group::Display,
        label: ("Show whitespace", "Leerzeichen und Tabulatoren anzeigen"),
        hint: (
            "Spaces as dots, tabs as arrows",
            "Leerzeichen als Punkte, Tabulatoren als Pfeile",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: [NEVER, "selection", ALWAYS],
            names: [
                ("Never", "Nie"),
                ("In the selection", "In der Auswahl"),
                ("Always", "Immer"),
            ],
            place: |settings| &mut settings.show_whitespace,
        },
    },
    Setting {
        name: "wrap_lines",
        about: (
            "Where lines that are wider than the window are wrapped",
            "Wo Zeilen umbrochen werden, die breiter als das Fenster sind",
        ),
        group: Group::Display,
        label: ("Word wrap", "Zeilenumbruch"),
        hint: (
            "Also per file in the View menu",
            "Pro Datei auch im Menü Ansicht",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: [NEVER, "prose", ALWAYS],
            names: [
                ("Never", "Nie"),
                ("Text and Markdown", "Text und Markdown"),
                ("Always", "Immer"),
            ],
            place: |settings| &mut settings.wrap_lines,
        },
    },
    Setting {
        name: "ruler",
        about: (
            "The column at which a vertical guide is drawn; 0 for none",
            "Die Spalte, an der eine vertikale Hilfslinie steht; 0 für keine",
        ),
        group: Group::Display,
        label: ("Ruler at column", "Hilfslinie bei Spalte"),
        hint: (
            "Vertical line, for example at column 80. Hidden at 0",
            "Vertikale Linie, zum Beispiel bei Spalte 80. Bei 0 ausgeblendet",
        ),
        keys: &[],
        kind: Kind::Number {
            bounds: (0.0, 200.0),
            is_whole: true,
            step: 10.0,
            unit: ("", ""),
            place: |settings| &mut settings.ruler,
        },
    },
    Setting {
        name: "complete_words",
        about: (
            "Whether suggestions and parameters appear automatically while typing code",
            "Ob beim Schreiben von Code automatisch Vorschläge und Parameter erscheinen",
        ),
        group: Group::Typing,
        label: ("Suggestions while typing", "Vorschläge bei der Eingabe"),
        hint: (
            "Suggestions and parameters in code. {} opens the list at any time",
            "Vorschläge und Parameter in Code. {} öffnet die Liste jederzeit",
        ),
        keys: &[Command::CompleteWord],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.complete_words,
        },
    },
    Setting {
        name: "close_brackets",
        about: (
            "Whether brackets and quotation marks are closed automatically",
            "Ob Klammern und Anführungszeichen automatisch geschlossen werden",
        ),
        group: Group::Typing,
        label: (
            "Auto-close brackets and quotation marks",
            "Klammern und Anführungszeichen automatisch schließen",
        ),
        hint: (
            "Inserts the closing character with the opening one",
            "Fügt mit dem öffnenden Zeichen auch das schließende ein",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.close_brackets,
        },
    },
    Setting {
        name: "tab_width",
        about: (
            "The width of a tab and of one indentation level, unless specified elsewhere",
            "Die Breite von Tabulator und Einrückung, sofern nicht anders vorgegeben",
        ),
        group: Group::Indentation,
        label: ("Tab size", "Tabulatorbreite"),
        hint: (
            "Applies unless .editorconfig or the file specifies otherwise",
            "Gilt, sofern .editorconfig oder die Datei nichts anderes vorgibt",
        ),
        keys: &[],
        kind: Kind::Number {
            bounds: (1.0, 16.0),
            is_whole: true,
            step: 1.0,
            unit: ("", ""),
            place: |settings| &mut settings.tab_width,
        },
    },
    Setting {
        name: "use_tabs",
        about: (
            "Whether an indentation level is a tab instead of spaces",
            "Ob mit Tabulatoren statt mit Leerzeichen eingerückt wird",
        ),
        group: Group::Indentation,
        label: ("Indent with", "Einrücken mit"),
        hint: ("", ""),
        keys: &[],
        kind: Kind::Switch {
            names: Some([("Spaces", "Leerzeichen"), ("Tabs", "Tabulatoren")]),
            place: |settings| &mut settings.use_tabs,
        },
    },
    Setting {
        name: "auto_save",
        about: (
            "Whether changed files are saved automatically",
            "Ob geänderte Dateien automatisch gespeichert werden",
        ),
        group: Group::Saving,
        label: ("Save automatically", "Automatisch speichern"),
        hint: (
            "After a delay, and when the window loses focus",
            "Nach einer Verzögerung und beim Verlassen des Fensters",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.auto_save,
        },
    },
    Setting {
        name: "auto_save_delay",
        about: (
            "The delay in seconds before a changed file is saved automatically",
            "Die Verzögerung in Sekunden bis zum automatischen Speichern",
        ),
        group: Group::Saving,
        label: ("Auto-save delay", "Verzögerung"),
        hint: ("", ""),
        keys: &[],
        kind: Kind::Number {
            bounds: (0.1, 60.0),
            is_whole: false,
            step: 0.5,
            unit: ("s", "s"),
            place: |settings| &mut settings.auto_save_delay,
        },
    },
    Setting {
        name: "format_on_save",
        about: (
            "Whether a file is formatted when it is saved manually",
            "Ob eine Datei beim manuellen Speichern formatiert wird",
        ),
        group: Group::Saving,
        label: (
            "Format on manual save",
            "Beim manuellen Speichern formatieren",
        ),
        hint: (
            "With the formatter of the language, like {}",
            "Mit dem Formatierer der Sprache, wie {}",
        ),
        keys: &[Command::Format],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.format_on_save,
        },
    },
    Setting {
        name: "trim_trailing_whitespace",
        about: (
            "Whether trailing whitespace in changed lines is removed on save",
            "Ob beim Speichern Leerzeichen am Ende geänderter Zeilen entfernt werden",
        ),
        group: Group::Saving,
        label: (
            "Trim trailing whitespace",
            "Leerzeichen am Zeilenende entfernen",
        ),
        hint: (
            "In changed lines only. .editorconfig takes precedence",
            "Nur in geänderten Zeilen. .editorconfig hat Vorrang",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.trim_trailing_whitespace,
        },
    },
    Setting {
        name: "insert_final_newline",
        about: (
            "Whether a missing newline at the end of the file is added on save",
            "Ob beim Speichern ein fehlender Zeilenumbruch am Dateiende ergänzt wird",
        ),
        group: Group::Saving,
        label: ("Newline at end of file", "Zeilenumbruch am Dateiende"),
        hint: (
            "Adds a missing one on save",
            "Ergänzt ihn beim Speichern, falls er fehlt",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.insert_final_newline,
        },
    },
    Setting {
        name: "local_history",
        about: (
            "Whether earlier versions of a file are kept for 30 days",
            "Ob frühere Versionen einer Datei 30 Tage lang aufbewahrt werden",
        ),
        group: Group::History,
        label: ("Keep earlier versions", "Frühere Versionen aufbewahren"),
        hint: ("30 days, up to 200 MB", "30 Tage, höchstens 200 MB"),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.local_history,
        },
    },
    Setting {
        name: "restore_windows",
        about: (
            "Whether the windows of the last session are restored on startup",
            "Ob beim Start die Fenster der letzten Sitzung wiederhergestellt werden",
        ),
        group: Group::Start,
        label: ("Restore last session", "Letzte Sitzung wiederherstellen"),
        hint: (
            "Windows with their tabs, cursors and unsaved changes",
            "Fenster mit Tabs, Cursorpositionen und ungespeicherten Änderungen",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.restore_windows,
        },
    },
    Setting {
        name: "end_of_line",
        about: (
            "The line ending of new files, unless .editorconfig specifies it",
            "Das Zeilenende neuer Dateien, sofern .editorconfig nichts vorgibt",
        ),
        group: Group::Start,
        label: ("Line ending of new files", "Zeilenende neuer Dateien"),
        hint: (
            ".editorconfig takes precedence",
            ".editorconfig hat Vorrang",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: ["lf", "crlf", SYSTEM],
            names: [("LF", "LF"), ("CRLF", "CRLF"), ("System", "System")],
            place: |settings| &mut settings.end_of_line,
        },
    },
    Setting {
        name: "highlight_file_limit",
        about: (
            "The file size in megabytes up to which syntax is highlighted",
            "Die Dateigröße in Megabyte, bis zu der die Syntax hervorgehoben wird",
        ),
        group: Group::LargeFiles,
        label: (
            "Syntax highlighting for files up to",
            "Syntaxhervorhebung für Dateien bis",
        ),
        hint: ("", ""),
        keys: &[],
        kind: Kind::Number {
            bounds: (1.0, 1000.0),
            is_whole: true,
            step: 10.0,
            unit: ("MB", "MB"),
            place: |settings| &mut settings.highlight_file_limit,
        },
    },
    Setting {
        name: "highlight_line_limit",
        about: (
            "The line length in characters up to which syntax is highlighted",
            "Die Zeilenlänge in Zeichen, bis zu der die Syntax hervorgehoben wird",
        ),
        group: Group::LargeFiles,
        label: (
            "Syntax highlighting for lines up to",
            "Syntaxhervorhebung für Zeilen bis",
        ),
        hint: ("", ""),
        keys: &[],
        kind: Kind::Number {
            bounds: (100.0, 1_000_000.0),
            is_whole: true,
            step: 1000.0,
            unit: ("characters", "Zeichen"),
            place: |settings| &mut settings.highlight_line_limit,
        },
    },
    Setting {
        name: "shell",
        about: (
            "The shell of new terminals; \"\" stands for the first one in the list of shells",
            "Die Shell für neue Terminals; \"\" steht für die erste in der Liste der Shells",
        ),
        group: Group::Terminal,
        label: ("Shell", "Shell"),
        hint: ("For new terminals", "Für neue Terminals"),
        keys: &[],
        kind: Kind::Shell(|settings| &mut settings.shell),
    },
    Setting {
        name: "terminal_scrollback",
        about: (
            "The number of lines that a terminal keeps for scrolling back",
            "Die Anzahl Zeilen, die ein Terminal zum Zurückblättern aufbewahrt",
        ),
        group: Group::Terminal,
        label: ("Scrollback", "Scrollback-Puffer"),
        hint: (
            "Number of lines kept for scrolling back",
            "Anzahl Zeilen, die zum Zurückblättern erhalten bleiben",
        ),
        keys: &[],
        kind: Kind::Number {
            bounds: (0.0, 100_000.0),
            is_whole: true,
            step: 1000.0,
            unit: ("", ""),
            place: |settings| &mut settings.terminal_scrollback,
        },
    },
    Setting {
        name: "copy_on_select",
        about: (
            "Whether text selected in a terminal is copied automatically",
            "Ob im Terminal ausgewählter Text automatisch kopiert wird",
        ),
        group: Group::Terminal,
        label: ("Copy on select", "Beim Auswählen kopieren"),
        hint: (
            "Copies text selected with the mouse to the clipboard",
            "Kopiert mit der Maus ausgewählten Text in die Zwischenablage",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.copy_on_select,
        },
    },
    Setting {
        name: "terminal_colors",
        about: (
            "The color scheme of the terminal; \"\" stands for the colors of the editor",
            "Das Farbschema des Terminals; \"\" steht für die Farben des Editors",
        ),
        group: Group::TerminalLook,
        label: ("Color scheme", "Farbschema"),
        hint: (
            "Text that would be hard to read gets more contrast",
            "Schlecht lesbarer Text erhält mehr Kontrast",
        ),
        keys: &[],
        kind: Kind::Scheme(|settings| &mut settings.terminal_colors),
    },
    Setting {
        name: "terminal_font",
        about: (
            "The font of the terminal; \"\" stands for that of the editor",
            "Die Schriftart des Terminals; \"\" steht für die des Editors",
        ),
        group: Group::TerminalLook,
        label: ("Font", "Schriftart"),
        hint: (
            "Symbols in the prompt are taken from an installed Nerd Font",
            "Symbole im Prompt stammen aus einer installierten Nerd Font",
        ),
        keys: &[],
        kind: Kind::Font {
            follows: true,
            place: |settings| &mut settings.terminal_font,
        },
    },
    Setting {
        name: "terminal_font_size",
        about: (
            "The font size of the terminal; 0 stands for that of the editor",
            "Die Schriftgröße des Terminals; 0 steht für die des Editors",
        ),
        group: Group::TerminalLook,
        label: ("Font size", "Schriftgröße"),
        hint: (
            "Same as the editor unless changed here",
            "Wie im Editor, sofern hier nicht geändert",
        ),
        keys: &[],
        kind: Kind::Size(|settings| &mut settings.terminal_font_size),
    },
    Setting {
        name: "git",
        about: (
            "Whether the editor works with Git repositories",
            "Ob der Editor mit Git-Repositorys arbeitet",
        ),
        group: Group::Git,
        label: ("Git integration", "Git-Integration"),
        hint: (
            "Changes in the file tree and the editor, commits and branches",
            "Änderungen im Dateibaum und im Editor, Commits und Branches",
        ),
        keys: &[],
        kind: Kind::Switch {
            names: None,
            place: |settings| &mut settings.git,
        },
    },
    Setting {
        name: "updates",
        about: (
            "Whether new versions are installed automatically or only announced",
            "Ob neue Versionen automatisch installiert oder nur gemeldet werden",
        ),
        group: Group::About,
        label: ("Updates", "Updates"),
        hint: (
            "New versions are installed when Bracefly is closed, or only announced",
            "Neue Versionen werden beim Beenden von Bracefly installiert oder nur gemeldet",
        ),
        keys: &[],
        kind: Kind::Choice {
            words: [AUTOMATIC, "notify", OFF],
            names: [
                ("Automatic", "Automatisch"),
                ("Notify", "Melden"),
                ("Off", "Aus"),
            ],
            place: |settings| &mut settings.updates,
        },
    },
];

/// The setting named `name`.
pub(super) fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.name == name)
}
