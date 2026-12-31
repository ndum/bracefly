//! The font of the text: the list of the installed ones, and what the page says
//! of one that does not count.

use super::*;
use crate::theme::schemes;
use crate::workspace::driven::{FILE, saved};

/// The fonts of a system, as it names them.
fn installed() -> Vec<String> {
    let names = [
        "Consolas",
        "cascadia mono",
        "cascadia code",
        "Consolas",
        "Azeret Mono",
    ];
    names.map(str::to_owned).to_vec()
}

/// The page on a system with [`installed`], with the keys at the font.
fn with_fonts(test: &str, language: Language) -> (Place, Driven) {
    let place = folder(&format!("page-fonts-{test}"), &[("app/a.txt", "one\n")]);
    let mut driven = empty_window(&place, language);
    driven.window = Some(whole_window());
    driven.platform.fonts = Some(installed);
    driven.run(Command::Settings);
    driven.go("font");
    (place, driven)
}

/// The list as the page has it.
const NAMES: [&str; 4] = ["Cascadia Code", "Azeret Mono", "cascadia mono", "Consolas"];

#[test]
fn the_list_has_the_fonts_by_name_and_the_shipped_one_first() {
    let (place, mut driven) = with_fonts("list", Language::English);
    driven.key(Key::Enter);
    assert_eq!(driven.names(), NAMES);
    // The empty field says what the list has, and the font of the settings is
    // chosen and marked.
    let rows = [
        "Font",
        "Cascadia Code current",
        "Azeret Mono",
        "cascadia mono",
        "Consolas",
    ];
    assert_eq!(driven.box_rows(), rows);
    assert_eq!(driven.entry(), "Cascadia Code");
    driven.typed("cons");
    assert_eq!(driven.names(), ["Consolas"]);
    driven.key(Key::Enter);
    assert!(driven.is_closed());
    assert_eq!(set(&place), ["font = \"Consolas\""]);
    assert_eq!(&*driven.workspace.style().font, "Consolas");
    assert_eq!(driven.control("font"), format!("{BACK} Consolas"));
    // The keys are back on the page.
    driven.key(Key::Down);
    assert_eq!(driven.setting(), "font_size");
    driven.press_on("font", Part::Main);
    assert_eq!(driven.entry(), "Consolas");
    assert_eq!(driven.box_rows()[4], "Consolas current");
    // The first one is the default, and the file says nothing of it.
    driven.key(Key::Home);
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::Up);
    assert_eq!(driven.entry(), "Cascadia Code");
    driven.key(Key::Enter);
    assert!(set(&place).is_empty());
    assert_eq!(driven.control("font"), "Cascadia Code");
}

/// The font of the terminals follows that of the editor until it is another one.
#[test]
fn the_font_of_the_terminals_is_that_of_the_editor_or_one_of_its_own() {
    let (place, mut driven) = with_fonts("terminal", Language::English);
    driven.go("terminal_font");
    assert_eq!(driven.control("terminal_font"), "Same as the editor");
    driven.key(Key::Enter);
    let rows = [
        "Font",
        "Same as the editor current",
        "Cascadia Code",
        "Azeret Mono",
        "cascadia mono",
        "Consolas",
    ];
    assert_eq!(driven.box_rows(), rows);
    // It is found by what the row says.
    driven.typed("editor");
    assert_eq!(driven.box_rows()[1..], ["Same as the editor current"]);
    driven.key(Key::Escape);
    driven.key(Key::Enter);
    driven.typed("cons");
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["terminal_font = \"Consolas\""]);
    let style = driven.workspace.style();
    assert_eq!(
        (&*style.font, &*style.terminal_font),
        ("Cascadia Code", "Consolas")
    );
    assert_eq!(driven.control("terminal_font"), format!("{BACK} Consolas"));
    // The first row takes it back, and the file says nothing of it.
    driven.key(Key::Enter);
    assert_eq!(driven.entry(), "Consolas");
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::Up);
    driven.key(Key::Enter);
    assert!(set(&place).is_empty());
    assert_eq!(&*driven.workspace.style().terminal_font, "Cascadia Code");
    // One of the editor goes on to the terminals.
    driven.go("font");
    driven.key(Key::Enter);
    driven.typed("cons");
    driven.key(Key::Enter);
    assert_eq!(&*driven.workspace.style().terminal_font, "Consolas");
    assert_eq!(driven.control("terminal_font"), "Same as the editor");
}

/// The list of the schemes shows the colours of each beside its name.
#[test]
fn the_list_of_the_schemes_shows_their_colours() {
    let place = folder("page-schemes", &[]);
    let mut driven = page(&place, Language::English);
    driven.press_on("terminal_colors", Part::Main);
    let rows = driven.box_rows();
    assert_eq!(
        rows[..3],
        [
            "Color scheme",
            "Same as the editor current",
            "Catppuccin Mocha"
        ]
    );
    let palette = whole_window().palette();
    let mut names = vec![String::new()];
    names.extend(schemes::SCHEMES.iter().map(|(name, _)| (*name).to_owned()));
    assert_eq!(rows.len(), names.len() + 1);
    let quads = driven.drawn().overlay.quads;
    let mut right = Vec::new();
    for name in &names {
        let scheme = schemes::scheme_or(name, palette);
        let colors: Vec<Color> = [1, 2, 3, 4, 5, 6].map(|at| scheme.numbered[at]).to_vec();
        let shown = quads.windows(9).find(|own| {
            let shown = own.iter().map(|quad| quad.color);
            shown.skip(3).eq(colors.iter().copied())
                && own[0].color == scheme.ground
                && own[2].color == scheme.text
        });
        let shown = shown.unwrap_or_else(|| panic!("the colours of {name:?}"));
        // They lie on their ground, side by side.
        for pair in shown[2..].windows(2) {
            assert!(pair[0].rect.x + pair[0].rect.width < pair[1].rect.x);
        }
        let ground = shown[0].rect;
        let last = shown[8].rect;
        assert!(shown[2].rect.x > ground.x && last.x + last.width < ground.x + ground.width);
        right.push((ground.x, ground.width));
    }
    right.dedup();
    assert_eq!(right.len(), 1, "below each other: {right:?}");
    // The word that marks the one in force stands left of them.
    let marked = driven.drawn().overlay.glyphs;
    let mark = marked
        .iter()
        .filter(|own| own.color == palette.dim)
        .map(|own| own.x);
    assert!(mark.fold(0.0, f32::max) + 8.0 < right[0].0);
    driven.typed("solarized");
    assert_eq!(driven.names(), ["Solarized Dark", "Solarized Light"]);
    driven.key(Key::Enter);
    assert_eq!(set(&place), ["terminal_colors = \"Solarized Dark\""]);
    assert_eq!(
        driven.control("terminal_colors"),
        format!("{BACK} Solarized Dark")
    );
    // Its arrow takes it back.
    driven.press_on("terminal_colors", Part::Back);
    assert!(set(&place).is_empty());
}

#[test]
fn the_name_of_a_font_counts_without_its_case() {
    let place = folder("page-fonts-case", &[(FILE, "font = \"CONSOLAS\"\n")]);
    let mut driven = empty_window(&place, Language::English);
    driven.platform.fonts = Some(installed);
    driven.run(Command::Settings);
    driven.go("font");
    driven.key(Key::Enter);
    assert_eq!(driven.entry(), "Consolas");
    assert_eq!(driven.box_rows()[4], "Consolas current");
    // The file says it as the user wrote it until another one is taken.
    driven.key(Key::Escape);
    assert_eq!(saved(&place), "font = \"CONSOLAS\"\n");
}

/// The box grows with the name, whose row gives it the room.
#[test]
fn a_long_name_shows_in_its_box() {
    let name = "A Font With A Name That Is Too Long For Its Box";
    let text = format!("font = \"{name}\"\n");
    let place = folder("page-fonts-long", &[(FILE, &text)]);
    let mut driven = page(&place, Language::English);
    driven.show("font");
    assert_eq!(driven.control("font"), format!("{BACK} {name}"));
    let wide = driven.place_of(on("font", Part::Main)).width;
    driven.press_on("font", Part::Back);
    assert_eq!(driven.control("font"), "Cascadia Code");
    let usual = driven.place_of(on("font", Part::Main)).width;
    assert!(usual == 190.0 && wide > usual, "{usual} {wide}");
}

#[test]
fn the_list_opens_in_every_way_and_closes_with_its_command() {
    let (_place, mut driven) = with_fonts("ways", Language::German);
    let ways: [fn(&mut Driven); 3] = [
        |driven| {
            driven.key(Key::Enter);
        },
        |driven| driven.typed(" "),
        |driven| driven.press_on("font", Part::Main),
    ];
    for open in ways {
        assert!(driven.is_closed());
        open(&mut driven);
        assert_eq!(driven.names(), NAMES);
        assert_eq!(
            driven.box_rows()[..2],
            ["Schriftart", "Cascadia Code aktuell"]
        );
        driven.key(Key::Escape);
    }
    driven.key(Key::Enter);
    driven.run(Command::Settings);
    assert!(driven.is_closed());
    assert_eq!(driven.workspace.tabs.len(), 1);
    // The keys that change a number or a word do nothing here.
    driven.key(Key::Right);
    driven.key(Key::Left);
    assert!(driven.is_closed());
    assert_eq!(&*driven.workspace.style().font, "Cascadia Code");
}

#[test]
fn the_fonts_are_gathered_on_a_thread() {
    let place = folder("page-fonts-late", &[]);
    let mut driven = empty_window(&place, Language::English);
    driven.platform.fonts = Some(installed);
    driven.platform.held = Some(Vec::new());
    driven.run(Command::Settings);
    driven.go("font");
    driven.key(Key::Enter);
    // The list is there at once, with the font that is always there.
    assert_eq!(driven.names(), ["Cascadia Code"]);
    let tasks = driven.platform.held.take().expect("the tasks");
    let mut events: Vec<Event> = tasks.into_iter().filter_map(|task| task()).collect();
    assert_eq!(events.len(), 2);
    assert!(driven.send(&events.remove(0)));
    assert_eq!(driven.names(), NAMES);
    // What is typed and chosen in the list stays when they come again.
    driven.key(Key::Down);
    driven.key(Key::Down);
    assert_eq!(driven.entry(), "cascadia mono");
    driven.send(&events.remove(0));
    assert_eq!(driven.entry(), "cascadia mono");
    // Without a page nobody waits for them, and without their list nothing of
    // them shows.
    driven.key(Key::Escape);
    let fonts = Event::Fonts(installed());
    assert!(!driven.send(&fonts));
    driven.run(Command::CommandPalette);
    assert!(!driven.send(&fonts));
    driven.key(Key::Escape);
    driven.run(Command::CloseTab);
    assert!(!driven.send(&fonts));
}

#[test]
fn a_font_that_is_not_there_stays_in_the_file() {
    let text = "font = \"Fira Code\"\n";
    let place = folder("page-fonts-missing", &[(FILE, text)]);
    let mut driven = empty_window(&place, Language::English);
    driven.window = Some(whole_window());
    driven.platform.fonts = Some(installed);
    driven.run(Command::Settings);
    driven.show("font");
    let mut says = |font: TextFont| {
        driven.window = Some(Viewport {
            text_font: font,
            ..whole_window()
        });
        (driven.control("font"), driven.about("font"))
    };
    // The page says what is wrong in the place of the sentence.
    let font = format!("{BACK} Fira Code");
    let missing = "Not installed. Cascadia Code is used instead.";
    assert_eq!(says(TextFont::Missing), (font.clone(), missing.to_owned()));
    let uneven = "Proportional font. Cascadia Code is used instead.";
    assert_eq!(says(TextFont::Uneven), (font.clone(), uneven.to_owned()));
    let usual = "Any installed monospaced font";
    assert_eq!(says(TextFont::Chosen), (font, usual.to_owned()));
    // The list has no such font, and nothing in it is marked.
    driven.go("font");
    driven.key(Key::Enter);
    assert_eq!(driven.names(), NAMES);
    assert!(driven.box_rows().iter().all(|row| !row.contains("current")));
    driven.key(Key::Escape);
    // Another change leaves it.
    driven.press_on("font_size", Part::More);
    assert_eq!(saved(&place), "font = \"Fira Code\"\nfont_size = 15\n");
    driven.press_on("font", Part::Back);
    assert_eq!(saved(&place), "font_size = 15\n");
}

#[test]
fn the_note_on_the_font_speaks_german_in_the_colour_of_a_fault() {
    let place = folder("page-fonts-note", &[(FILE, "font = \"Arial\"\n")]);
    let mut driven = page(&place, Language::German);
    driven.show("font");
    for (font, text) in [
        (
            TextFont::Missing,
            "Nicht installiert. Stattdessen wird Cascadia Code verwendet.",
        ),
        (
            TextFont::Uneven,
            "Proportionale Schriftart. Stattdessen wird Cascadia Code verwendet.",
        ),
    ] {
        driven.window = Some(Viewport {
            text_font: font,
            ..whole_window()
        });
        assert_eq!(driven.about("font"), text);
        let failed = window().palette().failed;
        let frame = driven.drawn();
        let glyphs = frame.layers.iter().flat_map(|layer| &layer.glyphs);
        let letters = text.chars().filter(|letter| *letter != ' ').count();
        assert_eq!(
            glyphs.filter(|glyph| glyph.color == failed).count(),
            letters
        );
    }
}
