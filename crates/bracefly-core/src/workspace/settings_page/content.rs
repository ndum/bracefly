//! What stands on the page of the settings, and where: the list of the sections
//! with the search above it, and beside it the cards of the chosen section or of
//! what the search finds.

use std::borrow::Cow;

use super::sample;
use super::shortcuts::{Query, found_commands};
use super::{Around, BACK, Focus, Page, Part, Row, Target};
use crate::access::{self, Role};
use crate::commands;
use crate::fonts::CODE_FONT;
use crate::frame::{Layer, Quad, Rect, TextFont, Viewport};
use crate::icons::Icon;
use crate::scroll::count;
use crate::settings::{Edit, Group, SETTINGS, Section, Setting, Settings};
use crate::theme::schemes;
use crate::ui::{Command, Language};
use crate::workspace::controls::{Control, Typed, text_in};
use crate::workspace::fields::{TextPlaces, contains};
use crate::workspace::input::Input;
use crate::workspace::page::Way;
use crate::workspace::sheet::{self, Card, Sheet, Style};
use crate::workspace::title;

/// The width of the page below which the sections show as their icons alone, in
/// pixels at 100 % for letters of 13 pixels, as all measures here.
const NARROW: f32 = 640.0;
/// The width of the list of the sections and of its icons alone, the room at its
/// sides and above it, and the height of a section with the gap to the next one.
const LIST: (f32, f32) = (216.0, 52.0);
const SIDE: (f32, f32) = (10.0, 8.0);
const ABOVE: f32 = 12.0;
const SECTION: f32 = 34.0;
const NEXT: f32 = 36.0;
/// The side of an icon.
const ICON: f32 = 17.0;
/// The height of the search, and what is free below it.
const FIND: f32 = 32.0;
const BELOW_FIND: f32 = 10.0;
/// The room beside the rows, above and below them, where there is room and in a
/// narrow page, and the most that they take.
const ROWS: [(f32, f32, f32); 2] = [(34.0, 22.0, 40.0), (16.0, 18.0, 32.0)];
const WIDEST: f32 = 760.0;
/// A line of the page, by which it scrolls.
const LINE: f32 = 20.0;
/// What stays in sight above and below the chosen row.
const MARGINS: (f32, f32) = (56.0, 16.0);

/// `number` with a thin space between its thousands, where it has more than four
/// digits.
fn grouped(number: &str) -> String {
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    if digits < 5 {
        return number.to_owned();
    }
    let mut grouped = String::with_capacity(number.len() + 3);
    for (at, character) in number.char_indices() {
        if at > 0 && at < digits && (digits - at).is_multiple_of(3) {
            grouped.push('\u{A0}');
        }
        grouped.push(character);
    }
    grouped
}

/// What the page says about a font that the settings name, in `language`;
/// nothing when the text shows in it.
fn font_note(font: TextFont, language: Language) -> String {
    let shown = CODE_FONT;
    let (english, german) = match font {
        TextFont::Chosen => return String::new(),
        TextFont::Missing => (
            format!("Not installed. {shown} is used instead."),
            format!("Nicht installiert. Stattdessen wird {shown} verwendet."),
        ),
        TextFont::Uneven => (
            format!("Proportional font. {shown} is used instead."),
            format!("Proportionale Schriftart. Stattdessen wird {shown} verwendet."),
        ),
    };
    language.pick(&english, &german).into_owned()
}

/// Whether every word of `query`, which are in small letters, is in `text`.
fn has_all(query: &[String], text: &str) -> bool {
    let text = text.to_lowercase();
    query.iter().all(|word| text.contains(word.as_str()))
}

/// `count` with the word for one or for more of what is counted, in English and in
/// German.
pub(super) fn counted(count: usize, one: [&str; 2], more: [&str; 2], language: Language) -> String {
    let [english, german] = if count == 1 { one } else { more };
    format!("{count} {}", language.pick(english, german))
}

/// The commands that run by a button on the page, each with the group of settings
/// that its row stands in.
const BUTTONS: [(Group, Command); 10] = [
    (Group::History, Command::DeleteHistory),
    (Group::Accounts, Command::SignIn),
    (Group::Own, Command::EditRuns),
    (Group::Own, Command::AddLanguage),
    (Group::Own, Command::AddFormatter),
    (Group::Own, Command::AddDebugger),
    (Group::About, Command::CheckForUpdates),
    (Group::About, Command::CopyFacts),
    (Group::About, Command::WhatIsNew),
    (Group::About, Command::Licenses),
];

/// The name of the row of `command`, what it says, and the text on its button.
fn button(command: Command, language: Language) -> [Cow<'static, str>; 3] {
    let texts = match command {
        Command::DeleteHistory => [
            ("Stored versions", "Gespeicherte Versionen"),
            (
                "Deletes the local history of all files",
                "Löscht den lokalen Verlauf aller Dateien",
            ),
            ("Delete History…", "Verlauf löschen …"),
        ],
        Command::SignIn => [
            ("Add account", "Konto hinzufügen"),
            (
                "GitHub, GitLab, or your own server with GitLab or GitHub Enterprise. Git stores \
                 the credentials.",
                "GitHub, GitLab oder ein eigener Server mit GitLab oder GitHub Enterprise. Git \
                 speichert die Anmeldedaten.",
            ),
            ("Sign In…", "Anmelden …"),
        ],
        Command::EditRuns => [
            ("Run configurations", "Startkonfigurationen"),
            (
                "Commands, arguments and environment variables for this folder, stored in \
                 .bracefly/run.toml",
                "Befehle, Argumente und Umgebungsvariablen für diesen Ordner, gespeichert in \
                 .bracefly/run.toml",
            ),
            ("Edit…", "Bearbeiten …"),
        ],
        Command::AddLanguage => [
            ("Custom language", "Eigene Sprache"),
            (
                "Keywords, comments and brackets for syntax highlighting, defined in a TOML file",
                "Schlüsselwörter, Kommentare und Klammern für die Syntaxhervorhebung, definiert \
                 in einer TOML-Datei",
            ),
            ("Add…", "Hinzufügen …"),
        ],
        Command::AddFormatter => [
            ("Custom formatter", "Eigener Formatierer"),
            (
                "A command that formats files in certain languages, defined in a TOML file",
                "Ein Befehl, der Dateien bestimmter Sprachen formatiert, definiert in einer \
                 TOML-Datei",
            ),
            ("Add…", "Hinzufügen …"),
        ],
        Command::AddDebugger => [
            ("Custom debugger", "Eigener Debugger"),
            (
                "Any debugger that supports the Debug Adapter Protocol, defined in a TOML file",
                "Jeder Debugger, der das Debug Adapter Protocol unterstützt, definiert in einer \
                 TOML-Datei",
            ),
            ("Add…", "Hinzufügen …"),
        ],
        Command::CheckForUpdates => [
            ("Check for updates", "Nach Updates suchen"),
            (
                "Looks for a new version of Bracefly",
                "Sucht nach einer neuen Version von Bracefly",
            ),
            ("Check", "Suchen"),
        ],
        Command::CopyFacts => [
            ("System information", "Systeminformationen"),
            (
                "Version, system and graphics for a bug report, without personal data",
                "Version, System und Grafik für einen Fehlerbericht, ohne persönliche Daten",
            ),
            ("Copy", "Kopieren"),
        ],
        Command::WhatIsNew => [
            ("What’s new", "Neuerungen"),
            ("Changes in each version", "Änderungen in jeder Version"),
            ("Show", "Anzeigen"),
        ],
        Command::Licenses => [
            ("Licenses", "Lizenzen"),
            (
                "Licenses of the third-party components",
                "Lizenzen der Komponenten von Drittanbietern",
            ),
            ("Show", "Anzeigen"),
        ],
        _ => [("", ""); 3],
    };
    texts.map(|(english, german)| language.pick(english, german))
}

/// The page as it lies in its part of the window.
pub(super) struct Laid<'a> {
    sections: Sheet<'a, Target>,
    rows: Sheet<'a, Target>,
    /// Where the sections and the rows lie, and how high both are.
    areas: [Rect; 2],
    totals: [f32; 2],
    /// The line below the tabs and the one between both parts.
    rules: [Rect; 2],
}

/// What writes the rows from the top down.
pub(super) struct Writer<'a> {
    pub(super) page: &'a Page,
    pub(super) around: &'a Around,
    pub(super) sheet: Sheet<'a, Target>,
    /// Where the rows begin at the left, how wide they are, and where the next one
    /// comes.
    pub(super) left: f32,
    pub(super) width: f32,
    pub(super) top: f32,
}

impl<'a> Laid<'a> {
    pub(super) fn new(
        page: &'a Page,
        view: &'a Viewport,
        around: &'a Around,
        is_drawn: bool,
    ) -> Self {
        let whole = view.area();
        let over = around.over;
        let sheet = |clip| Sheet::new(view, clip, is_drawn, over);
        let measure = sheet(whole);
        let (px, thin) = (|pixels| measure.px(pixels), measure.thin());
        let is_narrow = whole.width < px(NARROW);
        let list = px(if is_narrow { LIST.1 } else { LIST.0 }).min(whole.width);
        let height = (whole.height - thin).max(0.0);
        let beside = Rect {
            x: 0.0,
            y: thin,
            width: list,
            height,
        };
        let rows = Rect {
            x: list + thin,
            width: (whole.width - list - thin).max(0.0),
            ..beside
        };
        let scrolled = |place: crate::scroll::Offset| {
            #[expect(clippy::cast_possible_truncation, reason = "a page of some screens")]
            let place = place.place() as f32;
            (place * px(LINE)).round()
        };
        let mut sections = sheet(beside);
        let up = scrolled(page.beside);
        let end = draw_sections(page, around, &mut sections, is_narrow, beside, up);
        let (side, above, below) = ROWS[usize::from(is_narrow)];
        let up = scrolled(page.down);
        let mut writer = Writer {
            page,
            around,
            sheet: sheet(rows),
            left: rows.x + px(side),
            width: (rows.width - 2.0 * px(side)).clamp(0.0, px(WIDEST)),
            top: rows.y + px(above) - up,
        };
        if is_narrow {
            writer.find();
        }
        if page.find.is_empty() {
            writer.section(page.section);
        } else {
            writer.found();
        }
        let total = writer.top + up + px(below) - rows.y;
        Self {
            sections,
            rows: writer.sheet,
            areas: [beside, rows],
            totals: [end, total],
            rules: [
                Rect {
                    height: thin,
                    ..whole
                },
                Rect {
                    x: list,
                    y: thin,
                    width: thin,
                    height,
                },
            ],
        }
    }

    /// What is drawn.
    pub(super) fn into_layers(self) -> Vec<Layer> {
        let color = self.rows.palette.card_line;
        let rules = Layer {
            quads: self.rules.map(|rule| Quad::new(rule, color)).to_vec(),
            ..Layer::default()
        };
        let sections = self.sections.into_layers();
        [rules]
            .into_iter()
            .chain(sections)
            .chain(self.rows.into_layers())
            .collect()
    }

    /// The height of a line by which it scrolls, and that of what shows.
    pub(super) fn line(&self) -> f32 {
        self.rows.px(LINE).max(1.0)
    }

    pub(super) const fn height(&self) -> f32 {
        self.areas[1].height
    }

    /// How high the rows are.
    pub(super) const fn total(&self) -> f32 {
        self.totals[1]
    }

    /// What stays in sight above and below the chosen row.
    pub(super) fn margins(&self) -> (f32, f32) {
        (self.rows.px(MARGINS.0), self.rows.px(MARGINS.1))
    }

    /// Where `way` lies.
    pub(super) fn area(&self, way: Way) -> Rect {
        self.areas[usize::from(way != Way::Beside)]
    }

    /// The last line of `way` that can be at the top.
    pub(super) fn last(&self, way: Way) -> usize {
        let total = self.totals[usize::from(way != Way::Beside)];
        count(((total - self.height()) / self.line()).ceil())
    }

    /// What the wheel scrolls over the point `(x, y)`: the sections where not all of
    /// them show, and otherwise the rows.
    pub(super) fn way_at(&self, x: f32, y: f32) -> Way {
        let is_beside = contains(&self.areas[0], x, y) && self.last(Way::Beside) > 0;
        if is_beside { Way::Beside } else { Way::Down }
    }

    /// What lies at the point `(x, y)`.
    pub(super) fn at(&self, x: f32, y: f32) -> Option<Target> {
        self.sections.at(x, y).or_else(|| self.rows.at(x, y))
    }

    /// Where `target` lies.
    #[cfg(test)]
    pub(super) fn area_of(&self, target: Target) -> Option<Rect> {
        let own = self.sections.area_of(target);
        own.or_else(|| self.rows.area_of(target))
    }

    /// The text of the field `target`.
    pub(super) fn field(&self, target: Target) -> Option<TextPlaces> {
        let own = self.sections.field(target);
        own.or_else(|| self.rows.field(target)).copied()
    }

    /// The rows that one can choose, from the top down.
    pub(super) fn rows(&self) -> Vec<Row> {
        let rows = self.rows.chosen_from().iter();
        rows.filter_map(|(target, ..)| match target {
            Target::Row(row, _) => Some(*row),
            Target::Find | Target::Section(_) => None,
        })
        .collect()
    }

    /// The upper and the lower edge of `row`, from the top of what shows on.
    pub(super) fn edges_of(&self, row: Row) -> Option<(f32, f32)> {
        let own = Target::Row(row, Part::Itself);
        let mut rows = self.rows.chosen_from().iter();
        let top = self.areas[1].y;
        rows.find(|(target, ..)| *target == own)
            .map(|(_, from, to)| (from - top, to - top))
    }

    /// Whether `row` is the first one.
    pub(super) fn is_first(&self, row: Row) -> bool {
        let first = self.rows.chosen_from().first();
        first.is_some_and(|(target, ..)| *target == Target::Row(row, Part::Itself))
    }

    /// Whether something of `row` shows.
    pub(super) fn is_in_sight(&self, row: Row) -> bool {
        let edges = self.edges_of(row);
        edges.is_some_and(|(top, bottom)| top < self.height() && bottom > 0.0)
    }
}

/// A field with a search.
pub(super) struct Field<'f> {
    pub(super) input: &'f Input,
    pub(super) has_keys: bool,
    /// What it is called, which shows while nothing stands in it.
    pub(super) name: &'f str,
    pub(super) target: Target,
}

/// Draws the search above the sections into `area`.
fn draw_find(page: &Page, around: &Around, sheet: &mut Sheet<'_, Target>, area: Rect) {
    let own = Field {
        input: &page.find,
        has_keys: around.has_keys && page.focus == Focus::Find,
        name: &around.language.pick("Search", "Suchen"),
        target: Target::Find,
    };
    draw_field(&own, sheet, area);
}

/// Draws `field` into `area`.
pub(super) fn draw_field(field: &Field<'_>, sheet: &mut Sheet<'_, Target>, area: Rect) {
    let palette = sheet.palette;
    sheet.fill(area, palette.field, 8.0);
    if field.has_keys {
        let thick = sheet.px(2.0).max(1.0);
        sheet.edge(area, palette.accent, 8.0, thick);
    } else {
        let thin = sheet.thin();
        sheet.edge(area, palette.field_line, 8.0, thin);
    }
    let icon = Rect {
        x: area.x + sheet.px(9.0),
        width: sheet.px(ICON),
        ..area
    };
    sheet.icon(icon, Icon::Find, ICON, palette.dim);
    let start = icon.x + icon.width + sheet.px(7.0);
    let text = Rect {
        x: start,
        width: (area.x + area.width - sheet.px(9.0) - start).max(0.0),
        ..area
    };
    let places = text_in(&text, 0.0, sheet.viewport);
    if sheet.shows(area.y, area.height) {
        let (viewport, input) = (sheet.viewport, field.input);
        places.draw(input, field.has_keys, viewport, 0.0, sheet.ground());
        if input.is_empty() {
            places.draw_hint(field.name, viewport, 0.0, sheet.ground());
        }
        let own = (field.name, area);
        sheet.tell(area, || {
            places.described(own, input, field.has_keys, viewport, 0.0)
        });
    }
    sheet.place(area, field.target);
    sheet.place_field(field.target, places);
}

/// Draws the search and the list of the sections into `area`, scrolled `up` by so
/// many pixels; returns how high both are.
fn draw_sections(
    page: &Page,
    around: &Around,
    sheet: &mut Sheet<'_, Target>,
    is_narrow: bool,
    area: Rect,
    up: f32,
) -> f32 {
    let palette = sheet.palette;
    let side = sheet.px(if is_narrow { SIDE.1 } else { SIDE.0 });
    let mut top = area.y + sheet.px(ABOVE) - up;
    let width = (area.width - 2.0 * side).max(0.0);
    let place = |y: f32, height: f32| Rect {
        x: area.x + side,
        y,
        width,
        height,
    };
    if !is_narrow {
        let height = sheet.px(FIND);
        draw_find(page, around, sheet, place(top, height));
        top += height + sheet.px(BELOW_FIND);
    }
    let mut end = top;
    let mut told = Vec::new();
    for section in Section::ALL {
        if section == Section::About && up == 0.0 {
            // It stands at the bottom, where there is room below the others.
            let bottom = area.y + area.height - sheet.px(ABOVE) - sheet.px(SECTION);
            top = top.max(bottom);
        }
        let own = place(top, sheet.px(SECTION));
        end = own.y + own.height;
        let is_shown = section == page.section && page.find.is_empty();
        let target = Target::Section(section);
        if is_shown {
            sheet.fill(own, palette.chosen, 8.0);
        } else if sheet.is_over(target) {
            sheet.fill(own, palette.hover, 8.0);
        }
        let (color, style) = if is_shown {
            (palette.name, Style::HEADING)
        } else {
            (palette.secondary, Style::PLAIN)
        };
        let icon = if is_narrow {
            own
        } else {
            Rect {
                x: own.x + sheet.px(10.0),
                width: sheet.px(ICON),
                ..own
            }
        };
        sheet.icon(icon, section.icon(), ICON, color);
        if !is_narrow {
            let text = Rect {
                width: own.width - sheet.px(8.0),
                ..own
            };
            let x = icon.x + icon.width + sheet.px(10.0);
            sheet.write(&section.name(around.language), style, x, text, color);
        }
        if is_shown && page.focus == Focus::Sections && page.by_keys && around.has_keys {
            sheet.ring(own, 8.0);
        }
        if sheet.viewport.describes && sheet.shows(own.y, own.height) {
            let has_keys = is_shown && page.focus == Focus::Sections && around.has_keys;
            let part = access::Part::new(Role::Tab, section.name(around.language), own);
            let part = part.placed(told.len(), Section::ALL.len());
            told.push(part.selected(is_shown).focused(has_keys));
        }
        sheet.place(own, target);
        top += sheet.px(NEXT);
    }
    let name = around.language.pick("Settings", "Einstellungen");
    sheet.tell(area, || {
        access::Part::new(Role::TabList, name, area).with(told)
    });
    end + up + sheet.px(ABOVE) - area.y
}

impl Writer<'_> {
    /// The search above the rows, where the sections are icons alone.
    fn find(&mut self) {
        let area = Rect {
            x: self.left,
            y: self.top,
            width: self.width,
            height: self.sheet.px(FIND),
        };
        draw_find(self.page, self.around, &mut self.sheet, area);
        self.top += area.height + self.sheet.px(ABOVE);
    }

    /// The title of the page with a sentence below it, which is told at once when it
    /// changes if it `is_live`.
    pub(super) fn title(&mut self, text: &str, about: &str, is_live: bool) {
        let palette = self.sheet.palette;
        let area = Rect {
            x: self.left,
            y: self.top,
            width: self.width,
            height: self.sheet.px(Style::TITLE.line),
        };
        self.sheet
            .write(text, Style::TITLE, area.x, area, palette.name);
        self.sheet.tell(area, || {
            access::Part::new(Role::Heading, text, area).deep(0)
        });
        let below = area.y + area.height + self.sheet.px(2.0);
        let at = (self.left, below);
        self.top = self
            .sheet
            .write_rows(about, Style::PLAIN, at, self.width, palette.dim);
        let below = Rect {
            y: below,
            height: self.top - below,
            ..area
        };
        self.sheet.tell(below, || {
            let own = access::Part::new(Role::Label, about, below).keyed("about");
            if is_live { own.live() } else { own }
        });
    }

    /// Begins a card below `heading`, which can be empty.
    pub(super) fn card(&mut self, heading: &str) -> Card {
        let at = (self.left, self.top);
        let top = if heading.is_empty() {
            self.top + self.sheet.px(16.0)
        } else {
            self.sheet.heading(heading, at, self.width)
        };
        self.sheet.card((self.left, top), self.width)
    }

    /// The section `section`.
    fn section(&mut self, section: Section) {
        let language = self.around.language;
        if section == Section::About {
            self.about();
            return;
        }
        if section == Section::Keys {
            self.shortcuts();
            return;
        }
        self.title(&section.name(language), &section.about(language), false);
        if section == Section::Languages {
            self.languages();
        }
        let mut groups: Vec<Group> = SETTINGS.iter().map(Setting::group).collect();
        groups.push(Group::Own);
        groups.dedup();
        for group in groups.into_iter().filter(|own| own.section() == section) {
            let mut card = self.card(&group.name(language));
            if group == Group::TerminalLook {
                self.shell_sample(&mut card);
            }
            self.settings_of(group, &mut card);
            for (own, command) in BUTTONS {
                if own == group && self.offers(command) {
                    self.button(&mut card, command);
                }
            }
            if group == Group::Font {
                self.sample(&mut card);
            }
            self.top = self.sheet.end(&card);
        }
        if section == Section::Git {
            self.program_of_git();
            // Without Git nobody signs in anywhere.
            if self.around.uses_git {
                self.accounts();
            }
        }
    }

    /// The settings of `group`, one row each.
    pub(super) fn settings_of(&mut self, group: Group, card: &mut Card) {
        let of_the_group = |(_, setting): &(usize, &Setting)| setting.group() == group;
        for (index, _) in SETTINGS.iter().enumerate().filter(of_the_group) {
            self.setting(card, index);
        }
    }

    /// Everything that the search finds.
    fn found(&mut self) {
        let language = self.around.language;
        let query = self.page.find.text().to_lowercase();
        let keys = Query::typed(&query);
        let query: Vec<String> = query.split_whitespace().map(str::to_owned).collect();
        let settings: Vec<usize> = (0..SETTINGS.len())
            .filter(|index| self.has_setting(&SETTINGS[*index]))
            .filter(|index| has_all(&query, &self.said_by(*index)))
            .collect();
        let buttons: Vec<(Group, Command)> = { BUTTONS.into_iter() }
            .filter(|(group, command)| {
                let said = button(*command, language).join(" ");
                let place = [group.name(language), group.section().name(language)];
                let said = format!("{said} {}", place.join(" "));
                self.offers(*command) && has_all(&query, &said)
            })
            .collect();
        let page = self.page;
        let languages: Vec<usize> = (0..page.languages.rows.len())
            .filter(|index| has_all(&query, &page.languages.said(*index, language)))
            .collect();
        let commands: Vec<Command> = title::menus(language)
            .flat_map(|(_, commands)| commands)
            .filter(|command| {
                let name = commands::name(*command, language).unwrap_or_default();
                page.shortcuts.finds(&keys, *command, &name)
            })
            .collect();
        let rows = settings.len() + buttons.len();
        let mut parts = Vec::new();
        if rows > 0 {
            let (one, more) = (["setting", "Einstellung"], ["settings", "Einstellungen"]);
            parts.push(counted(rows, one, more, language));
        }
        if !languages.is_empty() {
            let (one, more) = (["language", "Sprache"], ["languages", "Sprachen"]);
            let count = languages
                .iter()
                .map(|index| page.languages.rows[*index].languages.len());
            parts.push(counted(count.sum(), one, more, language));
        }
        if !commands.is_empty() {
            parts.push(found_commands(commands.len(), language));
        }
        let about = if parts.is_empty() {
            let (english, german) = ("No results", "Keine Ergebnisse");
            language.pick(english, german).into_owned()
        } else {
            parts.join(", ")
        };
        let title = language.pick("Search results", "Suchergebnisse");
        self.title(&title, &about, true);
        for section in Section::ALL {
            let is_in = |index: &usize| SETTINGS[*index].group().section() == section;
            let own: Vec<usize> = settings.iter().copied().filter(is_in).collect();
            let mut other = buttons
                .iter()
                .filter(|(group, _)| group.section() == section);
            let first = other.next();
            let has_languages = section == Section::Languages && !languages.is_empty();
            if own.is_empty() && first.is_none() && !has_languages {
                continue;
            }
            let mut card = self.card(&section.name(language));
            if has_languages {
                for index in &languages {
                    self.found_language(&mut card, *index);
                }
            }
            for index in own {
                self.setting(&mut card, index);
            }
            for (_, command) in first.into_iter().chain(other) {
                self.button(&mut card, *command);
            }
            self.top = self.sheet.end(&card);
        }
        if !commands.is_empty() {
            self.commands(&Section::Keys.name(language), commands.into_iter());
        }
    }

    /// Whether the page has `setting`: a build that looks for no updates has nothing to
    /// set there.
    fn has_setting(&self, setting: &Setting) -> bool {
        self.around.has_updates || !setting.is_of_updates()
    }

    /// Whether the page has the button of `command`: what starts belongs to a folder.
    const fn offers(&self, command: Command) -> bool {
        match command {
            Command::EditRuns => self.around.has_folder,
            Command::CheckForUpdates => self.around.has_updates,
            Command::SignIn => self.around.uses_git,
            _ => true,
        }
    }

    /// The languages of row `index` as the search shows them: a button leads to what
    /// there is of them.
    fn found_language(&mut self, card: &mut Card, index: usize) {
        let (row, language) = (Row::Language(index), self.around.language);
        let name = Cow::Owned(self.page.languages.name(index, language));
        // They can be what was searched.
        let about = Cow::Owned(self.page.languages.rows[index].helpers.join(", "));
        let text = language.pick("Show", "Anzeigen");
        self.sheet
            .row(card, &self.with_button(row, [name, about, text]));
    }

    /// All that the row of the setting `index` says, and where it stands.
    fn said_by(&self, index: usize) -> String {
        let (setting, language) = (&SETTINGS[index], self.around.language);
        let group = setting.group();
        let mut said = vec![
            setting.label(language).into_owned(),
            self.hint(setting),
            group.name(language).into_owned(),
            group.section().name(language).into_owned(),
            setting.about(language).into_owned(),
            setting.name().to_owned(),
        ];
        said.extend(setting.names(language).into_iter().map(Cow::into_owned));
        said.join(" ")
    }

    /// The sentence of `setting`.
    fn hint(&self, setting: &Setting) -> String {
        let shortcut = |command| self.page.shortcut(command).map(str::to_owned);
        setting.hint(self.around.language, shortcut)
    }

    /// Whether the keys are at `row`, and the user is to see it.
    pub(super) fn has_ring(&self, row: Row) -> bool {
        let page = self.page;
        page.focus == Focus::Row(row) && page.by_keys && self.around.has_keys && !page.is_typing()
    }

    /// `row` with its name, what it says about that, and the text on the button that does
    /// what it is for.
    pub(super) fn with_button<'t>(
        &self,
        row: Row,
        [name, about, text]: [Cow<'t, str>; 3],
    ) -> sheet::Row<'t, Target> {
        sheet::Row {
            target: Target::Row(row, Part::Itself),
            icon: None,
            name,
            about,
            is_path: false,
            is_wrong: false,
            is_changed: false,
            is_chosen: self.has_ring(row),
            controls: vec![Control::Button {
                text,
                target: Target::Row(row, Part::Main),
            }],
        }
    }

    /// The setting `index` as a row of `card`.
    fn setting(&mut self, card: &mut Card, index: usize) {
        let (setting, row) = (&SETTINGS[index], Row::Setting(index));
        let at = |part| Target::Row(row, part);
        let (settings, language) = (&self.around.settings, self.around.language);
        let text = |settings: &Settings| {
            let text = setting.text(settings, language);
            let is_first = setting.is_shell() && text.trim().is_empty();
            if is_first {
                self.around.shell.clone()
            } else {
                text
            }
        };
        let typed = { self.page.typed.as_ref() }.filter(|_| self.page.chosen() == Some(index));
        let is_wrong_number = typed.is_some_and(|input| setting.typed(&input.text()).is_none());
        let is_changed = !setting.is_usual(settings);
        let mut controls = Vec::new();
        if is_changed {
            let word = self.around.language.pick(BACK.0, BACK.1);
            controls.push(Control::Back(word, at(Part::Back)));
        }
        controls.push(if setting.is_number() {
            Control::Number {
                text: grouped(&text(settings)),
                unit: setting.unit(language),
                less: (at(Part::Less), setting.changes(settings, &Edit::Down)),
                more: (at(Part::More), setting.changes(settings, &Edit::Up)),
                target: at(Part::Number),
                typed: typed.map(|input| Typed {
                    input,
                    has_keys: self.around.has_keys,
                    is_wrong: is_wrong_number,
                }),
            }
        } else if setting.has_list() {
            Control::Name {
                text: text(settings),
                target: at(Part::Main),
            }
        } else if setting.is_switch() {
            Control::Switch {
                is_on: setting.chosen(settings) > 0,
                target: at(Part::Main),
            }
        } else {
            let names = setting.names(language).into_iter().enumerate();
            Control::Words {
                words: names
                    .map(|(number, name)| (name, at(Part::Word(number))))
                    .collect(),
                chosen: setting.chosen(settings),
            }
        });
        let viewport = self.sheet.viewport;
        let note = if !setting.is_font() || setting.is_as_in_the_editor(settings) {
            String::new()
        } else if setting.follows() {
            font_note(viewport.terminal_font, language)
        } else {
            font_note(viewport.text_font, language)
        };
        let is_wrong = is_wrong_number || !note.is_empty();
        let about = if typed.is_some() {
            setting.range(language)
        } else if self.around.over == Some(at(Part::Back)) {
            let usual = if setting.is_shell() {
                self.around.shell.clone()
            } else {
                grouped(&setting.usual_text(language))
            };
            format!("{}: {usual}", language.pick("Default", "Standard"))
        } else if note.is_empty() {
            self.hint(setting)
        } else {
            note
        };
        let row = sheet::Row {
            target: at(Part::Itself),
            icon: None,
            name: setting.label(language),
            about: Cow::Owned(about),
            is_path: false,
            is_wrong,
            is_changed,
            is_chosen: self.has_ring(row),
            controls,
        };
        self.sheet.row(card, &row);
    }

    /// The row with the button that runs `command`.
    fn button(&mut self, card: &mut Card, command: Command) {
        let texts = button(command, self.around.language);
        let row = self.with_button(Row::Command(command), texts);
        self.sheet.row(card, &row);
    }

    /// The card with a row for each server at which the user is signed in, with the button
    /// that ends it, and below them the one for another server. Where a token is over, the
    /// way to a new one comes first.
    fn accounts(&mut self) {
        let (around, language) = (self.around, self.around.language);
        let mut card = self.card(&Group::Accounts.name(language));
        for (index, server) in around.servers.iter().enumerate() {
            let row = Row::Account(index);
            let name = Cow::Owned(server.site.shown());
            let about = Cow::Owned(server.told(around.now, language));
            let text = language.pick("Sign Out\u{2026}", "Abmelden \u{2026}");
            let mut own = self.with_button(row, [name, about, text.clone()]);
            own.icon = Some(Icon::Server);
            if server.has_ended(around.now) {
                own.icon = Some(Icon::Warning);
                own.is_wrong = true;
                own.controls = vec![
                    Control::Button {
                        text,
                        target: Target::Row(row, Part::Back),
                    },
                    Control::First {
                        text: language.pick("New Token\u{2026}", "Neues Token \u{2026}"),
                        target: Target::Row(row, Part::Main),
                    },
                ];
            }
            self.sheet.row(&mut card, &own);
        }
        let texts = button(Command::SignIn, language);
        let mut row = self.with_button(Row::Command(Command::SignIn), texts);
        row.icon = Some(Icon::Add);
        self.sheet.row(&mut card, &row);
        self.top = self.sheet.end(&card);
    }

    /// The lines of code that show what the settings of the text do.
    fn sample(&mut self, card: &mut Card) {
        let height = sample::height(self.sheet.viewport, self.sheet.px(1.0));
        let area = self.sheet.next_row(card, height);
        sample::draw(&mut self.sheet, area);
    }

    /// The lines of a shell that show how the terminals look.
    fn shell_sample(&mut self, card: &mut Card) {
        let viewport = self.sheet.viewport;
        let height = sample::shell_height(viewport, self.sheet.px(1.0));
        let area = self.sheet.next_row(card, height);
        let name = self.around.settings.terminal_colors();
        let scheme = schemes::scheme_or(name, viewport.palette());
        sample::draw_shell(&mut self.sheet, area, scheme);
    }
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn a_number_shows_with_a_space_between_its_thousands() {
        for (number, shown) in [
            ("4", "4"),
            ("1000", "1000"),
            ("20000", "20\u{A0}000"),
            ("1000000", "1\u{A0}000\u{A0}000"),
            ("0.25", "0.25"),
            ("12345,5", "12\u{A0}345,5"),
        ] {
            assert_eq!(grouped(number), shown);
        }
    }
}
