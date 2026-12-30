//! About Bracefly, the last section of the settings: the name and the version,
//! what is known of the program, of the computer and of how both do at the moment,
//! where the editor keeps what, what goes over the network, and whose work is in
//! it.
//!
//! The facts are those of the last time that somebody asked for them, which is with
//! the first event after a second while the section shows.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::content::Writer;
use super::{Page, Part, Row, Target, Workspace};
use crate::access::{self, Role};
use crate::commands;
use crate::facts::{self, Known};
use crate::frame::Rect;
use crate::icons::Icon;
use crate::lang;
use crate::settings::{Group, Section};
use crate::ui::{Command, Event, Language, Platform};
use crate::workspace::controls::Control;
use crate::workspace::sheet::Style;
use crate::workspace::slot::Slot;

/// The side of the icon at the top, the one where there is little room for the name
/// beside it, which is below this width, and the room behind it.
const LOGO: f32 = 72.0;
const SMALL_LOGO: f32 = 44.0;
const LITTLE: f32 = 280.0;
const BEHIND: f32 = 20.0;
/// The room below the top, between two cards beside each other, and the width below
/// which they stand one below the other.
const BELOW: f32 = 18.0;
const BETWEEN: f32 = 14.0;
const NARROW: f32 = 560.0;
/// The room at the sides of a card with facts, above and below them, between their
/// heading and the first one, and between two.
const SIDE: f32 = 16.0;
const ABOVE: f32 = 12.0;
const HEADING: f32 = 7.0;
const GAP: f32 = 4.0;
/// The height of a row with the name of somebody else's work.
const WORK: f32 = 40.0;
/// How long facts count until they are asked for again.
const FRESH: Duration = Duration::from_secs(1);

/// Something that the editor keeps in a folder of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// The settings file, which opens in a tab.
    Settings,
    /// The languages, formatters and debuggers that the user describes.
    Own,
    /// The session, and texts that are not saved.
    Session,
    /// What files had before.
    History,
    /// The program itself.
    Program,
}

/// What the page knows for this section.
#[derive(Debug, Default)]
pub(super) struct About {
    known: Known,
    /// The languages with colours, the formatters, the debuggers and the commands.
    counts: [usize; 4],
    places: Vec<(Place, PathBuf)>,
    /// The bytes of the local history, and the thread that counts them.
    history: Option<u64>,
    count: Option<Slot<u64>>,
    /// When the facts were asked for; `None` while the section does not show.
    asked: Option<Instant>,
    /// Whether they went into the clipboard since then.
    is_copied: bool,
    /// What there is to say of updates, and whether one lies ready; `None` in a build
    /// that looks for none.
    updates: Option<(String, bool)>,
}

/// The names of the facts and what they are, for a card with `heading`.
struct Facts {
    heading: Cow<'static, str>,
    rows: Vec<(Cow<'static, str>, String)>,
}

impl About {
    /// Has the facts be those of the moment `asked`.
    #[cfg(test)]
    pub(super) const fn asked_at(&mut self, asked: Instant) {
        self.asked = Some(asked);
    }

    /// All that is known, in four cards.
    fn cards(&self, language: Language) -> [Facts; 4] {
        let pick = |english: &'static str, german: &'static str| language.pick(english, german);
        let known = &self.known;
        let compiler = known.build.compiler;
        let program = [
            (pick("Version", "Version"), known.version()),
            (pick("Build date", "Erstellt am"), known.day(language)),
            (
                pick("Built with", "Erstellt mit"),
                if compiler.is_empty() {
                    String::new()
                } else {
                    format!("Rust {compiler}")
                },
            ),
            (
                pick("Size", "Größe"),
                known
                    .size
                    .map_or(String::new(), |bytes| facts::amount(bytes, language)),
            ),
            (
                pick("Updates", "Updates"),
                { self.updates.as_ref() }.map_or(String::new(), |(text, _)| text.clone()),
            ),
        ];
        let computer = [
            (pick("System", "System"), known.system.clone()),
            (pick("Processor", "Prozessor"), facts::processor(language)),
            (pick("Graphics", "Grafik"), known.facts.graphics.clone()),
            (pick("Screen", "Bildschirm"), known.screen(language)),
        ];
        let memory = known.facts.memory;
        let running = known.facts.running;
        let open = {
            let count = |count: usize, one: [&'static str; 2], more: [&'static str; 2]| {
                let [english, german] = if count == 1 { one } else { more };
                format!("{count} {}", language.pick(english, german))
            };
            let windows = count(known.windows, ["window", "Fenster"], ["windows", "Fenster"]);
            let files = count(known.tabs, ["file", "Datei"], ["files", "Dateien"]);
            format!("{windows}, {files}")
        };
        let now = [
            (pick("Startup time", "Startzeit"), known.first_frame()),
            (
                pick("Memory usage", "Speicherbelegung"),
                memory.map_or(String::new(), |bytes| facts::amount(bytes, language)),
            ),
            (pick("Open", "Geöffnet"), open),
            (
                pick("Uptime", "Laufzeit"),
                running.map_or(String::new(), |time| facts::span(time, language)),
            ),
        ];
        let [colours, formatters, debuggers, commands] = self.counts.map(|own| own.to_string());
        let knows = [
            (pick("Languages", "Sprachen"), colours),
            (pick("Formatters", "Formatierer"), formatters),
            (pick("Debuggers", "Debugger"), debuggers),
            (pick("Commands", "Befehle"), commands),
        ];
        [
            (pick("Program", "Programm"), Vec::from(program)),
            (pick("Computer", "Computer"), computer.into()),
            (pick("Status", "Status"), now.into()),
            (pick("Features", "Funktionsumfang"), knows.into()),
        ]
        .map(|(heading, rows)| Facts {
            heading,
            // What nobody knows has no row.
            rows: { rows.into_iter() }
                .filter(|(_, text)| !text.is_empty())
                .collect(),
        })
    }

    /// The name of `place`.
    fn name_of(&self, place: Place, language: Language) -> String {
        let (english, german) = match place {
            Place::Settings => ("Settings", "Einstellungen"),
            Place::Own => (
                "Custom languages, formatters and debuggers",
                "Eigene Sprachen, Formatierer und Debugger",
            ),
            Place::Session => (
                "Session and unsaved changes",
                "Sitzung und ungespeicherte Änderungen",
            ),
            Place::History => ("Local history", "Lokaler Verlauf"),
            Place::Program => ("Program", "Programm"),
        };
        let name = language.pick(english, german);
        match self.history.filter(|_| place == Place::History) {
            Some(bytes) => format!("{name}, {}", facts::amount(bytes, language)),
            None => name.into_owned(),
        }
    }
}

/// The folder that holds `program`. On macOS that is the one with its bundle, which
/// the Finder shows as one file.
fn home_of(program: &Path) -> Option<&Path> {
    let folder = program.parent()?;
    if folder.ends_with("Contents/MacOS") {
        folder.ancestors().nth(3)
    } else {
        Some(folder)
    }
}

/// The work of others in the program, with the license that it is under.
fn works(language: Language) -> Vec<(Cow<'static, str>, &'static str)> {
    let bindings = if cfg!(target_os = "macos") {
        language.pick("objc2 by Mads Marquart", "objc2 von Mads Marquart")
    } else {
        language.pick("windows-rs by Microsoft", "windows-rs von Microsoft")
    };
    let mut works = vec![
        (
            Cow::Borrowed("Unicode Character Database"),
            "Unicode License v3",
        ),
        (bindings, "MIT"),
        (
            language.pick(
                "The Rust standard library and its components",
                "Die Standardbibliothek von Rust und ihre Bestandteile",
            ),
            "MIT",
        ),
    ];
    if cfg!(target_os = "macos") {
        let font = language.pick("Cascadia Code by Microsoft", "Cascadia Code von Microsoft");
        works.push((font, "SIL Open Font License 1.1"));
    }
    works
}

impl Writer<'_> {
    pub(super) fn about(&mut self) {
        self.hello();
        self.fact_cards();
        self.updates();
        self.places();
        self.promise();
        self.works();
    }

    /// What becomes of a newer version, which only a build for a release can set.
    fn updates(&mut self) {
        if self.around.has_updates {
            let mut card = self.card("");
            self.settings_of(Group::About, &mut card);
            self.top = self.sheet.end(&card);
        }
    }

    /// The icon, the name and the version, and beside them, or below where there is
    /// little room, the buttons.
    fn hello(&mut self) {
        let language = self.around.language;
        let palette = self.sheet.palette;
        let (left, width) = (self.left, self.width);
        let size = if width < self.sheet.px(LITTLE) {
            SMALL_LOGO
        } else {
            LOGO
        };
        let side = self.sheet.px(size);
        let logo = Rect {
            x: left,
            y: self.top,
            width: side,
            height: side,
        };
        self.sheet.icon(logo, Icon::Logo, size, palette.name);
        let copied = if self.page.about.is_copied {
            language.pick("Copied", "Kopiert")
        } else {
            language.pick("Copy Details", "Details kopieren")
        };
        let name = |command| commands::name(command, language).unwrap_or_default();
        let button = |command| Target::Row(Row::Command(command), Part::Main);
        let plain = |command, text| {
            let target = button(command);
            (command, Control::Button { text, target })
        };
        let first = |command, text| {
            let target = button(command);
            (command, Control::First { text, target })
        };
        let (copy, news) = (Command::CopyFacts, Command::WhatIsNew);
        // A new version that lies ready is what the page is opened for then.
        let buttons = match &self.page.about.updates {
            None => vec![first(copy, copied), plain(news, name(news))],
            Some((_, is_ready)) => {
                let own = if *is_ready {
                    first(Command::InstallUpdate, name(Command::InstallUpdate))
                } else {
                    let look = Command::CheckForUpdates;
                    first(look, name(look))
                };
                vec![own, plain(copy, copied), plain(news, name(news))]
            }
        };
        let gap = self.sheet.px(8.0);
        let taken: f32 = buttons
            .iter()
            .map(|(_, own)| own.width(&self.sheet) + gap)
            .sum();
        let x = left + side + self.sheet.px(BEHIND);
        let is_beside = width >= self.sheet.px(NARROW);
        let room = if is_beside { width - taken } else { width } - (x - left);
        let (name, line) = (
            self.sheet.px(Style::NAME.line),
            self.sheet.px(Style::PLAIN.line),
        );
        let top = self.top + ((side - name - line) / 2.0).round();
        let title = Rect {
            x,
            y: top,
            width: room.max(0.0),
            height: name,
        };
        self.sheet
            .write("Bracefly", Style::NAME, x, title, palette.name);
        self.sheet.tell(title, || {
            access::Part::new(Role::Heading, "Bracefly", title).deep(0)
        });
        let what = language.pick(
            "Text editor for Windows and macOS",
            "Texteditor für Windows und macOS",
        );
        let below = Rect {
            y: top + name,
            height: line,
            ..title
        };
        self.sheet.write(&what, Style::PLAIN, x, below, palette.dim);
        self.sheet.say(&what, below);
        let height = buttons[0].1.height(&self.sheet);
        let (mut x, mut y) = if is_beside {
            let top = self.top + (side - height) / 2.0;
            (left + width - taken + gap, top.round())
        } else {
            (left, self.top + side + gap)
        };
        for (command, control) in buttons {
            let own = control.width(&self.sheet);
            // One that has no room beside the one before it stands below that one.
            if x > left && x + own > left + width + 1.0 {
                (x, y) = (left, y + height + gap);
            }
            let own = Rect {
                x,
                y,
                width: own,
                height,
            };
            control.draw(&mut self.sheet, own);
            let row = Row::Command(command);
            if self.sheet.viewport.describes {
                let has_keys = self.has_ring(row);
                let part = control.described(&self.sheet, own, ("", ""));
                self.sheet.tell(own, || part.focused(has_keys));
            }
            self.sheet.stop(Target::Row(row, Part::Itself), own);
            if self.has_ring(row) {
                self.sheet.ring(own, control.corner());
            }
            x += own.width + gap;
        }
        self.top = (self.top + side).max(y + height) + self.sheet.px(BELOW);
    }

    /// The cards with facts, two beside each other where there is room.
    fn fact_cards(&mut self) {
        let cards = self.page.about.cards(self.around.language);
        let between = self.sheet.px(BETWEEN);
        let beside = usize::from(self.width >= self.sheet.px(NARROW)) + 1;
        #[expect(clippy::cast_precision_loss, reason = "one or two")]
        let width = ((self.width - between * (beside - 1) as f32) / beside as f32).floor();
        for row in cards.chunks(beside) {
            let heights = row.iter().map(|card| self.height_of(card, width));
            let height = heights.fold(0.0, f32::max);
            for (place, card) in row.iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "one or two")]
                let left = self.left + place as f32 * (width + between);
                self.fact_card(card, (left, self.top), (width, height));
            }
            self.top += height + between;
        }
        // The heading of the next card has room of its own above it.
        self.top -= between;
    }

    /// The rows that the text of a fact takes beside its name.
    fn lines_of<'t>(&self, name: &str, text: &'t str, width: f32) -> Vec<Cow<'t, str>> {
        let inner = 2.0f32.mul_add(-self.sheet.px(SIDE), width);
        let taken = self.sheet.width(name, Style::PLAIN) + self.sheet.px(SIDE);
        self.sheet
            .rows_of(text, Style::PLAIN, (inner - taken).max(1.0))
    }

    /// The height of a card of this width.
    fn height_of(&self, card: &Facts, width: f32) -> f32 {
        let line = self.sheet.px(Style::PLAIN.line);
        let rows = card.rows.iter().map(|(name, text)| {
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let lines = self.lines_of(name, text, width).len() as f32;
            lines.mul_add(line, self.sheet.px(GAP))
        });
        let above = self.sheet.px(ABOVE);
        let heading = self.sheet.px(Style::HEADING.line) + self.sheet.px(HEADING);
        2.0f32.mul_add(above, heading) + rows.sum::<f32>()
    }

    fn fact_card(&mut self, facts: &Facts, at: (f32, f32), (width, height): (f32, f32)) {
        let palette = self.sheet.palette;
        let mut card = self.sheet.card(at, width);
        let area = self.sheet.next_row(&mut card, height);
        let (side, line) = (self.sheet.px(SIDE), self.sheet.px(Style::PLAIN.line));
        let inner = Rect {
            x: area.x + side,
            y: area.y + self.sheet.px(ABOVE),
            width: 2.0f32.mul_add(-side, area.width),
            height: self.sheet.px(Style::HEADING.line),
        };
        self.sheet
            .write(&facts.heading, Style::HEADING, inner.x, inner, palette.name);
        self.sheet.tell(area, || {
            let rows = facts.rows.iter().map(|(name, text)| {
                access::Part::new(Role::Label, name.as_ref(), area).valued(text.as_str())
            });
            let own = access::Part::new(Role::Group, facts.heading.as_ref(), area);
            own.keyed(&facts.heading).with(rows)
        });
        let mut top = inner.y + inner.height + self.sheet.px(HEADING);
        for (name, text) in &facts.rows {
            let mut own = Rect {
                y: top,
                height: line,
                ..inner
            };
            self.sheet
                .write(name, Style::PLAIN, own.x, own, palette.dim);
            for part in self.lines_of(name, text, width) {
                // It ends at the right edge, and rounding is to cut nothing of it.
                let x = inner.x + inner.width - self.sheet.width(&part, Style::PLAIN);
                let whole = Rect {
                    width: own.width + self.sheet.px(2.0),
                    ..own
                };
                self.sheet
                    .write(&part, Style::PLAIN, x.floor(), whole, palette.name);
                own.y += line;
            }
            top = own.y + self.sheet.px(GAP);
        }
        self.sheet.end(&card);
    }

    /// Where the editor keeps what, each with a button that shows it.
    fn places(&mut self) {
        let language = self.around.language;
        let page = self.page;
        if page.about.places.is_empty() {
            return;
        }
        let mut card = self.card(&language.pick("File locations", "Speicherorte"));
        for (index, (place, path)) in page.about.places.iter().enumerate() {
            let (row, text) = if *place == Place::Settings {
                let text = language.pick("Open", "Öffnen");
                (Row::Command(Command::OpenSettingsFile), text)
            } else {
                (Row::Folder(index), language.pick("Show", "Anzeigen"))
            };
            let name = Cow::Owned(page.about.name_of(*place, language));
            let mut row = self.with_button(row, [name, path.to_string_lossy(), text]);
            row.is_path = true;
            self.sheet.row(&mut card, &row);
        }
        self.top = self.sheet.end(&card);
    }

    /// What goes over the network, and that nobody is told anything.
    fn promise(&mut self) {
        let language = self.around.language;
        let palette = self.sheet.palette;
        let text = if self.page.about.updates.is_some() {
            language.pick(
                "Bracefly collects no usage data and sends no crash reports. Network connections \
                 are only made to check for updates, by commands in the Git menu, and to list \
                 pull and merge requests on servers with an account.",
                "Bracefly erfasst keine Nutzungsdaten und sendet keine Absturzberichte. \
                 Netzwerkverbindungen entstehen nur für die Suche nach Updates, durch Befehle im \
                 Menü Git und für Pull und Merge Requests auf Servern mit angemeldetem Konto.",
            )
        } else {
            language.pick(
                "Bracefly collects no usage data and sends no crash reports. Network connections \
                 are only made by commands in the Git menu, and to list pull and merge requests \
                 on servers with an account.",
                "Bracefly erfasst keine Nutzungsdaten und sendet keine Absturzberichte. \
                 Netzwerkverbindungen entstehen nur durch Befehle im Menü Git und für Pull und \
                 Merge Requests auf Servern mit angemeldetem Konto.",
            )
        };
        let mut card = self.card("");
        let (side, icon) = (self.sheet.px(SIDE), self.sheet.px(18.0));
        let before = side + icon + self.sheet.px(12.0);
        let room = (card.width() - before - side).max(1.0);
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = self.sheet.rows_of(&text, Style::PLAIN, room).len() as f32;
        let above = self.sheet.px(13.0);
        let line = self.sheet.px(Style::PLAIN.line);
        let area = self
            .sheet
            .next_row(&mut card, rows.mul_add(line, 2.0 * above));
        let mark = Rect {
            x: area.x + side,
            y: area.y + above,
            width: icon,
            height: line,
        };
        self.sheet.icon(mark, Icon::Shield, 18.0, palette.start);
        let at = (area.x + before, area.y + above);
        self.sheet
            .write_rows(&text, Style::PLAIN, at, room, palette.name);
        self.sheet.say(&text, area);
        self.top = self.sheet.end(&card);
    }

    /// Whose work is in the program, and the button that shows all licenses.
    fn works(&mut self) {
        let language = self.around.language;
        let palette = self.sheet.palette;
        let mut card =
            self.card(&language.pick("Third-party components", "Komponenten von Drittanbietern"));
        let side = self.sheet.px(SIDE);
        for (name, license) in works(language) {
            let height = self.sheet.px(WORK);
            let area = self.sheet.next_row(&mut card, height);
            let width = self.sheet.width(license, Style::PLAIN).ceil();
            let x = area.x + area.width - side - width;
            let whole = Rect {
                width: area.width - side + self.sheet.px(2.0),
                ..area
            };
            self.sheet
                .write(license, Style::PLAIN, x, whole, palette.dim);
            let own = Rect {
                width: (x - side - area.x).max(0.0),
                ..area
            };
            self.sheet
                .write(&name, Style::PLAIN, area.x + side, own, palette.name);
            self.sheet.tell(area, || {
                access::Part::new(Role::Label, name.as_ref(), area).valued(license)
            });
        }
        let name = language.pick(
            "The full license texts open in a separate tab.",
            "Die vollständigen Lizenztexte werden in einem eigenen Tab angezeigt.",
        );
        let text = commands::name(Command::Licenses, language).unwrap_or_default();
        let row = Row::Command(Command::Licenses);
        let row = self.with_button(row, [name, Cow::Borrowed(""), text]);
        self.sheet.row(&mut card, &row);
        self.top = self.sheet.end(&card);
    }
}

impl Page {
    /// Whether it shows what there is to say of the program.
    fn shows_facts(&self) -> bool {
        self.section == Section::About && self.find.is_empty()
    }
}

impl Workspace {
    /// About Bracefly: goes to the last section of the settings.
    pub(in crate::workspace) fn open_about(&mut self, platform: &mut dyn Platform) -> bool {
        self.open_settings(platform);
        if let Some(page) = self.page_mut() {
            page.typed = None;
            page.focus = super::Focus::Sections;
            page.show(Section::About);
        }
        true
    }

    /// Asks for what there is to say of the program while its section shows; runs
    /// after every event. Returns whether the page changed.
    pub(in crate::workspace) fn follow_facts(
        &mut self,
        scale: f32,
        platform: &mut dyn Platform,
    ) -> bool {
        let updates = {
            let editor = self.editor.borrow();
            let text = editor.update_text(self.language);
            text.map(|text| (text, editor.has_ready_update()))
        };
        let Some(page) = self.settings_tab() else {
            return false;
        };
        if !page.shows_facts() {
            (page.about.asked, page.about.is_copied) = (None, false);
            return false;
        }
        let own = &mut page.about;
        // Whoever changed that has the window drawn as well.
        own.updates = updates;
        let mut changed = false;
        if let Some(bytes) = own.count.as_ref().and_then(Slot::take) {
            changed |= own.history != Some(bytes);
            (own.history, own.count) = (Some(bytes), None);
        }
        let is_first = own.asked.is_none();
        if own.asked.is_some_and(|asked| asked.elapsed() < FRESH) {
            return changed;
        }
        let known = self.known_facts(scale, platform);
        let counts = self.counts();
        let places = self.places_of_the_editor();
        let chronicle = self.editor.borrow().chronicle.clone();
        let Some(page) = self.settings_tab() else {
            return changed;
        };
        let own = &mut page.about;
        own.asked = Some(Instant::now());
        changed |= (&own.known, own.counts, &own.places) != (&known, counts, &places);
        (own.known, own.counts, own.places) = (known, counts, places);
        if is_first {
            own.count = Some(Slot::of(Event::Counted, platform, move || {
                chronicle.counted()
            }));
        }
        changed
    }

    /// How much of everything the editor knows.
    fn counts(&self) -> [usize; 4] {
        let editor = self.editor.borrow();
        let (own, built_in) = editor.settings.formatters();
        let colours = lang::offered();
        let colours = colours.iter().filter(|language| language.has_lexer());
        [
            colours.count(),
            own.len() + built_in.len(),
            editor.settings.debuggers().len(),
            commands::PALETTE.len(),
        ]
    }

    /// Where the editor keeps what, as far as it does.
    fn places_of_the_editor(&self) -> Vec<(Place, PathBuf)> {
        let editor = self.editor.borrow();
        let folder = |path: Option<&Path>| path.and_then(Path::parent).map(Path::to_path_buf);
        let settings = editor.settings.path();
        let program = std::env::current_exe().ok();
        let program = program.as_deref().and_then(home_of);
        let places = [
            (Place::Settings, settings.map(Path::to_path_buf)),
            (Place::Own, folder(settings)),
            (Place::Session, folder(editor.session())),
            (
                Place::History,
                editor.chronicle.folder().map(Path::to_path_buf),
            ),
            (Place::Program, program.map(Path::to_path_buf)),
        ];
        let places = places.into_iter();
        places
            .filter_map(|(place, path)| Some((place, path?)))
            .collect()
    }

    /// Notes that the facts went into the clipboard, which the button says.
    pub(in crate::workspace) fn facts_copied(&mut self, is_copied: bool) {
        if let Some(page) = self.settings_tab() {
            page.about.is_copied = is_copied && page.shows_facts();
        }
    }

    /// Shows the folder at `index` of the section; returns whether anything changed.
    pub(super) fn show_folder_of(&self, index: usize, platform: &mut dyn Platform) -> bool {
        let places = self.page().map(|page| page.about.places.as_slice());
        let Some((_, path)) = places.unwrap_or_default().get(index) else {
            return false;
        };
        // One that nothing was kept in yet is not there, but the one above it is.
        let mut there = path.ancestors().filter(|folder| folder.is_dir());
        let Some(folder) = there.next() else {
            return false;
        };
        if let Err(error) = platform.show_folder(folder) {
            let failed = self.language.pick(
                "The folder could not be opened:",
                "Der Ordner konnte nicht geöffnet werden:",
            );
            platform.show_error(&error.after(&failed, self.language));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, home_of};

    #[test]
    fn a_program_is_in_the_folder_that_shows_it() {
        let home = |program| home_of(Path::new(program)).map(Path::to_path_buf);
        for (program, folder) in [
            (
                "/Applications/Bracefly.app/Contents/MacOS/bracefly",
                "/Applications",
            ),
            ("/opt/tools/bracefly", "/opt/tools"),
            ("/opt/tools/MacOS/bracefly", "/opt/tools/MacOS"),
            ("/Applications/Contents/bracefly", "/Applications/Contents"),
        ] {
            assert_eq!(home(program).as_deref(), Some(Path::new(folder)));
        }
        assert_eq!(home(""), None);
    }
}
