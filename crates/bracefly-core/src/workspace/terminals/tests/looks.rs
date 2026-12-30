//! How the terminals look: the lines of a program in its colours, the cursor,
//! what is selected, and the room that everything has in windows of any size.

use super::*;
use crate::frame::{Chrome, Color, Fill, FontUse, Frame, Glyph, Layer, Quad};
use crate::icons::Icon;
use crate::testing::{Random, turn};
use crate::theme::{readable, schemes};

/// The part of a frame that has the lines of the terminal.
struct Shown {
    frame: Frame,
    plain: Layer,
    strong: Option<Layer>,
}

impl Shown {
    /// The glyph `character`, in whichever of the two fonts.
    fn glyph(&self, character: char) -> Glyph {
        let layers = [Some(&self.plain), self.strong.as_ref()];
        let mut glyphs = layers.into_iter().flatten().flat_map(|layer| &layer.glyphs);
        let glyph = glyphs.find(|glyph| glyph.character == character);
        *glyph.unwrap_or_else(|| panic!("{character:?} does not show"))
    }

    /// The grounds, lines and cursors at the cell of `glyph`.
    fn quads_at(&self, glyph: &Glyph) -> Vec<Quad> {
        let is_there = |quad: &&Quad| {
            let rect = quad.rect;
            let (x, y) = (glyph.x + 0.5, glyph.baseline);
            let in_row = rect.y <= y + 5.0 && rect.y + rect.height > y - 13.0;
            in_row && (rect.x..rect.x + rect.width).contains(&x)
        };
        self.plain.quads.iter().filter(is_there).copied().collect()
    }
}

impl Driven {
    fn lines_shown(&mut self) -> Shown {
        let frame = self.workspace.frame(&whole_window());
        let top = self.island().text.y;
        let is_own = |layer: &&Layer| layer.clip.is_some_and(|clip| clip.y == top);
        let layers = frame.layers.iter().filter(is_own);
        let of = |font: FontUse| layers.clone().find(|layer| layer.font == font).cloned();
        Shown {
            plain: of(FontUse::TERMINAL).expect("the lines"),
            strong: of(FontUse::STRONG),
            frame,
        }
    }
}

/// The quads of a colour.
fn with_color(quads: &[Quad], color: Color) -> usize {
    quads.iter().filter(|quad| quad.color == color).count()
}

#[test]
fn the_lines_have_the_colours_that_the_program_gave_them() {
    let (_place, mut driven) = Driven::with_terminal("colours");
    let palette = whole_window().palette();
    let text = "\x1B[?25l\x1B[31mr\x1B[0mn\x1B[1mb\x1B[0;44mg\x1B[0;7mv\x1B[0;8mh\x1B[0;38;2;1;2;3mm\
                \x1B[0;92ml\x1B[0;38;5;196mx\x1B[0;2mf";
    driven.says(0, text);
    let shown = driven.lines_shown();
    let color = |character: char| shown.glyph(character).color;
    let ground = palette.background;
    assert_eq!(color('r'), palette.terminal[1]);
    assert_eq!(color('l'), palette.terminal[10]);
    assert_eq!(color('n'), palette.text);
    assert_eq!(color('x'), readable(Color::rgb(255, 0, 0), ground));
    // A colour that nobody could read there moves away from the ground.
    assert_ne!(color('m'), Color::rgb(1, 2, 3));
    assert_eq!(color('m'), readable(Color::rgb(1, 2, 3), ground));
    // Only the bold letter is in the bold font.
    let strong = shown.strong.as_ref().expect("a bold letter");
    let bold: String = strong.glyphs.iter().map(|glyph| glyph.character).collect();
    assert_eq!(bold, "b");
    // The grounds: one of the program, the colours the other way round, and
    // none where nothing says so.
    let quads = |character: char| shown.quads_at(&shown.glyph(character));
    assert_eq!(quads('n'), []);
    assert_eq!(with_color(&quads('g'), palette.terminal[4]), 1);
    assert_eq!(color('g'), readable(palette.text, palette.terminal[4]));
    assert_eq!(with_color(&quads('v'), palette.text), 1);
    assert_eq!(color('v'), readable(ground, palette.text));
    // What is hidden has the colour of its ground, and what is faint less of
    // its own.
    assert_eq!(color('h'), ground);
    assert_ne!(color('f'), palette.text);
    // A screen without bold letters does not ask for that font.
    driven.says(0, "\x1B[2J\x1B[Hplain");
    assert!(driven.lines_shown().strong.is_none());
}

#[test]
fn a_ground_goes_over_all_cells_that_have_it() {
    let (_place, mut driven) = Driven::with_terminal("grounds");
    let palette = whole_window().palette();
    driven.says(0, "\x1B[?25l\x1B[41mab cd\x1B[42me\x1B[0mf");
    let shown = driven.lines_shown();
    let red: Vec<Rect> = shown
        .plain
        .quads
        .iter()
        .filter(|quad| quad.color == palette.terminal[1])
        .map(|quad| quad.rect)
        .collect();
    let line = driven.island().line;
    let [rect] = red[..] else {
        panic!("{red:?}");
    };
    assert_eq!((rect.width, rect.height), (40.0, line));
    assert_eq!(shown.glyph('a').x, rect.x);
    assert_eq!(with_color(&shown.plain.quads, palette.terminal[2]), 1);
}

#[test]
fn lines_under_and_through_a_text() {
    let (_place, mut driven) = Driven::with_terminal("rules");
    driven.says(0, "\x1B[?25l\x1B[4mu\x1B[0;9ms\x1B[0;4m \x1B[0mn");
    let shown = driven.lines_shown();
    let baseline = shown.glyph('u').baseline;
    let [under] = shown.quads_at(&shown.glyph('u'))[..] else {
        panic!("one line");
    };
    assert!(under.rect.y > baseline && under.rect.height == 1.0);
    let [through] = shown.quads_at(&shown.glyph('s'))[..] else {
        panic!("one line");
    };
    assert!(through.rect.y < baseline);
    // A space has one as well.
    assert_eq!(shown.plain.quads.len(), 3);
}

#[test]
fn signs_of_boxes_fill_their_cells_in_the_colour_of_the_program() {
    let (_place, mut driven) = Driven::with_terminal("signs");
    // A bar in a colour that a letter could not have.
    driven.says(
        0,
        "\x1B[?25l\x1B[38;2;1;2;3m\u{2588}\u{2502}\x1B[0mn\r\n\u{2502}",
    );
    let shown = driven.lines_shown();
    let places = driven.island();
    let icons = &shown.plain.icons;
    assert_eq!(icons.len(), 3);
    assert!(icons.iter().all(|mark| matches!(mark.icon, Icon::Cell(_))));
    assert_eq!(icons[0].color, Color::rgb(1, 2, 3));
    assert_eq!(
        (icons[0].y, icons[2].y),
        (places.text.y, places.text.y + places.line)
    );
    assert_eq!(icons[1].x, icons[0].x + 8.0);
    assert_eq!(shown.plain.glyphs.len(), 1);
}

#[test]
fn wide_characters_and_marks_keep_their_cells() {
    let (_place, mut driven) = Driven::with_terminal("wide");
    driven.says(0, "\x1B[?25l\u{65E5}ae\u{301}z");
    let shown = driven.lines_shown();
    let start = shown.glyph('\u{65E5}').x;
    let cells = |character: char| (shown.glyph(character).x - start) / 8.0;
    assert_eq!((cells('a'), cells('z')), (2.0, 4.0));
    // The mark comes with its letter, in whatever form.
    let marked = shown
        .plain
        .glyphs
        .iter()
        .filter(|glyph| glyph.x == start + 24.0);
    assert!((1..=2).contains(&marked.count()));
}

#[test]
fn the_cursor_shows_who_has_the_keys() {
    let (_place, mut driven) = Driven::with_terminal("cursor");
    let palette = whole_window().palette();
    driven.says(0, "ab");
    let left = driven.island().text;
    let line = driven.island().line;
    let cursor = |driven: &mut Driven| {
        let shown = driven.lines_shown();
        let mut quads = shown.plain.quads;
        assert_eq!(quads.len(), 1, "{quads:?}");
        (quads.remove(0), shown.frame.caret.map(|caret| caret.rect))
    };
    // The editor's own line, and the place for the windows of the system.
    let (quad, caret) = cursor(&mut driven);
    assert_eq!((quad.color, quad.fill), (palette.cursor, Fill::Whole));
    assert_eq!((quad.rect.width, quad.rect.height), (2.0, line));
    let caret = caret.expect("a caret");
    assert_eq!((caret.x, caret.y), (left.x + 16.0, left.y));
    // The shapes that a program can choose.
    driven.says(0, "\x1B[4 q");
    let (quad, _) = cursor(&mut driven);
    assert_eq!((quad.rect.width, quad.rect.height), (8.0, 2.0));
    driven.says(0, "\x1B[2 q\x1B[D");
    let (quad, _) = cursor(&mut driven);
    assert_eq!((quad.rect.width, quad.rect.height), (8.0, line));
    let shown = driven.lines_shown();
    let expected = readable(palette.background, palette.cursor);
    assert_eq!(shown.glyph('b').color, expected);
    assert_eq!(shown.glyph('a').color, palette.text);
    // Without the keys only its edge shows, whatever its shape.
    driven.workspace.keys = Keys::Text;
    let (quad, _) = cursor(&mut driven);
    assert_eq!((quad.color, quad.fill), (palette.dim, Fill::Edge(1.0)));
    assert_eq!(driven.lines_shown().glyph('b').color, palette.text);
    driven.workspace.keys = Keys::Lower;
    driven.send(&Event::Focus(false));
    let (quad, _) = cursor(&mut driven);
    assert_eq!(quad.fill, Fill::Edge(1.0));
    driven.send(&Event::Focus(true));
    // Nor while the lines are scrolled back, or when the program hides it.
    driven.says(0, "\x1B[?25l");
    assert!(driven.lines_shown().plain.quads.is_empty());
    let lines: String = (0..60).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &format!("{lines}\x1B[?25h"));
    cursor(&mut driven);
    driven.key_with(Key::PageUp, true, false, false);
    assert!(driven.lines_shown().plain.quads.is_empty());
    // It stands in its line also when that is no longer the last one.
    driven.says(0, "\x1B[H");
    driven.key_with(Key::End, true, true, false);
    let at = (left.x + 4.0, left.y + 4.0);
    driven.send(&crate::testing::turn(-1.0, at.0, at.1));
    let (_, caret) = cursor(&mut driven);
    assert_eq!(caret.expect("a caret").y, left.y + line);
}

/// The settings can give the terminals a scheme, whose ground goes from the head to the
/// lower edge of the island.
#[test]
fn a_scheme_colours_everything_below_the_head() {
    let (_place, mut driven) = Driven::with_terminal("scheme");
    let palette = whole_window().palette();
    let before = driven.island();
    assert_eq!(
        before.text.y, before.ground.y,
        "no room is lost without one"
    );
    for name in ["Solarized Dark", "Solarized Light"] {
        driven.set_to("terminal_colors", Value::String(name.to_owned()));
        let scheme = schemes::named(name).expect("a scheme").1;
        assert_ne!(scheme.ground, palette.background);
        // The colours that the program asks for are those that it gets.
        driven.workspace.frame(&whole_window());
        let part = |value: u8| format!("{value:02x}{value:02x}");
        let Color { r, g, b, .. } = scheme.ground;
        let told = driven.says(0, "\x1B]11;?\x07");
        assert_eq!(
            told,
            format!("\x1B]11;rgb:{}/{}/{}\x1B\\", part(r), part(g), part(b))
        );
        let island = driven.island();
        assert!(island.text.y > island.ground.y && island.size.rows < before.size.rows + 1);
        assert_eq!(
            island.ground.y + island.ground.height,
            island.area.y + island.area.height
        );
        driven.says(0, "\x1B[H\x1B[2Ja\x1B[31mb\x1B[42;30mc\x1B[0m");
        let frame = driven.workspace.frame(&whole_window());
        let is_own = |layer: &&Layer| layer.font == FontUse::TERMINAL;
        let lines = frame.layers.iter().find(is_own).expect("the lines");
        let ground = lines.quads[0];
        assert_eq!(
            (ground.color, Some(ground.rect)),
            (scheme.ground, lines.clip)
        );
        assert_eq!(
            (ground.rect.y, ground.rect.height),
            (island.ground.y, island.ground.height)
        );
        let color = |character: char| {
            let glyph = lines.glyphs.iter().find(|own| own.character == character);
            glyph.expect("a character").color
        };
        assert_eq!(color('a'), readable(scheme.text, scheme.ground));
        assert_eq!(color('b'), readable(scheme.numbered[1], scheme.ground));
        assert_eq!(color('c'), readable(scheme.numbered[0], scheme.numbered[2]));
        assert_eq!(with_color(&lines.quads, scheme.numbered[2]), 1);
        assert_eq!(with_color(&lines.quads, scheme.cursor), 1);
        // The head stays as it is.
        let head = |frame: &Frame| {
            let quads = frame.quads.iter().filter(|quad| quad.color == palette.tab);
            quads.copied().collect::<Vec<Quad>>()
        };
        assert!(!head(&frame).is_empty());
        // Without the keys the edge of the cursor can be seen on the ground.
        driven.workspace.keys = Keys::Text;
        let frame = driven.workspace.frame(&whole_window());
        let lines = frame.layers.iter().find(is_own).expect("the lines");
        let edge = lines.quads.iter().find(|quad| quad.fill != Fill::Whole);
        let edge = edge.expect("a cursor").color;
        assert_eq!(edge, scheme.appearance().palette().dim);
        assert!(crate::theme::contrast(edge, scheme.ground) > 3.0, "{name}");
        driven.workspace.keys = Keys::Lower;
    }
    driven.set_to("terminal_colors", Value::String(String::new()));
    assert_eq!(driven.island().text.y, before.text.y);
}

/// What is composed over the lines lies on the ground of the scheme, and the thumb of
/// the bar can be seen on it.
#[test]
fn what_lies_over_the_lines_fits_on_the_ground_of_the_scheme() {
    use crate::composition::Composition;
    let (_place, mut driven) = Driven::with_terminal("scheme-over");
    let name = "Solarized Light";
    driven.set_to("terminal_colors", Value::String(name.to_owned()));
    let scheme = schemes::named(name).expect("a scheme").1;
    let own = scheme.appearance().palette();
    assert_ne!(own.thumb, whole_window().palette().thumb);
    let lines: String = (0..100).map(|line| format!("{line}\r\n")).collect();
    driven.says(0, &lines);
    driven.key_with(Key::PageUp, true, false, false);
    let quads = driven.workspace.frame(&whole_window()).overlay.quads;
    assert_eq!(with_color(&quads, own.thumb), 1);
    driven.key_with(Key::End, true, true, false);
    let composed = Composition::new("\u{65E5}", 0..0, 1);
    driven.send(&Event::Composition(composed));
    let frame = driven.workspace.frame(&whole_window());
    let has = |layer: &&Layer| layer.glyphs.iter().any(|own| own.character == '\u{65E5}');
    let over = frame.layers.iter().find(has).expect("a layer");
    assert_eq!(over.quads[0].color, scheme.ground);
    let color = over.glyphs[0].color;
    assert!(crate::theme::contrast(color, scheme.ground) >= 4.5);
}

#[test]
fn what_is_selected_has_its_ground_and_can_be_read() {
    let (_place, mut driven) = Driven::with_terminal("selected");
    let palette = whole_window().palette();
    driven.says(0, "\x1B[?25lab\x1B[41mcd\x1B[0me");
    let place = |column| Place { line: 0, column };
    let all = (place(1), place(3));
    driven.workspace.terminals.tabs[0].selection = Some(Selection {
        first: all,
        all,
        unit: Unit::Character,
    });
    let shown = driven.lines_shown();
    let ground = |character: char| {
        let quads = shown.quads_at(&shown.glyph(character));
        quads.first().map(|quad| quad.color)
    };
    assert_eq!(ground('a'), None);
    assert_eq!(ground('b'), Some(palette.selection));
    assert_eq!(ground('c'), Some(palette.selection));
    assert_eq!(ground('d'), Some(palette.terminal[1]));
    assert_eq!(ground('e'), None);
    let color = readable(palette.text, palette.selection);
    assert_eq!(shown.glyph('c').color, color);
}

#[test]
fn a_program_can_turn_the_whole_screen_round() {
    let (_place, mut driven) = Driven::with_terminal("round");
    let palette = whole_window().palette();
    driven.says(0, "\x1B[?25l\x1B[?5hn\x1B[7mv");
    let shown = driven.lines_shown();
    assert_eq!(shown.plain.quads[0].color, palette.text);
    assert_eq!(
        shown.glyph('n').color,
        readable(palette.background, palette.text)
    );
    assert_eq!(shown.glyph('v').color, palette.text);
    driven.says(0, "\x1B[?5l");
    assert_eq!(driven.lines_shown().glyph('n').color, palette.text);
}

/// Whether `inner` lies in `outer`.
fn holds(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width + 0.5
        && inner.y + inner.height <= outer.y + outer.height + 0.5
}

#[test]
fn the_island_has_room_for_its_parts_in_every_window() {
    let (_place, mut driven) = Driven::with_terminal("windows");
    driven.run(Command::StartShell(1));
    driven.run(Command::NewTerminal);
    let mut random = Random(0x7E21);
    let mut hidden = 0;
    for round in 0..500 {
        let mut window = whole_window();
        window.width = u32::try_from(200 + random.below(1800)).expect("a width");
        window.height = u32::try_from(40 + random.below(1400)).expect("a height");
        window.scale = random.pick(&[1.0, 1.25, 1.5, 2.0, 3.0]);
        if round % 3 > 0 {
            window.chrome = Chrome::islands(window.scale, 42.0);
        }
        driven.workspace.frame(&window);
        let viewport = driven.workspace.islands(&window);
        let Some(places) = driven.workspace.terminal_places(&viewport) else {
            hidden += 1;
            assert_eq!(driven.workspace.lower_height(&viewport), 0.0);
            continue;
        };
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            width: viewport.width as f32,
            height: viewport.height as f32,
        };
        assert!(
            places.area.y >= 0.0 && holds(&whole, &places.area),
            "{window:?}"
        );
        let lines = Rect {
            height: places.line * f32::from(places.size.rows),
            ..places.text
        };
        assert!(places.size.rows >= 1 && places.size.columns >= 2);
        assert!(lines.y + lines.height <= places.area.y + places.area.height + 0.5);
        // In a window wide enough for them the buttons and the lines lie in
        // the island, side by side.
        if places.area.width >= 200.0 * window.scale {
            assert!(holds(&places.area, &lines), "{window:?}");
            let hide = (places.area.x + places.area.width - 1.0, places.area.y + 1.0);
            assert_eq!(places.target(hide), Target::Empty);
            let (add, more) = (&places.add, &places.more);
            assert!(holds(&places.area, add) && holds(&places.area, more));
            assert!(add.x + add.width <= more.x + 0.5, "{window:?}");
        }
    }
    assert!((1..450).contains(&hidden), "{hidden}");
}

#[test]
fn the_names_give_way_in_a_narrow_window() {
    let (_place, mut driven) = Driven::with_terminal("narrow");
    for _ in 0..5 {
        driven.run(Command::StartShell(1));
    }
    let names = |driven: &mut Driven, width: u32| {
        let window = Viewport {
            width,
            ..whole_window()
        };
        let frame = driven.workspace.frame(&window);
        let viewport = driven.workspace.islands(&window);
        let places = driven.workspace.terminal_places(&viewport).expect("places");
        let head = places.area.y..places.text.y;
        let glyphs = frame.glyphs.iter();
        let glyphs =
            glyphs.filter(|glyph| glyph.x > places.area.x && head.contains(&glyph.baseline));
        crate::workspace::driven::rows_of(glyphs).concat()
    };
    let wide = names(&mut driven, 1200);
    let expected = "One \u{D7} Two \u{D7} Two 2 \u{D7} Two 3 \u{D7} Two 4 \u{D7} Two 5 \u{D7}";
    assert_eq!(wide, expected);
    let narrow = names(&mut driven, 700);
    assert!(narrow.contains('\u{2026}'), "{narrow}");
    // Every cross stays.
    assert_eq!(narrow.matches('\u{D7}').count(), 6);
}

#[test]
fn a_name_shows_whole_where_it_has_room() {
    // Also in a font whose letters take parts of a pixel.
    let (_place, mut driven) = Driven::with_terminal("whole-name");
    for width in 0..40_u8 {
        let mut window = whole_window();
        window.interface.cell_width = 7.0 + f32::from(width) * 0.05;
        driven.workspace.frame(&window);
        let viewport = driven.workspace.islands(&window);
        let places = driven.workspace.terminal_places(&viewport);
        let places = format!("{:?}", places.expect("places"));
        assert!(places.contains("\"One\""), "{width}: {places}");
    }
}

#[test]
fn the_cursor_of_the_text_steps_back_while_a_terminal_has_the_keys() {
    let (_place, mut driven) = Driven::with_terminal("two-cursors");
    let palette = whole_window().palette();
    driven.says(0, "\x1B[?25l");
    let cursors = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let quads = frame.layers.iter().flat_map(|layer| &layer.quads);
        let own = quads.filter(|quad| [palette.cursor, palette.dim].contains(&quad.color));
        own.map(|quad| quad.color).collect::<Vec<_>>()
    };
    assert_eq!(cursors(&mut driven), [palette.dim]);
    driven.workspace.keys = Keys::Text;
    assert_eq!(cursors(&mut driven), [palette.cursor]);
}

/// Nothing is typed at the cursor of a terminal without the keys, so the system puts nothing
/// beside it, also where the cursor of the text is out of sight.
#[test]
fn a_terminal_without_the_keys_has_no_cursor_to_type_at() {
    let (_place, mut driven) = Driven::with_terminal("cursor-keys");
    driven.says(0, "abc");
    let caret = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        frame.active_caret().map(|caret| caret.rect.y)
    };
    let own = caret(&mut driven).expect("that of the terminal");
    driven.workspace.keys = Keys::Text;
    for _ in 0..60 {
        driven.key(Key::Enter);
    }
    assert!(caret(&mut driven).is_some_and(|text| text < own));
    driven.send(&turn(-100.0, 500.0, 100.0));
    assert_eq!(caret(&mut driven), None);
}

/// What an input method composes lies over the lines at the cursor, because those are the
/// program's.
#[test]
fn a_composition_lies_over_the_lines_of_a_program() {
    use crate::composition::Composition;
    let (_place, mut driven) = Driven::with_terminal("composing");
    let palette = whole_window().palette();
    driven.says(0, "abcdefgh\x1B[1;4H");
    let before = driven.workspace.frame(&whole_window());
    let caret = before.active_caret().expect("a cursor").rect;
    let composed = Composition::new("\u{65E5}\u{672C}", 0..0, 1);
    driven.send(&Event::Composition(composed));
    let frame = driven.workspace.frame(&whole_window());
    let with = |character: char| {
        let has = |layer: &Layer| layer.glyphs.iter().any(|own| own.character == character);
        frame.layers.iter().rposition(has).expect("a layer")
    };
    assert!(with('\u{65E5}') > with('d'), "it is drawn after the lines");
    let own = &frame.layers[with('\u{65E5}')];
    let signs: Vec<char> = own.glyphs.iter().map(|glyph| glyph.character).collect();
    assert_eq!(signs, ['\u{65E5}', '\u{672C}']);
    assert_eq!((own.font, own.glyphs[0].x), (FontUse::TERMINAL, caret.x));
    let ground = own.quads[0];
    let expected = (caret.x, caret.y, 32.0, caret.height, palette.background);
    let Quad { rect, color, .. } = ground;
    assert_eq!((rect.x, rect.y, rect.width, rect.height, color), expected);
    // The lines below it stay as they are.
    let shown = driven.lines_shown();
    assert_eq!(shown.glyph('e').x, shown.glyph('d').x + 8.0);
    let now = frame.active_caret().expect("a cursor");
    assert_eq!(now.rect.x, caret.x + 16.0);
    assert_eq!(now.composed.map(|area| area.x), Some(caret.x));
    // The program gets nothing before it is typed.
    assert_eq!(driven.says(0, ""), "");
    driven.send(&Event::Composition(None));
    assert_eq!(driven.workspace.frame(&whole_window()), before);
    driven.send(&Event::Text("\u{65E5}\u{672C}".to_owned()));
    assert_eq!(driven.says(0, ""), "\u{65E5}\u{672C}");
}

/// The search bar stays open while a terminal has the keys, and shows nothing of it.
#[test]
fn a_composition_for_a_terminal_shows_in_no_field() {
    use crate::composition::Composition;
    let (_place, mut driven) = Driven::with_terminal("composing-bar");
    driven.says(0, "abc");
    driven.run(Command::Find);
    driven.typed("fn");
    let signs = |driven: &mut Driven| {
        let frame = driven.workspace.frame(&whole_window());
        let glyphs = crate::testing::glyphs_of(&frame);
        let signs = glyphs.iter().filter(|glyph| glyph.character == '\u{65E5}');
        let caret = frame.active_caret().expect("a cursor");
        (
            signs.count(),
            caret.composed.is_some_and(|area| area.y > 300.0),
        )
    };
    driven.send(&Event::Composition(Composition::new("\u{65E5}", 0..0, 1)));
    assert_eq!(signs(&mut driven), (1, false));
    driven.send(&Event::Composition(None));
    driven.run(Command::ToggleTerminal);
    assert!(driven.workspace.has_terminal_keys());
    driven.send(&Event::Composition(Composition::new("\u{65E5}", 0..0, 1)));
    assert_eq!(signs(&mut driven), (1, true));
}
