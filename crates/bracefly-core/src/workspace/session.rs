//! The session file: what the windows and their tabs keep until the next start,
//! with what the user opened, ran and looked for last, as TOML. The copies of
//! texts that are not saved keep a tab in the same form.

use std::path::{Path, PathBuf};

use super::breakpoints::Breakpoints;
use super::edges::Sizes;
use super::editor::{Editor, RECENT};
use super::preview::Mode;
use super::reach::Unreached;
use super::repository::Server;
use super::running::starts::Choice;
use super::searches::{self, Kind, Searches};
use super::sides::Side;
use crate::commands;
use crate::indentation::{Level, WIDEST};
use crate::toml::{self, Table, Value};
use crate::ui::{Command, Language, Placement};
use crate::view::{Choices, Scroll, ViewState};

/// What the session keeps of a window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct WindowRecord {
    pub(super) folder: Option<PathBuf>,
    pub(super) placement: Option<Placement>,
    /// The tabs, those at the left first.
    pub(super) tabs: Vec<TabRecord>,
    /// The active tab, an index into `tabs`.
    pub(super) active: usize,
    /// The one that shows on the other side, where there are two.
    pub(super) beside: Option<usize>,
    /// The open folders of the tree, below its root.
    pub(super) open_folders: Vec<PathBuf>,
    /// The sizes of the tree and of what lies below the text, as far as the
    /// user chose them.
    pub(super) sizes: Sizes,
    /// What the button starts, where the user chose that from the list.
    pub(super) start: Option<Choice>,
    /// The message for a commit that is not made yet.
    pub(super) message: String,
    /// What of it could not be reached at the start and stays in the session.
    pub(super) unreached: Unreached,
}

impl WindowRecord {
    /// The folder and the files that the start needs for it.
    pub(super) fn paths(&self) -> impl Iterator<Item = &Path> {
        let files = self.tabs.iter().map(|tab| tab.path.as_path());
        self.folder.as_deref().into_iter().chain(files)
    }
}

/// What the session keeps of a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct TabRecord {
    pub(super) path: PathBuf,
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    pub(super) first_line: usize,
    /// Where in that line the row at the top starts, in bytes, while long
    /// lines are wrapped.
    pub(super) first_row: usize,
    /// What the user chose for the file by hand.
    pub(super) choices: Choices,
    /// The side of the window on which it stands.
    pub(super) side: Side,
    /// What of a text in Markdown shows.
    pub(super) preview: Mode,
}

impl Editor {
    /// The session as TOML.
    pub(super) fn session_text(&self) -> String {
        let mut table: Table = vec![
            ("version".to_owned(), Value::Integer(1)),
            (
                "recent".to_owned(),
                Value::Array(
                    self.recent_paths
                        .iter()
                        .map(|path| path_value(path))
                        .collect(),
                ),
            ),
        ];
        let names = self.recent_commands.iter();
        let names = names.filter_map(|command| commands::name(*command, Language::English));
        let names: Vec<Value> = names.map(|name| Value::String(name.into_owned())).collect();
        if !names.is_empty() {
            table.push((COMMANDS.to_owned(), Value::Array(names)));
        }
        let windows: Vec<Value> = self.kept_windows().into_iter().map(window_table).collect();
        if !windows.is_empty() {
            table.push(("window".to_owned(), Value::Array(windows)));
        }
        let searches: Vec<Value> = self.searches.iter().map(searches_table).collect();
        if !searches.is_empty() {
            table.push(("searches".to_owned(), Value::Array(searches)));
        }
        if !self.approved.is_empty() {
            let approved = self.approved.iter().cloned().map(Value::String);
            table.push((APPROVED.to_owned(), Value::Array(approved.collect())));
        }
        if !self.servers.is_empty() {
            let servers = self.servers.iter().map(Server::kept).map(Value::String);
            table.push((SERVERS.to_owned(), Value::Array(servers.collect())));
        }
        if let Some(folder) = &self.clones {
            table.push((CLONES.to_owned(), path_value(folder)));
        }
        let breakpoints = self.breakpoints.tables();
        if !breakpoints.is_empty() {
            table.push((BREAKPOINTS.to_owned(), Value::Array(breakpoints)));
        }
        toml::write(
            &table,
            "The session of Bracefly: the windows that reopen at the next start.\nThe editor writes this file; changes made by hand are overwritten.",
        )
    }
}

/// A path as a TOML string.
pub(super) fn path_value(path: &Path) -> Value {
    Value::String(path.to_string_lossy().into_owned())
}

/// A count as a TOML integer.
fn count(number: usize) -> Value {
    Value::Integer(i64::try_from(number).unwrap_or(i64::MAX))
}

/// The names of the commands run last and of the breakpoints in the session.
const COMMANDS: &str = "commands";
const BREAKPOINTS: &str = "breakpoints";
/// Those of the starts that the user agreed to, and of the one that a window
/// chose: its name, or that it is whatever is in front.
const APPROVED: &str = "approved";
/// That of the servers at which the user has signed in, each as what runs there, its host
/// and the name of the user. The sign-ins themselves are in the store of Git.
const SERVERS: &str = "servers";
/// That of the folder in which the last clone lies.
const CLONES: &str = "clones";
const START: &str = "start";
const IN_FRONT: &str = "start_in_front";
/// That of the message for the next commit.
const MESSAGE: &str = "commit_message";
/// The names of the sizes of a window in the session.
const TREE_WIDTH: &str = "tree_width";
const PANEL_HEIGHT: &str = "panel_height";
const LEFT_SHARE: &str = "left_share";
/// Those of the tab that shows on the other side, and of the side of a tab.
const BESIDE: &str = "beside";
const SIDE: &str = "side";
/// That of what shows of a text in Markdown.
const SHOWS: &str = "shows";
/// That of a file that shows as text even when it is none.
const AS_TEXT: &str = "as_text";
/// The names of the indentation of a tab in the session: how many spaces a
/// level has, or how wide its tab is.
const SPACES: &str = "spaces";
const TABS: &str = "tabs";

/// What the session keeps of a window, as a TOML table.
fn window_table(record: &WindowRecord) -> Value {
    let mut table = Table::new();
    let unreached = &record.unreached;
    let (folder, open_folders) = match &record.folder {
        Some(folder) => (Some(folder), &record.open_folders),
        None => (unreached.folder.as_ref(), &unreached.open_folders),
    };
    if let Some(folder) = folder {
        table.push(("folder".to_owned(), path_value(folder)));
    }
    if let Some(place) = record.placement {
        table.push((
            "placement".to_owned(),
            Value::Array(vec![
                Value::Integer(i64::from(place.x)),
                Value::Integer(i64::from(place.y)),
                Value::Integer(i64::from(place.width)),
                Value::Integer(i64::from(place.height)),
            ]),
        ));
        table.push(("maximized".to_owned(), Value::Boolean(place.maximized)));
    }
    let mut tabs: Vec<(Option<usize>, &TabRecord)> = { record.tabs.iter().enumerate() }
        .map(|(index, tab)| (Some(index), tab))
        .collect();
    for (place, tab) in &unreached.tabs {
        tabs.insert((*place).min(tabs.len()), (None, tab));
    }
    // Those of the left side stay the first ones.
    tabs.sort_by_key(|(_, tab)| tab.side == Side::Right);
    let place_of = |index| tabs.iter().position(|(own, _)| *own == Some(index));
    let active = place_of(record.active).unwrap_or(0);
    let beside = record.beside.and_then(place_of);
    table.push(("active".to_owned(), count(active)));
    if let Some(beside) = beside {
        table.push((BESIDE.to_owned(), count(beside)));
    }
    let Sizes { tree, lower, left } = record.sizes;
    for (name, size) in [
        (TREE_WIDTH, tree),
        (PANEL_HEIGHT, lower),
        (LEFT_SHARE, left),
    ] {
        if let Some(size) = size {
            table.push((name.to_owned(), Value::Integer(i64::from(size))));
        }
    }
    match &record.start {
        Some(Choice::Named(name)) => {
            table.push((START.to_owned(), Value::String(name.clone())));
        }
        Some(Choice::Front) => table.push((IN_FRONT.to_owned(), Value::Boolean(true))),
        None => {}
    }
    if !record.message.is_empty() {
        let message = Value::String(record.message.clone());
        table.push((MESSAGE.to_owned(), message));
    }
    if !open_folders.is_empty() {
        let paths = open_folders.iter().map(|path| path_value(path));
        table.push(("open_folders".to_owned(), Value::Array(paths.collect())));
    }
    let tabs = tabs.into_iter().map(|(_, tab)| tab_table(tab));
    let tabs = tabs.map(Value::Table);
    let tabs: Vec<Value> = tabs.collect();
    if !tabs.is_empty() {
        table.push(("tab".to_owned(), Value::Array(tabs)));
    }
    Value::Table(table)
}

/// What the session keeps of a tab, as a TOML table; one of a text without a
/// file has no path.
pub(super) fn tab_table(tab: &TabRecord) -> Table {
    let mut entry = Table::new();
    if !tab.path.as_os_str().is_empty() {
        entry.push(("path".to_owned(), path_value(&tab.path)));
    }
    entry.push(("cursor".to_owned(), count(tab.cursor)));
    if let Some(anchor) = tab.anchor {
        entry.push(("anchor".to_owned(), count(anchor)));
    }
    entry.push(("first_line".to_owned(), count(tab.first_line)));
    if tab.first_row > 0 {
        entry.push(("first_row".to_owned(), count(tab.first_row)));
    }
    if let Some(language) = tab.choices.language {
        let id = Value::String(language.id().to_owned());
        entry.push(("language".to_owned(), id));
    }
    if let Some(wrap) = tab.choices.wrap {
        entry.push(("wrap".to_owned(), Value::Boolean(wrap)));
    }
    if let Some(level) = tab.choices.indentation {
        let (name, size) = match level {
            Level::Spaces(size) => (SPACES, size),
            Level::Tab(width) => (TABS, width),
        };
        entry.push((name.to_owned(), count(size)));
    }
    if tab.choices.as_text {
        entry.push((AS_TEXT.to_owned(), Value::Boolean(true)));
    }
    if tab.side == Side::Right {
        entry.push((SIDE.to_owned(), Value::String("right".to_owned())));
    }
    if let Some(mode) = tab.preview.id() {
        entry.push((SHOWS.to_owned(), Value::String(mode.to_owned())));
    }
    entry
}

/// What the table `tab` keeps of a tab.
pub(super) fn tab_of(tab: &Table) -> TabRecord {
    let number = |name| count_of(toml::get(tab, name));
    TabRecord {
        path: path_of(toml::get(tab, "path")).unwrap_or_default(),
        cursor: number("cursor").unwrap_or(0),
        anchor: number("anchor"),
        first_line: number("first_line").unwrap_or(0),
        first_row: number("first_row").unwrap_or(0),
        choices: Choices {
            language: toml::get(tab, "language")
                .and_then(Value::as_str)
                .and_then(crate::lang::Language::from_id),
            wrap: toml::get(tab, "wrap").and_then(Value::as_bool),
            indentation: level_of(tab),
            as_text: toml::get(tab, AS_TEXT).and_then(Value::as_bool) == Some(true),
        },
        side: match toml::get(tab, SIDE).and_then(Value::as_str) {
            Some("right") => Side::Right,
            _ => Side::Left,
        },
        preview: { toml::get(tab, SHOWS).and_then(Value::as_str) }.map_or_default(Mode::from_id),
    }
}

/// The names of the options in the session, each with its place.
type OptionName = (&'static str, fn(&mut Searches) -> &mut bool);
const OPTION_NAMES: [OptionName; 4] = [
    ("match_case", |searches| &mut searches.options.case),
    ("words", |searches| &mut searches.options.words),
    ("regex", |searches| &mut searches.options.regex),
    ("preserve_case", |searches| &mut searches.preserve_case),
];

/// The names of the remembered texts in the session.
const TEXT_NAMES: [(&str, Kind); 3] = [
    ("queries", Kind::Query),
    ("replacements", Kind::Replacement),
    ("patterns", Kind::Patterns),
];

/// The searches of a folder as a TOML table; empty lists and options that
/// are off are left out.
fn searches_table(searches: &Searches) -> Value {
    let mut table = Table::new();
    if let Some(folder) = &searches.folder {
        table.push(("folder".to_owned(), path_value(folder)));
    }
    for (name, kind) in TEXT_NAMES {
        let texts = searches.texts(kind);
        if !texts.is_empty() {
            let texts = texts.iter().map(|text| Value::String(text.clone()));
            table.push((name.to_owned(), Value::Array(texts.collect())));
        }
    }
    let mut searches = searches.clone();
    for (name, option) in OPTION_NAMES {
        if *option(&mut searches) {
            table.push((name.to_owned(), Value::Boolean(true)));
        }
    }
    Value::Table(table)
}

/// The searches of a folder that `table` keeps.
fn searches_of(table: &Table) -> Searches {
    let mut searches = Searches {
        folder: path_of(toml::get(table, "folder")),
        ..Searches::default()
    };
    for (name, kind) in TEXT_NAMES {
        let texts = list_of(table, name);
        // The one used last comes first, so it is added last.
        for text in texts.iter().rev().filter_map(Value::as_str) {
            searches.add(kind, text);
        }
    }
    for (name, option) in OPTION_NAMES {
        *option(&mut searches) = toml::get(table, name)
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    searches
}

/// A count of the session, if `value` is one.
pub(super) fn count_of(value: Option<&Value>) -> Option<usize> {
    value
        .and_then(Value::as_integer)
        .and_then(|number| usize::try_from(number).ok())
}

/// The level of indentation that the session keeps of `tab`, if there is one.
fn level_of(tab: &Table) -> Option<Level> {
    let size = |name| count_of(toml::get(tab, name)).filter(|size| (1..=WIDEST).contains(size));
    let spaces = size(SPACES).map(Level::Spaces);
    spaces.or_else(|| size(TABS).map(Level::Tab))
}

/// A size of the session in pixels, if `value` is one.
fn size_of(value: Option<&Value>) -> Option<u32> {
    count_of(value).and_then(|pixels| u32::try_from(pixels).ok())
}

/// A path of the session, if `value` is one.
pub(super) fn path_of(value: Option<&Value>) -> Option<PathBuf> {
    value.and_then(Value::as_str).map(PathBuf::from)
}

/// The list `name` of `table`; an empty one without it.
fn list_of<'a>(table: &'a Table, name: &str) -> &'a [Value] {
    let list = toml::get(table, name).and_then(Value::as_array);
    list.unwrap_or_default()
}

/// The tables of that list, and its paths.
fn tables_of<'a>(table: &'a Table, name: &str) -> impl Iterator<Item = &'a Table> {
    list_of(table, name).iter().filter_map(Value::as_table)
}

fn paths_of(table: &Table, name: &str) -> Vec<PathBuf> {
    let paths = list_of(table, name).iter();
    paths.filter_map(|value| path_of(Some(value))).collect()
}

/// What a session file keeps.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Session {
    /// The windows, the one used last first.
    pub(super) windows: Vec<WindowRecord>,
    /// The folders and files opened last.
    pub(super) recent: Vec<PathBuf>,
    /// The commands run last from the palette.
    pub(super) commands: Vec<Command>,
    /// The searches of each folder, that of the last search first.
    pub(super) searches: Vec<Searches>,
    /// The breakpoints of all files.
    pub(super) breakpoints: Breakpoints,
    /// The starts of folders' own files that the user has agreed to.
    pub(super) approved: Vec<String>,
    /// The servers at which the user has signed in.
    pub(super) servers: Vec<Server>,
    /// The folder in which the last clone lies.
    pub(super) clones: Option<PathBuf>,
}

/// What the session file `text` keeps; `None` when it is not a session.
pub(super) fn read_session(text: &str) -> Option<Session> {
    let table = toml::parse(text).ok()?;
    if count_of(toml::get(&table, "version")) != Some(1) {
        return None;
    }
    // A command that this version does not have is left out.
    let commands = { list_of(&table, COMMANDS).iter() }
        .filter_map(|name| commands::of_name(name.as_str()?))
        .take(RECENT)
        .collect();
    let windows = tables_of(&table, "window")
        .map(|window| {
            let numbers = list_of(window, "placement").iter();
            let numbers: Vec<i64> = numbers.filter_map(Value::as_integer).collect();
            let placement = match numbers.as_slice() {
                [x, y, width, height] => Some(Placement {
                    x: i32::try_from(*x).unwrap_or_default(),
                    y: i32::try_from(*y).unwrap_or_default(),
                    width: u32::try_from(*width).unwrap_or_default(),
                    height: u32::try_from(*height).unwrap_or_default(),
                    maximized: toml::get(window, "maximized")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                }),
                _ => None,
            };
            let tabs = tables_of(window, "tab")
                .map(tab_of)
                .filter(|tab| !tab.path.as_os_str().is_empty())
                .collect();
            WindowRecord {
                folder: path_of(toml::get(window, "folder")),
                placement,
                tabs,
                active: count_of(toml::get(window, "active")).unwrap_or(0),
                beside: count_of(toml::get(window, BESIDE)),
                open_folders: paths_of(window, "open_folders"),
                sizes: Sizes {
                    tree: size_of(toml::get(window, TREE_WIDTH)),
                    lower: size_of(toml::get(window, PANEL_HEIGHT)),
                    left: size_of(toml::get(window, LEFT_SHARE)),
                },
                start: {
                    let named = toml::get(window, START).and_then(Value::as_str);
                    let named = named.map(|name| Choice::Named(name.to_owned()));
                    let in_front = toml::get(window, IN_FRONT).and_then(Value::as_bool);
                    named.or_else(|| in_front.filter(|is_on| *is_on).map(|_| Choice::Front))
                },
                message: {
                    let message = toml::get(window, MESSAGE).and_then(Value::as_str);
                    message.unwrap_or_default().to_owned()
                },
                unreached: Unreached::default(),
            }
        })
        .collect();
    let searches = tables_of(&table, "searches").map(searches_of);
    let approved = list_of(&table, APPROVED).iter().filter_map(Value::as_str);
    let servers = list_of(&table, SERVERS).iter().filter_map(Value::as_str);
    Some(Session {
        windows,
        recent: paths_of(&table, "recent"),
        commands,
        searches: searches.take(searches::FOLDERS).collect(),
        breakpoints: Breakpoints::of_tables(tables_of(&table, BREAKPOINTS)),
        approved: approved.map(str::to_owned).collect(),
        servers: servers.filter_map(Server::read).collect(),
        clones: path_of(toml::get(&table, CLONES)),
    })
}

/// The state of the cursors of a tab as the session kept it.
pub(super) fn tab_state(record: &TabRecord) -> ViewState {
    let scroll = Scroll::at(record.first_line, record.first_row);
    ViewState::at(record.cursor, record.anchor, scroll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::PALETTE;

    #[test]
    fn a_session_written_reads_back_the_same() {
        let mut editor = Editor::new(None);
        editor.recent_paths = vec![
            PathBuf::from("C:\\work\\one"),
            PathBuf::from("/tmp/two.txt"),
        ];
        editor.recent_commands = vec![Command::OpenFile, Command::SelectAll];
        let record = WindowRecord {
            message: "Second\n\nWith \"quotes\" and a \\.\n".to_owned(),
            folder: Some(PathBuf::from("C:\\work\\one")),
            placement: Some(Placement {
                x: -8,
                y: 20,
                width: 1200,
                height: 800,
                maximized: true,
            }),
            tabs: vec![
                TabRecord {
                    path: PathBuf::from("C:\\work\\one\\a \"b\".rs"),
                    cursor: 12,
                    anchor: Some(3),
                    first_line: 2,
                    first_row: 130,
                    choices: Choices {
                        language: Some(crate::lang::Language::Markdown),
                        wrap: Some(false),
                        indentation: Some(Level::Spaces(3)),
                        as_text: false,
                    },
                    side: Side::Left,
                    preview: Mode::Preview,
                },
                TabRecord {
                    path: PathBuf::from("C:\\work\\one\\c.rs"),
                    cursor: 0,
                    anchor: None,
                    first_line: 0,
                    first_row: 0,
                    choices: Choices {
                        language: None,
                        wrap: Some(true),
                        indentation: Some(Level::Tab(8)),
                        as_text: false,
                    },
                    side: Side::Left,
                    preview: Mode::Both,
                },
                TabRecord {
                    path: PathBuf::from("C:\\work\\one\\d.txt"),
                    cursor: 1,
                    anchor: None,
                    first_line: 0,
                    first_row: 0,
                    choices: Choices::default(),
                    side: Side::Right,
                    preview: Mode::Text,
                },
            ],
            active: 1,
            beside: Some(2),
            open_folders: vec![PathBuf::from("C:\\work\\one\\src")],
            sizes: Sizes {
                tree: Some(301),
                lower: None,
                left: Some(5432),
            },
            start: Some(Choice::Named("npm run dev".to_owned())),
            unreached: Unreached::default(),
        };
        editor.windows = vec![(1, record.clone()), (2, WindowRecord::default())];
        let mut searches = Searches {
            folder: Some(PathBuf::from("C:\\work\\one")),
            preserve_case: true,
            ..Searches::default()
        };
        searches.options.regex = true;
        for text in ["a\nb\t\"q\" \\d+", "für 'x' = [1]", "#"] {
            searches.add(Kind::Query, text);
            searches.add(Kind::Replacement, text);
        }
        searches.add(Kind::Patterns, "*.rs, !/src/");
        let mut other = Searches::default();
        other.options.case = true;
        other.options.words = true;
        other.add(Kind::Query, "one");
        editor.searches = vec![searches, other];
        let points = "[[breakpoints]]\npath = \"/work/a.py\"\nlines = [3, 17]\n";
        let session = read_session(&format!("version = 1\n{points}")).expect("a session");
        editor.breakpoints = session.breakpoints;
        editor.approved = vec!["/work\nnpm run \"dev\"".to_owned()];
        let kept = "GitLab example.org:8443/git mara lund\tversion=17.6\tlast_day=2027-03-12";
        editor.servers = vec![Server::read(kept).expect("a server")];
        editor.clones = Some(PathBuf::from("/work/clones"));
        let text = editor.session_text();
        assert!(text.contains(points), "{text}");
        assert!(text.starts_with("# The session of Bracefly"));
        assert_eq!(
            read_session(&text).expect("a session"),
            Session {
                windows: vec![record, WindowRecord::default()],
                recent: editor.recent_paths,
                commands: editor.recent_commands,
                searches: editor.searches,
                breakpoints: editor.breakpoints,
                approved: editor.approved,
                servers: editor.servers,
                clones: editor.clones,
            }
        );
        // A line that says something else is none.
        for line in ["", "GitHub", "GitHub a.ch", "Other a.ch b", "GitHub a:b c"] {
            assert_eq!(Server::read(line), None, "{line}");
        }
        // A level wider than the settings allow is none.
        for (key, level) in [
            ("spaces = 16", Some(Level::Spaces(16))),
            ("spaces = 17", None),
            ("tabs = 0", None),
            ("tabs = 1", Some(Level::Tab(1))),
            ("tabs = \"4\"", None),
        ] {
            let text = format!("version = 1\n[[window]]\n[[window.tab]]\npath = \"a\"\n{key}\n");
            let session = read_session(&text).expect("a session");
            let tab = &session.windows[0].tabs[0];
            assert_eq!(tab.choices.indentation, level, "{key}");
        }
        // A command that is gone is left out, and more than ten are.
        let names = PALETTE.iter().map(|entry| entry.english);
        let names: Vec<String> = ["Fold", "1"]
            .into_iter()
            .chain(names)
            .map(|name| format!("\"{name}\""))
            .collect();
        let text = format!("version = 1\ncommands = [2, {}]\n", names.join(", "));
        let session = read_session(&text).expect("a session");
        let first = PALETTE.iter().take(10).map(|entry| entry.command);
        assert_eq!(session.commands, first.collect::<Vec<_>>());
        // Something else is no session.
        assert!(read_session("version = 2\n").is_none());
        assert!(read_session("not toml").is_none());
    }

    /// The file lies where every program of the user can write.
    #[test]
    fn a_damaged_session_is_read_soon() {
        let sample = "version = 1\nrecent = [\"a.txt\"]\napproved = [\"git in\\na\\nb\"]\n\n[[window]]\nfolder = 'C:\\a'\n\
                      placement = [1, 2, 300, 400]\nactive = 1\n\n[[window.tab]]\npath = 'a.txt'\ncursor = 7\n\
                      first_line = 2\nbreakpoints = [1, 2]\n";
        crate::testing::outlives(&[sample], 0x5E55, |text| {
            let _ = read_session(&String::from_utf8_lossy(text)).is_some();
        });
    }
}
