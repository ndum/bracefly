use std::sync::Arc;

use super::{
    ATLAS_SIZE, COLOR_ATLAS_SIZE, Face, Fonts, GlyphAtlas, GlyphBitmap, GlyphTextures, Instance,
    LARGEST_ATLAS, Pixels, PlacedGlyph, REST, ShapedText,
};
use crate::fonts::Widths;
use crate::frame::{
    Color, Family, FontMetrics, FontUse, Frame, Glyph, Layer, Mark, Print, Quad, Rect, Viewport,
};
use crate::icons::{CellSign, Icon};
use crate::pictures::Bitmap;
use crate::theme::Appearance;

/// The font for code, a second one, and those that the system names for the
/// characters they lack: one with colours and one without.
const MONO: Face = Face(0);
const OTHER: Face = Face(1);
const EMOJI: Face = Face(2);
const SYMBOLS: Face = Face(3);
/// The bold one, which counts how often it is asked for.
const STRONG: Face = Face(4);

/// Textures that note their sizes and where each glyph goes, with its width.
#[derive(Default)]
struct TestTextures {
    sides: Vec<(Pixels, u32)>,
    uploads: Vec<(u32, u32, u32)>,
    colors: Vec<(u32, u32, u32)>,
    /// Whether the next change of a size fails.
    is_broken: bool,
}

impl TestTextures {
    /// The sizes that the texture for `pixels` had.
    fn sides(&self, pixels: Pixels) -> Vec<u32> {
        let sides = self.sides.iter().filter(|(kind, _)| *kind == pixels);
        sides.map(|(_, side)| *side).collect()
    }
}

impl GlyphTextures for TestTextures {
    type Error = ();

    fn resize(&mut self, pixels: Pixels, side: u32) -> Result<(), ()> {
        if std::mem::take(&mut self.is_broken) {
            return Err(());
        }
        self.sides.push((pixels, side));
        match pixels {
            Pixels::Coverage => self.uploads.clear(),
            Pixels::Color => self.colors.clear(),
        }
        Ok(())
    }

    fn upload(&mut self, x: u32, y: u32, bitmap: &GlyphBitmap) -> Result<(), ()> {
        assert_eq!(
            bitmap.data.len(),
            (bitmap.width * bitmap.height * bitmap.pixels.bytes()) as usize
        );
        let uploads = match bitmap.pixels {
            Pixels::Coverage => &mut self.uploads,
            Pixels::Color => &mut self.colors,
        };
        uploads.push((x, y, bitmap.width));
        Ok(())
    }
}

/// What a font rasterised: at which size, which glyphs at which places, and
/// whether in their colours.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    face: Face,
    size: f32,
    glyphs: Vec<(u16, f32, f32)>,
    in_color: bool,
}

/// Fonts whose glyphs are squares as wide as their number, but for the ones
/// without ink. Capital letters are 900 pixels wide and more, and an umlaut
/// has no room in the smallest atlas. They count what they are asked.
#[derive(Default)]
struct TestFonts {
    interface: Face,
    text: Face,
    drawn: Vec<Drawn>,
    shaped: Vec<String>,
    substituted: Vec<(String, bool)>,
    signs: Vec<char>,
    strong: usize,
}

/// The number of the glyphs without ink: a space, and the one that a ligature
/// leaves in the cells before it.
const SPACE: u16 = 1;
const EMPTY: u16 = 2;

/// The ligature of `->`, and the one of `=>`, which moves up a little there and
/// stays in its place in `0>`.
const ARROW: u16 = 45;
const RAISED: u16 = 46;

impl Fonts for TestFonts {
    fn face(&mut self, font: FontUse) -> Face {
        match (font.is_bold, font.family) {
            (true, _) => {
                self.strong += 1;
                STRONG
            }
            (false, Family::Interface) => self.interface,
            (false, Family::Text | Family::Terminal) => self.text,
        }
    }

    fn glyph(&mut self, face: Face, character: char) -> (u16, f32) {
        let number = match character {
            ' ' => SPACE,
            'a'..='z' => 10 + character as u16 - 'a' as u16,
            '0'..='9' => 48 + character as u16 - '0' as u16,
            '-' => 40,
            '>' => 41,
            '=' => 42,
            '!' => 43,
            'A'..='Z' => 900 + character as u16 - 'A' as u16,
            'Ä' => 1100,
            _ => 0,
        };
        match (face, character) {
            // An accent has no advance.
            (MONO, '\u{301}') => (50, 0.0),
            // A font for code can have a narrow glyph for a wide character.
            (MONO, '\u{4E01}' | '\u{4E02}' | '\u{26A1}') => (60, 0.5),
            (MONO, '\u{E0A0}') => (62, 0.5),
            // The second font has the same advance, so that two sizes and two
            // fonts can be told apart, and no capital letters.
            (OTHER | STRONG, 'a'..='z' | ' ') => (number, 0.5),
            // One for Japanese has wide glyphs for signs, for marks and for
            // what it lacks, and emoji without colours.
            (OTHER, '\u{3B1}' | '\u{3B2}') => (61, 1.0),
            (OTHER, '\u{301}') => (51, 0.5),
            (OTHER, '\u{4E01}' | '\u{2764}') => (63, 1.0),
            (EMOJI, '\u{26A1}') => (70, 1.25),
            (EMOJI, '\u{1F44D}') => (71, 1.25),
            (EMOJI, '\u{2764}') => (72, 1.0),
            (EMOJI, '\u{1F468}') => (400, 1.0),
            (SYMBOLS, '\u{6F22}' | '\u{4E01}') => (80, 1.0),
            (SYMBOLS, '\u{2713}') => (81, 0.75),
            (SYMBOLS, '\u{2759}') => (82, 0.25),
            (SYMBOLS, '\u{F115}') => (85, 0.625),
            (SYMBOLS, 'a') => (83, 0.5),
            (SYMBOLS, '\u{26A1}' | '\u{3B1}') => (84, 0.625),
            (OTHER, _) => (0, 1.0),
            (MONO, _) => (number, 0.5),
            _ => (0, 0.5),
        }
    }

    fn substitute(&mut self, text: &str, in_color: bool) -> Option<Face> {
        self.substituted.push((text.to_owned(), in_color));
        if in_color {
            return Some(EMOJI);
        }
        match text.chars().next()? {
            '\u{6F22}' | '\u{2713}' | '\u{2759}' | 'a' => Some(SYMBOLS),
            '\u{4E01}' | '\u{26A1}' | '\u{3B1}' => Some(SYMBOLS),
            // A font that turns out not to have the character.
            '\u{2714}' => Some(SYMBOLS),
            _ => None,
        }
    }

    fn sign(&mut self, character: char) -> Option<Face> {
        self.signs.push(character);
        (character == '\u{F115}').then_some(SYMBOLS)
    }

    fn shape(&mut self, face: Face, text: &str) -> Option<ShapedText> {
        self.shaped.push(text.to_owned());
        if text.contains('!') {
            return None;
        }
        let mut shaped = ShapedText::default();
        let mut place = |index, x: f32, y| shaped.glyphs.push(PlacedGlyph { index, x, y });
        let mut previous = ' ';
        let mut advance = 0.0;
        for (at, character) in text.char_indices() {
            let (index, width) = self.glyph(face, character);
            if index == 0 {
                continue;
            }
            match (previous, character) {
                // The accent sits up and to the right of its letter, or beside it.
                (_, '\u{301}') if width == 0.0 => place(index, advance - 0.375, 0.25),
                (_, '\u{301}') => place(index, advance, 0.25),
                (_, '-' | '=') if text[at + 1..].starts_with('>') => place(EMPTY, advance, 0.0),
                ('-', '>') => place(ARROW, advance, 0.0),
                ('=', '>') => place(RAISED, advance - 0.125, 0.125),
                ('0', '>') => place(RAISED, advance, 0.0),
                // Three equal signs come out wider than their cells.
                ('=', '=') => place(index, advance + 0.5, 0.0),
                _ => place(index, advance, 0.0),
            }
            advance += width;
            previous = character;
        }
        shaped.advance = advance + if text.contains("===") { 0.5 } else { 0.0 };
        Some(shaped)
    }

    fn rasterize(
        &mut self,
        face: Face,
        size: f32,
        glyphs: &[PlacedGlyph],
        in_color: bool,
    ) -> Option<GlyphBitmap> {
        let places = glyphs.iter().map(|glyph| (glyph.index, glyph.x, glyph.y));
        self.drawn.push(Drawn {
            face,
            size,
            glyphs: places.collect(),
            in_color,
        });
        let side = glyphs.iter().map(|glyph| glyph.index).max();
        let side = u32::from(side.expect("a glyph"));
        if side <= u32::from(EMPTY) {
            return None;
        }
        let pixels = if in_color {
            Pixels::Color
        } else {
            Pixels::Coverage
        };
        Some(GlyphBitmap {
            left: 1,
            top: -9,
            width: side,
            height: side,
            pixels,
            data: vec![255; (side * side * pixels.bytes()) as usize],
        })
    }
}

/// The measures of a font of `size`, whose cells are half as wide.
fn metrics(size: f32) -> FontMetrics {
    FontMetrics {
        size,
        cell_width: size / 2.0,
        line_height: size,
        ascent: size,
        height: size,
        widths: None,
        is_bold: false,
    }
}

/// A window whose two fonts have the size of `text` and `interface`.
fn viewport(interface: f32, text: f32) -> Viewport {
    Viewport {
        interface: metrics(interface),
        text: metrics(text),
        terminal: metrics(text),
        ..Viewport::default()
    }
}

fn glyph(character: char, x: f32) -> Glyph {
    Glyph {
        character,
        x,
        baseline: 20.4,
        color: Color::rgb(255, 0, 0),
    }
}

/// The characters of `text` in cells of eight pixels from `x` on, a mark in
/// that of the character before it.
fn glyphs(text: &str, mut x: f32) -> Vec<Glyph> {
    let mut glyphs: Vec<Glyph> = Vec::new();
    for cluster in crate::unicode::clusters(text) {
        glyphs.extend(cluster.chars().map(|character| glyph(character, x)));
        x += 8.0 * f32::from(u8::try_from(crate::unicode::cells(cluster)).unwrap());
    }
    glyphs
}

fn frame(glyphs: Vec<Glyph>) -> Frame {
    Frame {
        background: Color::rgb(1, 2, 3),
        quads: vec![Quad {
            rect: Rect {
                x: 0.0,
                y: 16.0,
                width: 100.0,
                height: 16.0,
            },
            color: Color::rgb(0, 0, 255),
            ..Quad::default()
        }],
        glyphs,
        ..Frame::default()
    }
}

/// A window with its fonts and textures.
#[derive(Default)]
struct Window {
    atlas: GlyphAtlas,
    fonts: TestFonts,
    textures: TestTextures,
}

impl Window {
    fn draw(&mut self, frame: &Frame, viewport: &Viewport) -> Vec<Instance> {
        let Self {
            atlas,
            fonts,
            textures,
        } = self;
        // What the frame before left in the list does not stay.
        let mut instances = vec![Instance::default(); 3];
        atlas
            .instances(frame, viewport, fonts, textures, &mut instances)
            .unwrap();
        instances
    }

    /// Draws `glyphs` with cells of eight pixels; returns the instances of
    /// the glyphs.
    fn draw_glyphs(&mut self, glyphs: Vec<Glyph>) -> Vec<Instance> {
        let frame = frame(glyphs);
        self.draw(&frame, &viewport(16.0, 16.0)).split_off(1)
    }

    /// Draws `glyphs` in `viewport`.
    fn draw_view(&mut self, glyphs: &[Glyph], viewport: &Viewport) {
        let frame = frame(glyphs.to_vec());
        self.draw(&frame, viewport);
    }

    /// The glyphs that were rasterised since the last call.
    fn drawn(&mut self) -> Vec<Drawn> {
        std::mem::take(&mut self.fonts.drawn)
    }
}

/// One glyph rasterised in the font `face` without colours.
fn one(face: Face, size: f32, index: u16, x: f32, y: f32) -> Drawn {
    Drawn {
        face,
        size,
        glyphs: vec![(index, x, y)],
        in_color: false,
    }
}

#[test]
fn glyphs_are_rasterised_once_per_quarter_pixel_and_placed_on_the_baseline() {
    let mut window = Window::default();
    let frame = frame(vec![
        glyph('a', 10.0),
        glyph('a', 20.1),
        glyph(' ', 30.0),
        glyph('a', 40.6),
        glyph('a', 50.0),
    ]);
    let instances = window.draw(&frame, &viewport(13.0, 13.0));
    // The quad first, then four glyphs; the space has no ink.
    assert_eq!(instances.len(), 5);
    assert_eq!(instances[0].atlas, [0.0; 4]);
    let once = [
        one(MONO, 13.0, 10, 0.0, 0.0),
        one(MONO, 13.0, SPACE, 0.0, 0.0),
        one(MONO, 13.0, 10, 0.5, 0.0),
    ];
    assert_eq!(window.drawn(), once);
    assert_eq!(window.textures.uploads, [(0, 0, 10), (11, 0, 10)]);
    // The origin moves to the whole pixel; the bitmap sits one pixel right
    // of it and nine above the rounded baseline.
    assert_eq!(instances[1].rect, [11.0, 11.0, 10.0, 10.0]);
    assert_eq!(instances[1].atlas, [0.0, 0.0, 10.0, 10.0]);
    assert_eq!(instances[3].rect, [41.0, 11.0, 10.0, 10.0]);
    assert_eq!(instances[3].atlas, [11.0, 0.0, 10.0, 10.0]);
    assert_eq!(instances[4].atlas, instances[1].atlas);
    assert_eq!(instances[1].color, [1.0, 0.0, 0.0, 1.0]);

    // The next frame finds every glyph in the atlas; a new size empties it.
    assert_eq!(window.draw(&frame, &viewport(13.0, 13.0)), instances);
    assert_eq!(window.drawn(), []);
    window.draw(&frame, &viewport(26.0, 13.0));
    assert_eq!(window.drawn().len(), 3);
    assert_eq!(window.textures.uploads[2..], [(0, 0, 10), (11, 0, 10)]);
    assert_eq!(window.textures.sides, [(Pixels::Coverage, ATLAS_SIZE)]);
}

#[test]
fn every_part_of_a_frame_is_set_in_its_font() {
    let layer = |font: FontUse, x: f32| Layer {
        font,
        glyphs: vec![glyph('a', x)],
        ..Layer::default()
    };
    let frame = Frame {
        layers: vec![
            layer(FontUse::TEXT, 0.0),
            layer(FontUse::INTERFACE, 20.0),
            layer(FontUse::TEXT, 40.0),
        ],
        glyphs: vec![glyph('b', 60.0)],
        overlay: layer(FontUse::INTERFACE, 80.0),
        ..Frame::default()
    };
    let mut window = Window::default();
    let instances = window.draw(&frame, &viewport(13.0, 20.0));
    let left: Vec<_> = instances.iter().map(|instance| instance.rect[0]).collect();
    assert_eq!(left, [1.0, 21.0, 41.0, 61.0, 81.0], "in their order");
    assert_eq!(
        window.drawn(),
        [
            one(MONO, 20.0, 10, 0.0, 0.0),
            one(MONO, 13.0, 10, 0.0, 0.0),
            one(MONO, 13.0, 11, 0.0, 0.0),
        ]
    );
    // Both fonts share what they have when they are the same one.
    window.draw(&frame, &viewport(20.0, 20.0));
    let shared = [one(MONO, 20.0, 10, 0.0, 0.0), one(MONO, 20.0, 11, 0.0, 0.0)];
    assert_eq!(window.drawn(), shared);
    // Another font of the text at the same size is another one, and so is
    // another width of its cells.
    window.fonts.text = OTHER;
    window.draw(&frame, &viewport(20.0, 20.0));
    let faces = window.drawn().into_iter().map(|drawn| drawn.face);
    assert_eq!(faces.collect::<Vec<_>>(), [OTHER, MONO, MONO]);
    let mut wider = viewport(20.0, 20.0);
    wider.text.cell_width = 12.0;
    window.draw(&frame, &wider);
    assert_eq!(window.drawn()[0], one(OTHER, 20.0, 10, 1.0, 0.0));
    window.draw(&frame, &wider);
    assert_eq!(window.drawn(), []);
}

#[test]
fn a_layer_is_cut_off_at_the_edges_of_its_clip() {
    let quad = |x: f32, y: f32| Quad {
        rect: Rect {
            x,
            y,
            width: 10.0,
            height: 10.0,
        },
        color: Color::rgb(0, 0, 255),
        ..Quad::default()
    };
    let mut layer = Layer {
        // The edges count as the pixels 4, 12, 30 and 25.
        clip: Some(Rect {
            x: 4.3,
            y: 11.8,
            width: 25.4,
            height: 13.1,
        }),
        // Cut on the left and above, on the right and below, whole, and
        // outside on each side.
        quads: vec![
            quad(0.0, 5.0),
            quad(25.0, 20.0),
            quad(10.0, 13.0),
            quad(-6.0, 13.0),
            quad(30.0, 13.0),
            quad(10.0, 2.0),
            quad(10.0, 25.0),
        ],
        // The glyphs of ten pixels begin a pixel right of their origin
        // and nine above the baseline at 20, and so does the emoji of 71.
        glyphs: vec![
            glyph('a', 0.0),
            glyph('a', 22.0),
            glyph('a', 40.0),
            glyph('\u{1F44D}', -10.0),
        ],
        ..Layer::default()
    };
    let instances = |layer: &Layer| {
        let frame = Frame {
            layers: vec![layer.clone()],
            quads: vec![quad(0.0, 0.0)],
            ..Frame::default()
        };
        Window::default().draw(&frame, &viewport(13.0, 13.0))
    };
    let cut = instances(&layer);
    let places: Vec<_> = cut
        .iter()
        .map(|instance| (instance.rect, instance.atlas))
        .collect();
    assert_eq!(
        places,
        [
            ([4.0, 12.0, 6.0, 3.0], [0.0; 4]),
            ([25.0, 20.0, 5.0, 5.0], [0.0; 4]),
            ([10.0, 13.0, 10.0, 10.0], [0.0; 4]),
            // The texels go with the pixels.
            ([4.0, 12.0, 7.0, 9.0], [3.0, 1.0, 7.0, 9.0]),
            ([23.0, 12.0, 7.0, 9.0], [0.0, 1.0, 7.0, 9.0]),
            // Those of the second atlas are still told by the sign.
            ([4.0, 12.0, 26.0, 13.0], [13.0, 1.0, 26.0, -13.0]),
            // The frame's own quads come after the text and are whole.
            ([0.0, 0.0, 10.0, 10.0], [0.0; 4]),
        ]
    );
    layer.clip = None;
    assert_eq!(instances(&layer).len(), 12);
}

#[test]
fn a_full_atlas_is_emptied_once_and_the_frame_placed_again() {
    // A glyph of 900 texels leaves room for one of them per shelf and one
    // shelf, so the second wide glyph of a frame does not fit.
    let mut window = Window::default();
    window.draw_glyphs(vec![glyph('A', 0.0)]);
    assert_eq!(window.textures.uploads, [(0, 0, 900)]);
    let instances = window.draw_glyphs(vec![glyph('a', 0.0), glyph('A', 0.25)]);
    // 'a' went next to the first A, the A at a quarter found no room, the
    // atlas was emptied, and both were placed again from the corner.
    assert_eq!(
        window.textures.uploads[1..],
        [(901, 0, 10), (0, 0, 10), (11, 0, 900)]
    );
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0].atlas, [0.0, 0.0, 10.0, 10.0]);
    assert_eq!(instances[1].atlas, [11.0, 0.0, 900.0, 900.0]);
    assert_eq!(
        window.textures.sides(Pixels::Coverage),
        [ATLAS_SIZE],
        "it did not grow"
    );
}

#[test]
fn another_glyph_in_the_place_of_one_before_counts_as_a_change() {
    let size = (200, 100);
    let mut window = Window::default();
    // The A leaves no room for the next one, which then takes its place.
    let mut instances = window.draw_glyphs(vec![glyph('A', 0.0)]);
    let background = Color::rgb(0, 0, 0);
    let first = window.atlas.bands(background, &instances, size);
    let same = window.atlas.bands(background, &instances, size);
    assert_eq!(same.changed_rows(&first), Some(vec![]));
    let next = window.draw_glyphs(vec![glyph('B', 0.0)]);
    assert_eq!(next[0].atlas[..2], instances[0].atlas[..2]);
    // Were they as wide, nothing but the atlas could tell.
    instances[0].rect = next[0].rect;
    instances[0].atlas = next[0].atlas;
    assert_eq!(instances, next);
    let changed = window.atlas.bands(background, &next, size);
    assert_eq!(changed.changed_rows(&first), None);
}

#[test]
fn the_atlas_grows_for_the_glyphs_of_one_frame_and_is_small_again_after() {
    let letter = |index: u8| glyph(char::from(b'A' + index), 8.0 * f32::from(index));
    let mut window = Window::default();
    let draw = |window: &mut Window, count: u8, size: f32| {
        let frame = frame((0..count).map(letter).collect());
        window.draw(&frame, &viewport(size, size)).len() - frame.quads.len()
    };
    // One of the wide glyphs has room in the smallest atlas, four in the
    // next and sixteen in the largest.
    assert_eq!(draw(&mut window, 4, 13.0), 4);
    assert_eq!(window.textures.sides(Pixels::Coverage), [1024, 2048]);
    assert_eq!(
        window.textures.uploads,
        [(0, 0, 900), (901, 0, 901), (0, 902, 902), (903, 902, 903)]
    );
    // The frame before has filled it, and this one fits alone.
    assert_eq!(draw(&mut window, 3, 13.0), 3);
    assert_eq!(window.textures.sides.len(), 2);
    assert_eq!(window.textures.uploads.len(), 4);
    assert_eq!(draw(&mut window, 20, 13.0), 16, "the rest has no room");
    let sides = [1024, 2048, LARGEST_ATLAS];
    assert_eq!(window.textures.sides(Pixels::Coverage), sides);
    assert_eq!(draw(&mut window, 1, 14.0), 1);
    let sides = [1024, 2048, LARGEST_ATLAS, ATLAS_SIZE];
    assert_eq!(window.textures.sides(Pixels::Coverage), sides);
    // The first frame gives it its size, also in a font without one.
    let mut window = Window::default();
    assert_eq!(draw(&mut window, 1, 0.0), 1);
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE]);
    // It grows for a single glyph, too.
    window.draw(&frame(vec![glyph('Ä', 0.0)]), &viewport(1.0, 1.0));
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE, 2048]);
    assert_eq!(window.textures.uploads, [(0, 0, 1100)]);
}

#[test]
fn a_texture_that_the_system_does_not_give_is_asked_for_again() {
    let mut window = Window::default();
    let wide = frame(vec![glyph('A', 0.0), glyph('B', 8.0)]);
    window.draw(&frame(vec![glyph('a', 0.0)]), &viewport(13.0, 13.0));
    window.textures.is_broken = true;
    let Window {
        atlas,
        fonts,
        textures,
    } = &mut window;
    let mut instances = Vec::new();
    let failed = atlas.instances(
        &wide,
        &viewport(13.0, 13.0),
        fonts,
        textures,
        &mut instances,
    );
    assert_eq!(failed, Err(()));
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE]);
    assert_eq!(window.draw(&wide, &viewport(13.0, 13.0)).len(), 3);
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE, 2048]);
    assert_eq!(window.textures.uploads, [(0, 0, 900), (901, 0, 901)]);
}

#[test]
fn another_device_gets_the_glyphs_of_the_next_frame() {
    let size = (200, 100);
    let background = Color::rgb(0, 0, 0);
    let mut window = Window::default();
    window.draw_glyphs(glyphs("xyz", 0.0));
    let text = || glyphs("a\u{301}->\u{1F44D}", 0.0);
    let before = window.draw_glyphs(text());
    let first = window.atlas.bands(background, &before, size);
    let found = (window.fonts.shaped.len(), window.fonts.substituted.len());
    assert!(found.0 > 0 && found.1 > 0, "{found:?}");
    window.drawn();

    window.atlas.forget_textures();
    window.textures = TestTextures::default();
    let after = window.draw_glyphs(text());
    let sides = [
        (Pixels::Coverage, ATLAS_SIZE),
        (Pixels::Color, COLOR_ATLAS_SIZE),
    ];
    assert_eq!(window.textures.sides, sides);
    // They lie where they would in a new window, without those of the frames
    // before, and no font is asked again how they look.
    let mut other = Window::default();
    assert_eq!(after, other.draw_glyphs(text()));
    assert_ne!(after, before);
    assert_eq!(window.textures.uploads, other.textures.uploads);
    assert_eq!(window.textures.colors, other.textures.colors);
    assert_eq!(window.drawn(), other.drawn());
    let again = (window.fonts.shaped.len(), window.fonts.substituted.len());
    assert_eq!(again, found);
    // All of the window counts as changed.
    let bands = window.atlas.bands(background, &after, size);
    assert_eq!(bands.changed_rows(&first), None);
    // The frame after it finds them.
    assert_eq!(window.draw_glyphs(text()), after);
    assert_eq!(window.drawn(), []);
}

#[test]
fn glyphs_with_colours_have_an_atlas_of_their_own() {
    let mut window = Window::default();
    window.draw_glyphs(glyphs("a", 0.0));
    assert_eq!(window.textures.sides(Pixels::Color), [], "none before");
    let instances = window.draw_glyphs(glyphs("ab\u{1F44D}", 0.0));
    assert_eq!(window.textures.sides(Pixels::Color), [COLOR_ATLAS_SIZE]);
    assert_eq!(window.textures.colors, [(0, 0, 71)]);
    assert_eq!(window.textures.uploads, [(0, 0, 10), (11, 0, 11)]);
    // The sign tells the shader which one it is.
    assert_eq!(instances[2].rect, [17.0, 11.0, 71.0, 71.0]);
    assert_eq!(instances[2].atlas, [0.0, 0.0, 71.0, -71.0]);

    // One of 400 texels does not fit beside another one, so both atlases
    // begin again, and the one for colours grows for the glyphs of one frame.
    let man = '\u{1F468}';
    window.drawn();
    window.draw_glyphs(vec![glyph('c', 0.0), glyph(man, 8.0)]);
    assert_eq!(window.textures.colors, [(0, 0, 71), (72, 0, 400)]);
    window.draw_glyphs(vec![glyph('c', 0.0), glyph(man, 8.25)]);
    assert_eq!(window.textures.colors[2..], [(0, 0, 400)]);
    assert_eq!(window.textures.uploads[2..], [(23, 0, 12), (0, 0, 12)]);
    assert_eq!(window.textures.sides(Pixels::Color), [COLOR_ATLAS_SIZE]);
    window.draw_glyphs(vec![glyph(man, 8.25), glyph(man, 8.5)]);
    assert_eq!(window.textures.sides(Pixels::Color), [512, 1024]);
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE]);
    assert_eq!(window.textures.colors, [(0, 0, 400), (401, 0, 400)]);

    // It is small again, but still there, after a change of a font, and of no
    // size where no glyph with colours showed.
    window.draw(&frame(glyphs("a", 0.0)), &viewport(13.0, 13.0));
    assert_eq!(window.textures.sides(Pixels::Color), [512, 1024, 512]);
    window.draw(&frame(glyphs("a", 0.0)), &viewport(14.0, 14.0));
    assert_eq!(window.textures.sides.len(), 4);
}

#[test]
fn a_cluster_is_one_bitmap() {
    let mut window = Window::default();
    let instances = window.draw_glyphs(glyphs("a\u{301}ba\u{301}", 0.0));
    let left: Vec<_> = instances.iter().map(|instance| instance.rect[0]).collect();
    assert_eq!(left, [1.0, 9.0, 17.0]);
    assert_eq!(instances[0].atlas, instances[2].atlas);
    let accent = Drawn {
        // An eighth of the size right of the letter and a quarter above it.
        glyphs: vec![(10, 0.0, 0.0), (50, 2.0, 4.0)],
        ..one(MONO, 16.0, 0, 0.0, 0.0)
    };
    assert_eq!(window.drawn(), [accent, one(MONO, 16.0, 11, 0.0, 0.0)]);
    assert_eq!(window.fonts.shaped, ["a\u{301}"], "a character needs none");
    assert_eq!(window.fonts.substituted, []);
    // The places between two pixels belong to the whole.
    window.draw_glyphs(glyphs("a\u{301}", 0.75));
    assert_eq!(window.drawn()[0].glyphs, [(10, 0.75, 0.0), (50, 2.75, 4.0)]);
}

/// A window can show more of them at once than are kept, such as a table of all Chinese
/// characters. They are found anew once, and not for every frame.
#[test]
fn a_window_that_shows_very_many_looks_keeps_them() {
    let mut window = Window::default();
    let text: String = (0..super::looks::MOST_LOOKS * 2)
        .map(|number| char::from_u32(0x6F22 + u32::try_from(number).expect("a few")))
        .map(|character| character.expect("a character"))
        .collect();
    let mut found = |text: &str| {
        window.fonts.substituted.clear();
        window.draw_glyphs(glyphs(text, 0.0));
        window.fonts.substituted.len()
    };
    let count = text.chars().count();
    assert_eq!(found("\u{2713}"), 1);
    let frames: Vec<usize> = (0..5).map(|_| found(&text)).collect();
    // The first of these frames does not know yet how many there are.
    assert_eq!(frames, [count, count, 0, 0, 0]);
    // With a few others they are still among the known.
    let more = text.clone() + "\u{2713}";
    assert_eq!([found(&more), found(&text)], [1, 0]);
}

#[test]
fn a_cluster_with_very_many_marks_shows_some_of_them() {
    let mut window = Window::default();
    let marks = |count: usize| format!("a{}", "\u{301}".repeat(count));
    window.draw_glyphs(glyphs(&marks(31), 0.0));
    assert_eq!(window.drawn()[0].glyphs.len(), 32);
    // That is the longest one there is, and what follows stays in its cell.
    let instances = window.draw_glyphs(glyphs(&(marks(31) + "b"), 0.0));
    let left: Vec<_> = instances.iter().map(|instance| instance.rect[0]).collect();
    assert_eq!(left, [1.0, 9.0]);
    assert_eq!(window.drawn(), [one(MONO, 16.0, 11, 0.0, 0.0)]);
    assert_eq!(window.fonts.shaped.len(), 1);
}

#[test]
fn the_system_shows_what_the_font_lacks_within_its_cells() {
    let mut window = Window::default();
    // As wide as its two cells, wider than its cell, and narrower.
    window.draw_glyphs(glyphs("\u{6F22}\u{2713}\u{2759}", 0.0));
    let drawn = window.drawn();
    assert_eq!(drawn[0], one(SYMBOLS, 16.0, 80, 0.0, 0.0));
    // Two thirds of the size, and up so that the middle of the capital
    // letters stays where it is.
    let [(index, x, y)] = drawn[1].glyphs[..] else {
        panic!("one glyph")
    };
    assert!((drawn[1].size - 16.0 / 1.5).abs() < 1e-3);
    assert_eq!((index, drawn[1].in_color), (81, false));
    assert!(
        x.abs() < 1e-3 && (y - 16.0 * 0.365 / 3.0).abs() < 1e-3,
        "{y}"
    );
    assert_eq!(drawn[2], one(SYMBOLS, 16.0, 82, 2.0, 0.0));
    let asked = ["\u{6F22}", "\u{2713}", "\u{2759}"].map(|text| (text.to_owned(), false));
    assert_eq!(window.fonts.substituted, asked);
    // Each is found once.
    window.draw_glyphs(glyphs("\u{2759}\u{2713}\u{6F22}", 0.0));
    assert_eq!(window.fonts.substituted.len(), 3);
    assert_eq!(window.fonts.shaped.len(), 0);

    // A cluster whose mark the font lacks moves to the other one as a whole,
    // without a sign for what that lacks, too.
    window.fonts.substituted.clear();
    window.drawn();
    window.draw_glyphs(glyphs("a\u{302}", 0.0));
    assert_eq!(window.fonts.substituted, [("a\u{302}".to_owned(), false)]);
    assert_eq!(window.drawn(), [one(SYMBOLS, 16.0, 83, 0.0, 0.0)]);
    // A joiner has no glyph and needs none.
    window.draw_glyphs(glyphs("a\u{200D}", 0.0));
    assert_eq!(window.fonts.substituted.len(), 1);
    assert_eq!(window.drawn(), [one(MONO, 16.0, 10, 0.0, 0.0)]);
}

#[test]
fn an_emoji_shows_in_its_colours_whatever_the_font_has_for_it() {
    let mut window = Window::default();
    // The font for code has this one, but only as wide as a letter.
    window.draw_glyphs(glyphs("\u{26A1}", 0.0));
    let drawn = window.drawn();
    let [(index, x, y)] = drawn[0].glyphs[..] else {
        panic!("one glyph")
    };
    assert_eq!((drawn[0].face, index), (EMOJI, 70));
    assert!(drawn[0].in_color);
    // 20 pixels wide in 16, four fifths of the size.
    assert!((drawn[0].size - 12.8).abs() < 1e-3);
    assert!(
        x.abs() < 1e-3 && (y - 16.0 * 0.365 * 0.2).abs() < 1e-3,
        "{y}"
    );

    // Another font has a heart as wide as an emoji. It shows where the text
    // asks for none, and in one cell.
    window.fonts.interface = OTHER;
    window.draw_glyphs(glyphs("\u{2764}\u{FE0F}", 0.0));
    let heart = one(EMOJI, 16.0, 72, 0.0, 0.0);
    let heart = Drawn {
        in_color: true,
        ..heart
    };
    assert_eq!(window.drawn(), [heart]);
    window.draw_glyphs(glyphs("\u{2764}", 0.0));
    assert_eq!(window.drawn()[0].face, OTHER);

    // The selector for text gives the one from the font for signs.
    window.fonts.substituted.clear();
    window.draw_glyphs(glyphs("\u{26A1}\u{FE0E}", 0.0));
    let asked = ("\u{26A1}\u{FE0E}".to_owned(), false);
    assert_eq!(window.fonts.substituted, [asked]);
    assert_eq!(window.drawn(), [one(SYMBOLS, 16.0, 84, 3.0, 0.0)]);
    // Half a flag is a sign in one cell.
    window.draw_glyphs(glyphs("\u{1F1E8}", 0.0));
    let asked = ("\u{1F1E8}".to_owned(), false);
    assert_eq!(window.fonts.substituted[1..], [asked]);
}

#[test]
fn a_glyph_for_another_number_of_cells_gives_way() {
    let mut window = Window::default();
    let shown = |window: &mut Window, text: &str| {
        window.draw_glyphs(glyphs(text, 0.0));
        let drawn = window.drawn();
        assert_eq!(drawn.len(), 1, "{text}");
        let glyphs = drawn[0].glyphs.iter().map(|glyph| glyph.0);
        (drawn[0].face, glyphs.collect::<Vec<_>>(), drawn[0].size)
    };
    // A narrow one in two cells, unless the system has no other.
    let narrow = shown(&mut window, "\u{4E01}");
    assert_eq!(narrow, (SYMBOLS, vec![80], 16.0));
    let narrow = shown(&mut window, "\u{4E02}");
    assert_eq!(narrow, (MONO, vec![60], 16.0));

    // A wide one in one cell, in the same way.
    window.fonts.interface = OTHER;
    let wide = shown(&mut window, "\u{3B1}");
    assert_eq!(wide, (SYMBOLS, vec![84], 12.8));
    let wide = shown(&mut window, "\u{3B2}");
    assert_eq!(wide, (OTHER, vec![61], 8.0));
    // One that fills its two cells stays.
    let filled = shown(&mut window, "\u{4E01}");
    assert_eq!(filled, (OTHER, vec![63], 16.0));
    // A letter whose mark takes a cell of its own.
    let beside = shown(&mut window, "a\u{301}");
    assert_eq!(beside, (SYMBOLS, vec![83], 16.0));
    // Where there is no other font for it both share the cell, with the places
    // between them at the same scale.
    window.draw_glyphs(glyphs("b\u{301}", 0.0));
    let up = 16.0 * 0.365 / 2.0;
    let beside = Drawn {
        glyphs: vec![(11, 0.0, up), (51, 4.0, up + 2.0)],
        ..one(OTHER, 8.0, 0, 0.0, 0.0)
    };
    assert_eq!(window.drawn(), [beside]);
}

#[test]
fn what_no_font_has_shows_as_a_box() {
    let mut window = Window::default();
    // In one cell, in the middle of two, and for a font that the system names
    // but that lacks the character after all.
    window.draw_glyphs(glyphs("\u{378}\u{4E00}\u{2714}", 0.0));
    let boxes = [
        one(MONO, 16.0, 0, 0.0, 0.0),
        one(MONO, 16.0, 0, 4.0, 0.0),
        one(MONO, 16.0, 0, 0.0, 0.0),
    ];
    assert_eq!(window.drawn(), boxes);
    // A character that turns the direction of the text never goes to a font
    // in which it would vanish, nor one for private use to one in which it
    // means something else.
    window.fonts.substituted.clear();
    window.draw_glyphs(glyphs("\u{202E}\u{E0A1}\u{E0A0}", 0.0));
    let private = one(MONO, 16.0, 62, 0.0, 0.0);
    let expected = [boxes[0].clone(), boxes[0].clone(), private];
    assert_eq!(window.drawn(), expected);
    assert_eq!(window.fonts.substituted, []);
    // A box as wide as two cells is made smaller like everything else.
    window.fonts.interface = OTHER;
    window.draw_glyphs(glyphs("\u{378}", 0.0));
    let small = one(OTHER, 8.0, 0, 0.0, 16.0 * 0.365 / 2.0);
    assert_eq!(window.drawn(), [small]);
}

/// A character for private use comes from a font that is made for such signs, and is
/// asked for once.
#[test]
fn a_sign_for_private_use_comes_from_a_font_for_such_signs() {
    let mut window = Window::default();
    window.draw_glyphs(glyphs("\u{F115}\u{E0A1}\u{F115}", 0.0));
    // It is made as small as its cell; what no such font has stays a box.
    let folder = one(SYMBOLS, 12.8, 85, 0.0, 1.168);
    assert_eq!(window.drawn(), [folder, one(MONO, 16.0, 0, 0.0, 0.0)]);
    window.draw_glyphs(glyphs("\u{F115}\u{E0A1}", 0.0));
    assert_eq!(window.fonts.signs, ['\u{F115}', '\u{E0A1}']);
    // The system is not asked for them: it would name one in which they mean
    // something else.
    assert_eq!(window.fonts.substituted, []);
}

/// A layer of the text with `text` in cells of eight pixels.
fn joined(text: &str) -> Layer {
    Layer {
        font: FontUse::TEXT,
        has_ligatures: true,
        glyphs: glyphs(text, 0.0),
        ..Layer::default()
    }
}

impl Window {
    /// Draws `layer` with cells of eight pixels and `glyphs` of the interface;
    /// returns the left edges of what shows.
    fn draw_layer(&mut self, layer: Layer, glyphs: Vec<Glyph>) -> Vec<f32> {
        let frame = Frame {
            layers: vec![layer],
            glyphs,
            ..Frame::default()
        };
        let instances = self.draw(&frame, &viewport(16.0, 16.0));
        instances.iter().map(|instance| instance.rect[0]).collect()
    }
}

#[test]
fn neighbours_join_in_a_layer_with_ligatures() {
    let mut window = Window::default();
    // The first sign of an arrow leaves its cell to the second one.
    let left = window.draw_layer(joined("a-> b"), glyphs("->", 40.0));
    assert_eq!(left, [1.0, 17.0, 33.0, 41.0, 49.0]);
    let signs = [10, EMPTY, ARROW, SPACE, 11, 40, 41];
    let signs = signs.map(|index| one(MONO, 16.0, index, 0.0, 0.0));
    let drawn = window.drawn();
    assert_eq!(drawn, signs, "those of the interface stand alone");
    assert_eq!(window.fonts.shaped, ["a->"], "a space ends a word");
    // A word is set once, wherever it stands, and its letters are those that
    // stand alone.
    window.draw_layer(joined("b a-> ab"), Vec::new());
    assert_eq!(window.fonts.shaped, ["a->", "ab"]);
    assert_eq!(window.drawn(), []);
    // A glyph can stand beside its cell: an eighth of the size to the left
    // and up here.
    let left = window.draw_layer(joined("=>"), Vec::new());
    assert_eq!(left, [9.0]);
    let raised = one(MONO, 16.0, RAISED, -2.0, 2.0);
    assert_eq!(window.drawn(), [raised]);
    // The same one can stand elsewhere in another word.
    let left = window.draw_layer(joined("0>"), Vec::new());
    assert_eq!(left, [1.0, 9.0]);
    let signs = [48, RAISED].map(|index| one(MONO, 16.0, index, 0.0, 0.0));
    assert_eq!(window.drawn(), signs);

    // In a layer without them nothing is set as a word.
    window.fonts.shaped.clear();
    let plain = Layer {
        has_ligatures: false,
        ..joined("a-> b")
    };
    assert_eq!(window.draw_layer(plain, Vec::new()).len(), 4);
    assert_eq!(window.fonts.shaped, [""; 0]);
}

#[test]
fn a_word_ends_with_its_colour_its_line_and_at_what_is_no_sign_of_ascii() {
    let mut window = Window::default();
    let mut words = |layer: Layer| {
        window.atlas = GlyphAtlas::new();
        window.draw_layer(layer, Vec::new());
        std::mem::take(&mut window.fonts.shaped)
    };
    assert_eq!(words(joined("ab->0")), ["ab->0"]);
    let mut layer = joined("ab->0");
    layer.glyphs[2].color = Color::rgb(0, 255, 0);
    assert_eq!(words(layer), ["ab", ">0"]);
    let mut layer = joined("ab->0");
    layer.glyphs[2].baseline += 16.0;
    assert_eq!(words(layer), ["ab", ">0"]);
    // A gap, as where a tab is drawn or a line goes on beside the window.
    let mut layer = joined("ab->0");
    for glyph in &mut layer.glyphs[3..] {
        glyph.x += 8.0;
    }
    assert_eq!(words(layer), ["ab-", ">0"]);
    // Letters with a mark and those of other scripts stay on their own.
    assert_eq!(words(joined("ab->0\u{301}ab")), ["ab->", "0\u{301}", "ab"]);
    assert_eq!(words(joined("ab\u{6F22}->")), ["ab", "->"]);
    assert_eq!(words(joined("a\u{301}b")), ["a\u{301}"]);
    assert_eq!(words(joined("a")), [""; 0]);
}

#[test]
fn a_word_that_does_not_keep_to_its_cells_shows_letter_by_letter() {
    let mut window = Window::default();
    let left = window.draw_layer(joined("a==="), Vec::new());
    assert_eq!(left, [1.0, 9.0, 17.0, 25.0]);
    let signs = [10, 42].map(|index| one(MONO, 16.0, index, 0.0, 0.0));
    assert_eq!(window.drawn(), signs);
    // The system can fail to set one, and is asked once.
    for _ in 0..2 {
        let left = window.draw_layer(joined("a!a"), Vec::new());
        assert_eq!(left, [1.0, 9.0, 17.0]);
    }
    assert_eq!(window.fonts.shaped, ["a===", "a!a"]);
}

#[test]
fn a_cell_that_differs_by_its_rounding_makes_no_other_looks() {
    let mut viewport = viewport(16.0, 16.0);
    viewport.interface.cell_width = 8.002;
    viewport.text.cell_width = 8.002;
    let mut layer = joined("->ab->a");
    let mut x = 0.0;
    for glyph in &mut layer.glyphs {
        glyph.x = x;
        x += 8.002;
    }
    let mut window = Window::default();
    let mut frame = Frame {
        layers: vec![layer],
        ..Frame::default()
    };
    window.draw(&frame, &viewport);
    let signs = [EMPTY, ARROW, 10, 11].map(|index| one(MONO, 16.0, index, 0.0, 0.0));
    assert_eq!(window.drawn(), signs);
    // The letters of the words are those that stand alone.
    frame.layers[0].has_ligatures = false;
    window.draw(&frame, &viewport);
    let signs = [40, 41].map(|index| one(MONO, 16.0, index, 0.0, 0.0));
    assert_eq!(window.drawn(), signs);
}

#[test]
fn what_was_found_does_not_grow_without_end() {
    let mut window = Window::default();
    // Boxes for characters that no font has, twenty at a time.
    let others = |from: u32| {
        let characters = (from..from + 20).map(|code| char::from_u32(code).unwrap());
        glyphs(&characters.collect::<String>(), 0.0)
    };
    for from in [0x5000, 0x5100, 0x5200] {
        assert_eq!(window.draw_glyphs(others(from)), [], "a box has no size");
    }
    assert_eq!(window.fonts.substituted.len(), 60);
    // They were too many after the third time, and are found again.
    window.draw_glyphs(others(0x5000));
    window.draw_glyphs(others(0x5000));
    assert_eq!(window.fonts.substituted.len(), 80);

    // The words, where both fonts are the same one and where they are not.
    let word = |letter: char, count: usize| joined(&letter.to_string().repeat(count));
    for text in [MONO, OTHER] {
        let mut window = Window::default();
        window.fonts.text = text;
        window.draw_layer(word('a', 60), Vec::new());
        window.draw_layer(word('b', 60), Vec::new());
        window.draw_layer(word('a', 60), Vec::new());
        assert_eq!(window.fonts.shaped.len(), 2, "both are kept");
        window.draw_layer(word('c', 60), Vec::new());
        window.draw_layer(word('a', 60), Vec::new());
        window.draw_layer(word('a', 60), Vec::new());
        assert_eq!(window.fonts.shaped.len(), 4);
        assert_eq!(window.drawn().len(), 3, "the letters are kept");
    }
}

#[test]
fn letters_with_widths_of_their_own_are_not_made_to_fit_a_cell() {
    // The Greek letter is twice as wide as a cell, and says so.
    let measure = |code: &u32| (1, if *code == 0x3B1 { 1.2 } else { 0.6 });
    let widths = Widths::new(|all| all.iter().map(measure).collect(), |_| Vec::new());
    let widths: &Widths = Box::leak(Box::new(widths));
    let mut window = Window::default();
    window.fonts.interface = OTHER;
    let mut view = viewport(16.0, 16.0);
    let frame = frame(vec![glyph('\u{3B1}', 0.0), glyph('a', 16.0)]);
    window.draw(&frame, &view);
    assert_eq!(window.drawn()[0].face, SYMBOLS);
    view.interface.widths = Some(widths);
    let instances = window.draw(&frame, &view);
    let drawn = window.drawn();
    assert_eq!(drawn[0], one(OTHER, 16.0, 61, 0.0, 0.0));
    assert_eq!(drawn[1], one(OTHER, 16.0, 10, 0.0, 0.0));
    assert_eq!(instances.len(), 3);
    // A sign of another font gets the room that the core counted for it.
    window.draw_view(&[glyph('\u{2713}', 0.0)], &view);
    assert_eq!(window.drawn()[0].size, 16.0 * 8.0 / 12.0);
}

fn mark(icon: Icon, x: f32, y: f32, size: f32) -> Mark {
    Mark {
        icon,
        x,
        y,
        size,
        color: Color::rgb(9, 8, 7).with_alpha(51),
    }
}

#[test]
fn an_icon_is_drawn_part_by_part_once_for_each_size() {
    let mut window = Window::default();
    let mut frame = frame(vec![glyph('a', 0.0)]);
    frame.icons = vec![
        mark(Icon::Folder, 3.4, 5.6, 16.0),
        mark(Icon::Close, 40.0, 5.0, 16.2),
    ];
    let mut view = viewport(16.0, 16.0);
    let instances = window.draw(&frame, &view);
    // The quad, the glyph, the two parts of the folder and the cross.
    assert_eq!(instances.len(), 5);
    let rects: Vec<_> = instances[2..].iter().map(|one| one.rect).collect();
    assert_eq!(
        rects,
        [
            [3.0, 6.0, 16.0, 16.0],
            [3.0, 6.0, 16.0, 16.0],
            [40.0, 5.0, 16.0, 16.0]
        ]
    );
    assert_eq!(
        instances[4].color,
        Color::rgb(9, 8, 7).with_alpha(51).to_f32()
    );
    assert!(
        instances[2..4]
            .iter()
            .all(|part| part.color[3] == 0.2 && part.color[2] > 0.8)
    );
    // The texels are those of the glyphs without colours.
    assert!(window.textures.colors.is_empty());
    let uploads = window.textures.uploads.clone();
    assert_eq!(uploads, [(0, 0, 10), (11, 0, 16), (28, 0, 16), (45, 0, 16)]);
    let texels: Vec<_> = instances[2..].iter().map(|one| one.atlas).collect();
    assert_eq!(texels[0], [11.0, 0.0, 16.0, 16.0]);
    assert_eq!(texels[2], [45.0, 0.0, 16.0, 16.0]);
    // Again, elsewhere and in the other scheme it comes from the atlas.
    frame.icons.push(mark(Icon::Folder, 60.0, 5.0, 16.0));
    view.appearance = Appearance::Light;
    let light = window.draw(&frame, &view);
    assert_eq!((light.len(), window.textures.uploads.len()), (7, 4));
    assert_eq!(light[5].atlas, instances[2].atlas);
    assert_ne!(light[2].color, instances[2].color);
    // In another size it is another picture.
    frame.icons = vec![mark(Icon::Close, 0.0, 0.0, 24.0)];
    window.draw(&frame, &view);
    assert_eq!(window.textures.uploads[4..], [(62, 0, 24)]);
    // So it is after the atlas began again with another font.
    view.interface = metrics(20.0);
    window.draw(&frame, &view);
    assert_eq!(window.textures.uploads.len(), 7);
}

#[test]
fn a_sign_fills_its_cell_of_a_terminal() {
    let sign = |character: char, x: f32| {
        let own = CellSign::new(character, 9.0, 21.0).expect("a sign");
        mark(Icon::Cell(own), x, 5.0, 0.0)
    };
    let mut window = Window::default();
    let frame = Frame {
        icons: vec![
            sign('\u{2500}', 0.0),
            sign('\u{2588}', 9.0),
            sign('\u{2500}', 18.0),
        ],
        ..Frame::default()
    };
    let instances = window.draw(&frame, &viewport(16.0, 16.0));
    let rects: Vec<_> = instances.iter().map(|one| one.rect).collect();
    let cells = [0.0, 9.0, 18.0].map(|x| [x, 5.0, 9.0, 21.0]);
    assert_eq!(rects, cells);
    // The same sign has one picture, and it has the colour that it is given.
    assert_eq!(window.textures.uploads.len(), 2);
    assert_eq!(instances[0].atlas, instances[2].atlas);
    let color = Color::rgb(9, 8, 7).with_alpha(51).to_f32();
    assert_eq!(instances[1].color, color);
}

#[test]
fn the_bold_font_is_asked_for_once_a_frame_shows_it() {
    let layer = |font: FontUse, x: f32| Layer {
        font,
        glyphs: vec![glyph('a', x)],
        ..Layer::default()
    };
    let mut frame = Frame {
        layers: vec![layer(FontUse::TEXT, 0.0)],
        ..Frame::default()
    };
    let mut window = Window::default();
    let view = viewport(13.0, 20.0);
    window.draw(&frame, &view);
    assert_eq!((window.fonts.strong, window.drawn().len()), (0, 1));
    // It has looks of its own, at the size of the text, and nothing that was
    // known is forgotten for it.
    frame.layers.push(layer(FontUse::STRONG, 20.0));
    window.draw(&frame, &view);
    assert_eq!(window.drawn(), [one(STRONG, 20.0, 10, 0.0, 0.0)]);
    // It stays known while a frame does without it.
    frame.layers.pop();
    window.draw(&frame, &view);
    frame.layers.push(layer(FontUse::STRONG, 20.0));
    window.draw(&frame, &view);
    assert_eq!(window.drawn(), []);
    // With another font of the text both begin anew.
    window.fonts.text = OTHER;
    window.draw(&frame, &view);
    assert_eq!(window.drawn().len(), 2);
}

#[test]
fn a_layer_can_have_a_size_of_its_own() {
    let layer = |font: FontUse, size: Option<f32>, x: f32| Layer {
        font,
        size,
        glyphs: vec![glyph('a', x)],
        ..Layer::default()
    };
    let mut frame = Frame {
        layers: vec![
            layer(FontUse::INTERFACE, None, 0.0),
            layer(FontUse::INTERFACE, Some(26.0), 20.0),
            layer(FontUse::HEADING, Some(26.0), 60.0),
        ],
        overlay: layer(FontUse::TEXT, Some(10.0), 80.0),
        ..Frame::default()
    };
    let mut window = Window::default();
    window.fonts.text = OTHER;
    let mut view = viewport(13.0, 20.0);
    window.draw(&frame, &view);
    let all = [
        one(MONO, 13.0, 10, 0.0, 0.0),
        one(MONO, 26.0, 10, 0.0, 0.0),
        one(STRONG, 26.0, 10, 0.0, 0.0),
        one(OTHER, 10.0, 10, 0.0, 0.0),
    ];
    assert_eq!(window.drawn(), all);
    // Each is known from then on, and the usual size is one like the others.
    frame
        .layers
        .push(layer(FontUse::INTERFACE, Some(13.0), 90.0));
    window.draw(&frame, &view);
    assert_eq!(window.drawn(), []);
    // A window of another scale has other sizes of everything.
    view.interface = metrics(14.0);
    window.draw(&frame, &view);
    assert_eq!(window.drawn().len(), 5);
    // More sizes than a page has are not all kept.
    for size in 0..20_u8 {
        frame.layers[1].size = Some(30.0 + f32::from(size));
        window.draw(&frame, &view);
    }
    assert!(window.atlas.looks.fonts() < 10);
}

#[test]
fn an_icon_ends_with_its_layer_and_makes_room_for_itself() {
    let layer = Layer {
        clip: Some(Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 100.0,
        }),
        glyphs: vec![glyph('a', 0.0)],
        icons: vec![
            mark(Icon::Close, 4.0, 5.0, 16.0),
            mark(Icon::Close, 10.0, 5.0, 16.0),
        ],
        ..Layer::default()
    };
    let frame = Frame {
        overlay: layer,
        ..Frame::default()
    };
    let mut window = Window::default();
    let instances = window.draw(&frame, &viewport(16.0, 16.0));
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[1].rect, [4.0, 5.0, 6.0, 16.0]);
    assert_eq!(instances[1].atlas, [11.0, 0.0, 6.0, 16.0]);

    // A glyph of 900 texels leaves no room for an icon of 200. The atlas is
    // emptied for it, and grows when both show at once.
    let mut window = Window::default();
    let icons = vec![mark(Icon::Close, 0.0, 0.0, 200.0)];
    window.draw_glyphs(vec![glyph('A', 0.0)]);
    let alone = Frame {
        icons: icons.clone(),
        ..Frame::default()
    };
    assert_eq!(window.draw(&alone, &viewport(16.0, 16.0)).len(), 1);
    assert_eq!(window.textures.uploads[1..], [(0, 0, 200)]);
    assert_eq!(window.textures.sides(Pixels::Coverage), [ATLAS_SIZE]);
    let both = Frame {
        icons,
        glyphs: vec![glyph('A', 0.0)],
        ..Frame::default()
    };
    assert_eq!(window.draw(&both, &viewport(16.0, 16.0)).len(), 2);
    let sides = window.textures.sides(Pixels::Coverage);
    assert_eq!(sides, [ATLAS_SIZE, 2 * ATLAS_SIZE]);
    // One that no atlas has room for is left out.
    let huge = Frame {
        icons: vec![
            mark(Icon::Close, 0.0, 0.0, 5000.0),
            mark(Icon::Close, 0.0, 0.0, 0.0),
        ],
        ..Frame::default()
    };
    assert_eq!(window.draw(&huge, &viewport(16.0, 16.0)).len(), 0);
}

/// A picture of one colour at `(x, y)`.
fn print((width, height): (u32, u32), (x, y): (f32, f32)) -> Print {
    let data = vec![9; 4 * (width * height) as usize];
    let bitmap = Bitmap::new(width, height, data).expect("a picture");
    Print {
        bitmap: Arc::new(bitmap),
        x,
        y,
    }
}

/// A frame with `prints` in a layer that ends at the height `end`.
fn printed(prints: &[Print], end: f32) -> Frame {
    let clip = Rect {
        x: 10.0,
        y: 20.0,
        width: 300.0,
        height: end - 20.0,
    };
    Frame {
        layers: vec![Layer {
            clip: Some(clip),
            prints: prints.to_vec(),
            ..Layer::default()
        }],
        ..Frame::default()
    }
}

#[test]
fn a_picture_lies_in_strips_in_the_atlas_with_the_colours() {
    let view = viewport(16.0, 16.0);
    let mut window = Window::default();
    let one = print((100, 600), (5.0, 0.0));
    // Of three strips the third is out of sight, and the edges cut the others.
    let instances = window.draw(&printed(std::slice::from_ref(&one), 500.0), &view);
    let rects: Vec<_> = instances.iter().map(|own| own.rect).collect();
    assert_eq!(
        rects,
        [[10.0, 20.0, 95.0, 236.0], [10.0, 256.0, 95.0, 244.0]]
    );
    assert_eq!(instances[0].atlas, [5.0, 20.0, 95.0, -236.0]);
    assert_eq!(instances[1].atlas, [106.0, 0.0, 95.0, -244.0]);
    assert_eq!(instances[0].color, [1.0; 4]);
    assert_eq!(window.textures.colors, [(0, 0, 100), (101, 0, 100)]);
    // Further down it takes the third one, and no other strip a second time.
    let further = Print {
        y: -500.0,
        ..one.clone()
    };
    let instances = window.draw(&printed(&[further], 500.0), &view);
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].rect, [10.0, 20.0, 95.0, 80.0]);
    assert_eq!(instances[0].atlas, [207.0, 8.0, 95.0, -80.0]);
    assert_eq!(window.textures.colors.len(), 3);
    assert_eq!(window.textures.sides(Pixels::Color), [COLOR_ATLAS_SIZE]);
}

#[test]
fn the_atlas_grows_for_pictures_and_is_small_again_after_them() {
    let view = viewport(16.0, 16.0);
    let mut window = Window::default();
    let large = [
        print((900, 700), (0.0, 0.0)),
        print((900, 700), (0.0, 700.0)),
    ];
    let count = window.draw(&printed(&large, 2000.0), &view).len();
    assert_eq!(count, 6);
    let sides = window.textures.sides(Pixels::Color);
    let grown = 4 * COLOR_ATLAS_SIZE;
    assert_eq!(sides.last(), Some(&grown));
    // All of them lie in the texture that there is now.
    assert_eq!(window.textures.colors.len(), 6);
    // Another device gets them anew.
    window.atlas.forget_textures();
    window.textures.colors.clear();
    assert_eq!(window.draw(&printed(&large, 2000.0), &view).len(), 6);
    assert_eq!(window.textures.colors.len(), 6);
    // While others come and go it stays as large, and so it does for a while.
    let none = printed(&[], 2000.0);
    for _ in 0..REST - 1 {
        window.draw(&none, &view);
    }
    window.draw(&printed(&large, 2000.0), &view);
    for _ in 0..REST - 1 {
        window.draw(&none, &view);
    }
    assert_eq!(window.textures.sides(Pixels::Color).last(), Some(&grown));
    window.draw(&none, &view);
    let last = window.textures.sides(Pixels::Color).last().copied();
    assert_eq!(last, Some(COLOR_ATLAS_SIZE));
    let count = window.textures.sides.len();
    for _ in 0..2 * REST {
        window.draw(&none, &view);
    }
    assert_eq!(window.textures.sides.len(), count);
    // One that has no room anywhere is left out, and what stands beside it shows.
    let wide = [print((5000, 10), (0.0, 0.0)), print((50, 10), (0.0, 30.0))];
    assert_eq!(window.draw(&printed(&wide, 2000.0), &view).len(), 1);
}
