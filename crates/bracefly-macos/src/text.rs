//! The fonts of a window and their glyphs from Core Text.
//!
//! The interface shows in the font of macOS, and the text and the terminals in
//! the fonts that the settings name, which is Cascadia Code at first. A Mac does
//! not have that, so the program carries it, and it becomes a font from its bytes
//! without being installed. Core Text draws the glyphs in grayscale into a
//! bitmap context of Core Graphics, whose bytes become the one-channel bitmaps
//! of the renderer's glyph atlas, and those of the font with the emoji into
//! one with four channels. The measures of a line come from the tables of the
//! shipped font through the core, and for another font from Core Text.

use std::ptr::NonNull;
use std::sync::OnceLock;

use bracefly_core::fonts::{CASCADIA_CODE, DesignMetrics, Widths};
use bracefly_core::frame::{Family, FontMetrics, FontUse, TextFont};
use bracefly_core::render::{
    Face, FontList, Fonts, GlyphBitmap, LARGEST_ATLAS, LoadedFont, Pixels, PlacedGlyph, ShapedText,
};
use bracefly_core::ui::Style;
use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_core_text::{
    CTFont, CTFontManagerCreateFontDescriptorFromData, CTFontOrientation, CTFontSymbolicTraits,
    CTFontUIFontType,
};

use crate::Error;
use crate::shape::{
    bold_font, family_names, font_for, installed_font, shape, slanted_font, system_font,
};

/// The size in points at which the letters of the interface are cut. The font
/// of macOS has other letters and other spaces for every size, so all of its
/// measures and its outlines are taken at this one and enlarged, as macOS does
/// it itself on a sharp display.
const INTERFACE_SIZE: f32 = 13.0;

/// The fonts of macOS with the emoji and with signs for code, by their
/// PostScript names. The second one is asked first for the signs that a font
/// lacks, because its own have the width of a cell.
const EMOJI: &str = "AppleColorEmoji";
const SIGNS: &str = "Menlo-Regular";

/// The sign of Apple, which every program on a Mac shows and nothing else in its place.
const APPLE: char = '\u{F8FF}';

/// A font that is ready to draw.
struct Loaded {
    /// The font at as many pixels as an em has design units, so that all its
    /// measures are in those units.
    font: CFRetained<CTFont>,
    /// The font at the size it last drew at.
    sized: Option<(f32, CFRetained<CTFont>)>,
    /// Whether its letters stay those of [`font`](Self::font) at every size.
    is_enlarged: bool,
    /// Whether they lean, which Core Text may not count when it compares two fonts.
    is_slanted: bool,
    /// Its measures. Only those of a font of the window have an advance.
    design: DesignMetrics,
    /// Whether its glyphs are pictures with colours of their own.
    has_colors: bool,
}

impl Loaded {
    /// Gets `font`, whatever its size, ready.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "the measures of a font are small numbers"
    )]
    fn new(font: &CTFont) -> Self {
        // SAFETY: plain queries.
        unsafe {
            let units_per_em = font.units_per_em().max(1) as f32;
            let font = at_size(font, units_per_em);
            Self {
                design: DesignMetrics {
                    units_per_em,
                    ascent: font.ascent() as f32,
                    descent: font.descent() as f32,
                    advance: 0.0,
                },
                has_colors: font
                    .symbolic_traits()
                    .contains(CTFontSymbolicTraits::TraitColorGlyphs),
                font,
                sized: None,
                is_enlarged: false,
                is_slanted: false,
            }
        }
    }

    /// The font of macOS for its own interface, or its bold cut. All its measures
    /// count in points at [`INTERFACE_SIZE`].
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the measures of a font are small numbers"
    )]
    fn of_interface(is_bold: bool) -> Option<Self> {
        let kind = if is_bold {
            CTFontUIFontType::EmphasizedSystem
        } else {
            CTFontUIFontType::System
        };
        let size = f64::from(INTERFACE_SIZE);
        // SAFETY: plain queries; without a language it is that of the user.
        unsafe {
            let font = CTFont::new_ui_font_for_language(kind, size, None)?;
            Some(Self {
                design: DesignMetrics {
                    units_per_em: INTERFACE_SIZE,
                    ascent: font.ascent() as f32,
                    descent: font.descent() as f32,
                    advance: 0.0,
                },
                has_colors: false,
                font,
                sized: None,
                is_enlarged: true,
                is_slanted: false,
            })
        }
    }

    /// The glyphs for `characters`, all of the first plane, and how far each
    /// reaches, as [`glyph`](Self::glyph) gives them one by one.
    fn glyphs(&self, characters: &[u32]) -> Vec<(u16, f32)> {
        let units = characters
            .iter()
            .map(|code| u16::try_from(*code).unwrap_or(0));
        let mut units: Vec<u16> = units.collect();
        let mut glyphs = vec![0_u16; units.len()];
        let mut advances = vec![CGSize::default(); units.len()];
        // SAFETY: each list has a place for every character.
        unsafe {
            let count = units.len().cast_signed();
            let glyphs = NonNull::from(glyphs.as_mut_slice()).cast();
            self.font.glyphs_for_characters(
                NonNull::from(units.as_mut_slice()).cast(),
                glyphs,
                count,
            );
            let orientation = CTFontOrientation::Default;
            let advances = advances.as_mut_ptr();
            self.font
                .advances_for_glyphs(orientation, glyphs, advances, count);
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "an advance is a small number"
        )]
        let in_em = |advance: CGSize| advance.width as f32 / self.design.units_per_em;
        glyphs
            .into_iter()
            .zip(advances.into_iter().map(in_em))
            .collect()
    }

    /// The font to draw with at `size` pixels, and how many times larger than
    /// that font the letters are to be.
    fn sized(&mut self, size: f32) -> (CFRetained<CTFont>, f64) {
        if self.is_enlarged {
            let times = f64::from(size) / f64::from(self.design.units_per_em);
            return (self.font.clone(), times);
        }
        let font = match &self.sized {
            Some((sized, font)) if sized.to_bits() == size.to_bits() => font.clone(),
            _ => {
                let font = at_size(&self.font, size);
                self.sized = Some((size, font.clone()));
                font
            }
        };
        (font, 1.0)
    }
}

impl LoadedFont for Loaded {
    fn is_same(&self, other: &Self) -> bool {
        self.font == other.font && self.is_slanted == other.is_slanted
    }

    fn design(&self) -> &DesignMetrics {
        &self.design
    }

    fn set_design(&mut self, design: DesignMetrics) {
        self.design = design;
    }

    fn glyph(&self, character: char) -> (u16, f32) {
        let mut units = [0_u16; 2];
        let count = character.encode_utf16(&mut units).len();
        let mut glyphs = [0_u16; 2];
        // SAFETY: both arrays hold `count` elements; a character outside the
        // basic plane takes two units and gives its glyph in the first place,
        // whose advance the second call returns.
        let advance = unsafe {
            self.font.glyphs_for_characters(
                NonNull::from(&mut units).cast(),
                NonNull::from(&mut glyphs).cast(),
                count.cast_signed(),
            );
            self.font.advances_for_glyphs(
                CTFontOrientation::Default,
                NonNull::from(&mut glyphs).cast(),
                std::ptr::null_mut(),
                1,
            )
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "an advance is a small number"
        )]
        let advance = advance as f32;
        (glyphs[0], advance / self.design.units_per_em)
    }

    /// The bold one is that of the system for the interface, and that of the family
    /// or a heavier one of the same file for the text and the terminals.
    fn cut(&self, font: FontUse) -> Option<Self> {
        let bold = match (font.is_bold, font.family) {
            (false, _) => None,
            (true, Family::Interface) => Self::of_interface(true),
            (true, _) => bold_font(&self.font).map(|font| Self::new(&font)),
        };
        if !font.is_italic {
            return bold;
        }
        let upright = bold.as_ref().unwrap_or(self);
        Some(Self {
            font: slanted_font(&upright.font),
            sized: None,
            is_enlarged: upright.is_enlarged,
            is_slanted: true,
            design: upright.design,
            has_colors: false,
        })
    }
}

/// What the bold cut of the interface measures, which is asked once, for the first
/// window that shows a heading.
fn measure_bold(characters: &[u32]) -> Vec<(u16, f32)> {
    let bold = Loaded::of_interface(true);
    bold.map_or_else(Vec::new, |bold| bold.glyphs(characters))
}

/// The names of the installed families in which a text can show, for the list
/// of the settings: those that [`WindowFonts::choose`] takes. It opens every
/// font, so it is for a thread; Core Text allows that for its functions and
/// fonts.
pub(crate) fn fonts_of_one_width() -> Vec<String> {
    let fits = |name: &String| installed(name).is_some_and(|font| font.of_one_width().is_some());
    family_names().filter(fits).collect()
}

/// The regular font of the installed family `name`, ready to draw.
fn installed(name: &str) -> Option<Loaded> {
    installed_font(name).map(|font| Loaded::new(&font))
}

/// The font `font` at `size` pixels.
fn at_size(font: &CTFont, size: f32) -> CFRetained<CTFont> {
    // SAFETY: a null matrix keeps that of the font.
    unsafe { font.copy_with_attributes(f64::from(size), std::ptr::null(), None) }
}

/// The fonts of a window: the shipped one, that of the interface, those that the
/// text and the terminals are set in, and those for what they lack.
pub(crate) struct WindowFonts {
    /// The shipped one is the first.
    list: FontList<Loaded>,
    /// The fonts with the emoji and with the signs, once a character needs
    /// them.
    emoji: Option<Face>,
    signs: Option<CFRetained<CTFont>>,
    gray: CFRetained<CGColorSpace>,
}

impl WindowFonts {
    /// Loads the shipped font, in which the text and the terminals show until
    /// [`choose`](Self::choose) names other ones, and that of the interface.
    pub(crate) fn new() -> Result<Self, Error> {
        let bytes = CASCADIA_CODE;
        let design =
            DesignMetrics::read(bytes).ok_or_else(|| Error::new("the font lacks its tables"))?;
        let data = CFData::from_static_bytes(bytes);
        // SAFETY: the data holds a font file and lives as long as the program;
        // a null matrix stands for the identity.
        let font = unsafe {
            let descriptor = CTFontManagerCreateFontDescriptorFromData(&data)
                .ok_or_else(|| Error::new("Core Text cannot read the font"))?;
            CTFont::with_font_descriptor(&descriptor, 0.0, std::ptr::null())
        };
        let gray = CGColorSpace::new_device_gray()
            .ok_or_else(|| Error::new("the gray colour space is missing"))?;
        let mut list = FontList::new(Loaded {
            design,
            ..Loaded::new(&font)
        });
        if let Some(font) = Loaded::of_interface(false) {
            // Every window shows in the same one.
            static WIDTHS: OnceLock<Widths> = OnceLock::new();
            let widths = || Widths::new(|all| font.glyphs(all), measure_bold);
            let widths = WIDTHS.get_or_init(widths);
            list.set_interface(font, widths);
        }
        Ok(Self {
            list,
            emoji: None,
            signs: None,
            gray,
        })
    }

    /// Sets the text and the terminals in the regular fonts of the families that
    /// `style` names, when those are installed and have one width for all characters,
    /// and otherwise in the shipped one, which its own name means as well.
    pub(crate) fn choose(&mut self, style: &Style) {
        self.list.choose(style, installed);
    }

    /// What became of the font chosen last for the text, and of that for the terminals.
    pub(crate) const fn chosen(&self) -> [TextFont; 2] {
        self.list.chosen_fonts()
    }

    /// The number of `font`, which it gets when it shows for the first time.
    fn load(&mut self, font: &CTFont) -> Option<Face> {
        self.list.load(Loaded::new(font))
    }

    /// The measures of the font of the interface, of that of the text and of that of
    /// the terminals in `style`, for a window of `scale`.
    pub(crate) fn metrics(&self, style: &Style, scale: f32) -> [FontMetrics; 3] {
        self.list.metrics(style, scale)
    }

    /// The font with the emoji.
    fn emoji(&mut self) -> Option<Face> {
        if self.emoji.is_none() {
            self.emoji = self.load(&system_font(EMOJI));
        }
        self.emoji
    }
}

impl Fonts for WindowFonts {
    fn face(&mut self, font: FontUse) -> Face {
        self.list.face(font)
    }

    fn glyph(&mut self, face: Face, character: char) -> (u16, f32) {
        self.list[face].glyph(character)
    }

    fn substitute(&mut self, text: &str, in_color: bool) -> Option<Face> {
        if in_color
            && let Some(emoji) = self.emoji()
            && self.glyph(emoji, text.chars().next()?).0 != 0
        {
            return Some(emoji);
        }
        let signs = self.signs.get_or_insert_with(|| system_font(SIGNS));
        let font = font_for(signs, text)?;
        self.load(&font)
    }

    fn sign(&mut self, character: char) -> Option<Face> {
        if character == APPLE {
            return self.substitute(character.encode_utf8(&mut [0; 4]), false);
        }
        let names = || family_names().collect();
        self.list.for_sign(character, names, installed)
    }

    fn shape(&mut self, face: Face, text: &str) -> Option<ShapedText> {
        let loaded = &self.list[face];
        shape(&loaded.font, loaded.design.units_per_em, text)
    }

    fn rasterize(
        &mut self,
        face: Face,
        size: f32,
        glyphs: &[PlacedGlyph],
        _in_color: bool,
    ) -> Option<GlyphBitmap> {
        let loaded = &mut self.list[face];
        // Pictures have no outline to fill, so they keep their colours also
        // where the text asks for none.
        let pixels = if loaded.has_colors {
            Pixels::Color
        } else {
            Pixels::Coverage
        };
        let (font, times) = loaded.sized(size);
        let mut indices: Vec<u16> = glyphs.iter().map(|glyph| glyph.index).collect();
        let first = NonNull::from(indices.as_mut_slice()).cast();
        let mut bounds = vec![CGRect::default(); glyphs.len()];
        // SAFETY: a rectangle for each of the glyphs.
        unsafe {
            let count = glyphs.len().cast_signed();
            let bounds = bounds.as_mut_ptr();
            font.bounding_rects_for_glyphs(CTFontOrientation::Default, first, bounds, count);
        }
        for bounds in &mut bounds {
            bounds.origin.x *= times;
            bounds.origin.y *= times;
            bounds.size.width *= times;
            bounds.size.height *= times;
        }
        let [left, bottom, right, top] = edges(glyphs, &bounds)?;
        let (width, height) = (right.abs_diff(left), top.abs_diff(bottom));
        // A larger one has no room in the atlas. An empty glyph is known to
        // have had senseless bounds.
        if width.max(height) > LARGEST_ATLAS {
            return None;
        }
        let color;
        // What has no colour of its own among the emoji becomes grey, which
        // shows on light and on dark.
        let (space, alpha, fill) = match pixels {
            Pixels::Coverage => (Some(&*self.gray), CGImageAlphaInfo::None, 1.0),
            Pixels::Color => {
                // SAFETY: the name is a constant of Core Graphics.
                color = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
                (color.as_deref(), CGImageAlphaInfo::PremultipliedLast, 0.5)
            }
        };
        let row = width as usize * pixels.bytes() as usize;
        let mut data = vec![0_u8; row * height as usize];
        // SAFETY: the context draws into `data`, which holds `height` rows of
        // `row` bytes and outlives the context, dropped below.
        let context = unsafe {
            CGBitmapContextCreate(
                data.as_mut_ptr().cast(),
                width as usize,
                height as usize,
                8,
                row,
                space,
                alpha.0,
            )
        };
        let Some(context) = context else {
            bracefly_core::report!("bracefly: Core Graphics cannot make a bitmap for a glyph");
            return None;
        };
        let context_ref = Some(&*context);
        CGContext::set_should_antialias(context_ref, true);
        CGContext::set_allows_font_smoothing(context_ref, false);
        CGContext::set_should_smooth_fonts(context_ref, false);
        CGContext::set_allows_font_subpixel_positioning(context_ref, true);
        CGContext::set_should_subpixel_position_fonts(context_ref, true);
        CGContext::set_allows_font_subpixel_quantization(context_ref, false);
        CGContext::set_should_subpixel_quantize_fonts(context_ref, false);
        CGContext::set_gray_fill_color(context_ref, fill, 1.0);
        // The places are enlarged with the letters.
        CGContext::scale_ctm(context_ref, times, times);
        let place = |glyph: &PlacedGlyph| CGPoint {
            x: (f64::from(glyph.x) - f64::from(left)) / times,
            y: (f64::from(glyph.y) - f64::from(bottom)) / times,
        };
        let mut places: Vec<CGPoint> = glyphs.iter().map(place).collect();
        let places = NonNull::from(places.as_mut_slice()).cast();
        // SAFETY: a place for each of the glyphs.
        unsafe { font.draw_glyphs(first, places, glyphs.len(), &context) };
        drop(context);
        if pixels == Pixels::Color {
            GlyphBitmap::make_straight(&mut data);
        }
        // The first row of a bitmap context is its top row.
        Some(GlyphBitmap {
            left,
            top: -top,
            width,
            height,
            pixels,
            data,
        })
    }
}

/// The left, bottom, right and top edge of a bitmap for `glyphs`, whose own
/// bounds are `bounds`, in whole pixels, with one of room on every side for the
/// antialiased edges; y points up in Core Graphics. `None` without ink.
#[expect(
    clippy::cast_possible_truncation,
    reason = "glyph edges are rounded pixel positions near the origin"
)]
fn edges(glyphs: &[PlacedGlyph], bounds: &[CGRect]) -> Option<[i32; 4]> {
    let placed = glyphs.iter().zip(bounds);
    let with_ink = placed.filter(|(_, own)| own.size.width > 0.0 && own.size.height > 0.0);
    let edges = with_ink.map(|(glyph, own)| {
        let left = f64::from(glyph.x) + own.origin.x;
        let bottom = f64::from(glyph.y) + own.origin.y;
        [
            left.floor() as i32 - 1,
            bottom.floor() as i32 - 1,
            (left + own.size.width).ceil() as i32 + 1,
            (bottom + own.size.height).ceil() as i32 + 1,
        ]
    });
    edges.reduce(|one, two| {
        [
            one[0].min(two[0]),
            one[1].min(two[1]),
            one[2].max(two[2]),
            one[3].max(two[3]),
        ]
    })
}

#[cfg(test)]
mod tests {
    //! With fonts that every Mac has.

    use std::sync::Arc;

    use bracefly_core::fonts::{CODE_FONT, rank_for_signs};
    use bracefly_core::frame::{FontUse, TextFont};
    use bracefly_core::render::{Face, Fonts, Pixels, PlacedGlyph};
    use bracefly_core::ui::Style;

    use super::{APPLE, WindowFonts, family_names, fonts_of_one_width};

    /// The shipped font, the first of the loaded ones.
    const SHIPPED: Face = Face(0);

    /// A font for code, how wide it is in em, and one for reading.
    const CODE: (&str, f32) = ("Menlo", 0.602);
    const READING: &str = "Helvetica";

    fn fonts() -> WindowFonts {
        WindowFonts::new().expect("the shipped font")
    }

    /// A look with the text and the terminals in the font `name`.
    fn named(name: &str) -> Style {
        Style {
            font: Arc::from(name),
            terminal_font: Arc::from(name),
            ..Style::default()
        }
    }

    /// The glyph for the character at the pen.
    fn at_the_pen(fonts: &mut WindowFonts, face: Face, character: char) -> [PlacedGlyph; 1] {
        let (index, _) = fonts.glyph(face, character);
        assert_ne!(index, 0, "{character:?}");
        [PlacedGlyph {
            index,
            x: 0.0,
            y: 0.0,
        }]
    }

    #[test]
    fn a_chosen_font_counts_when_it_is_installed_and_of_one_width() {
        let mut fonts = fonts();
        let style = Style::default();
        let usual @ [interface, text, terminal] = fonts.metrics(&style, 2.0);
        let (code, width) = CODE;
        fonts.choose(&named(code));
        let chosen = fonts.metrics(&style, 2.0);
        assert_eq!(chosen[0], interface);
        let expected = width * style.font_size * 2.0;
        assert!((chosen[1].cell_width - expected).abs() < 0.05, "{chosen:?}");
        assert_eq!(chosen[1].line_height, text.line_height);
        assert_eq!(chosen[2].cell_width, chosen[1].cell_width);
        assert_ne!(chosen[2], terminal);
        for name in [READING, "No Such Font", "", CODE_FONT, "cascadia code"] {
            fonts.choose(&named(code));
            assert_ne!(fonts.face(FontUse::TEXT), SHIPPED);
            fonts.choose(&named(name));
            assert_eq!(fonts.metrics(&style, 2.0), usual, "{name}");
        }
    }

    #[test]
    fn a_font_that_does_not_count_says_why() {
        let mut fonts = fonts();
        assert_eq!(fonts.chosen(), [TextFont::Chosen; 2]);
        for (name, expected) in [
            (CODE.0, TextFont::Chosen),
            (READING, TextFont::Uneven),
            ("No Such Font", TextFont::Missing),
            ("", TextFont::Missing),
            (CODE_FONT, TextFont::Chosen),
            (READING, TextFont::Uneven),
            ("cascadia code", TextFont::Chosen),
        ] {
            fonts.choose(&named(name));
            assert_eq!(fonts.chosen(), [expected; 2], "{name}");
        }
    }

    #[test]
    fn the_list_has_the_fonts_in_which_a_text_shows() {
        let listed = fonts_of_one_width();
        assert!(listed.iter().any(|name| name == CODE.0), "{listed:?}");
        assert!(listed.iter().all(|name| name != READING), "{listed:?}");
        let mut fonts = fonts();
        for name in listed {
            fonts.choose(&named(&name));
            assert_eq!(fonts.chosen(), [TextFont::Chosen; 2], "{name}");
        }
    }

    #[test]
    fn the_interface_shows_in_the_font_of_macos_with_its_widths() {
        let mut fonts = fonts();
        let face = fonts.face(FontUse::INTERFACE);
        assert_ne!(face, SHIPPED);
        let [interface, text, _] = fonts.metrics(&Style::default(), 2.0);
        assert!(interface.widths.is_some() && text.widths.is_none());
        assert!((interface.cell_width - 13.0 * 2.0 * 0.6).abs() < 1e-3);
        // All at once they are what each is alone.
        let all: Vec<u32> = "Wil 0\u{E4}\u{378}\u{6F22}"
            .chars()
            .map(u32::from)
            .collect();
        let together = fonts.list[face].glyphs(&all);
        for (code, together) in all.into_iter().zip(together) {
            let character = char::from_u32(code).expect("a character");
            let (index, advance) = fonts.glyph(face, character);
            assert_eq!(index, together.0, "{character:?}");
            assert!((advance - together.1).abs() < 1e-3, "{character:?}");
        }
        let [wide, narrow] = ['W', 'i'].map(|character| fonts.glyph(face, character).1);
        assert!(wide > 0.8 && narrow < 0.35, "{wide} {narrow}");
        // Its letters are the same at every size, and as large as asked for.
        let glyph = at_the_pen(&mut fonts, face, 'H');
        let mut height = |size: f32| {
            let bitmap = fonts.rasterize(face, size, &glyph, false);
            bitmap.expect("ink").height
        };
        let [small, large] = [height(20.0), height(80.0)];
        assert!(
            (13..20).contains(&small) && (52..68).contains(&large),
            "{small} {large}"
        );
    }

    #[test]
    fn the_signs_of_the_keys_have_the_size_of_the_letters_beside_them() {
        let mut fonts = fonts();
        let [interface, _, _] = fonts.metrics(&Style::default(), 2.0);
        let widths = interface.widths.expect("widths of their own");
        for (font, is_bold) in [(FontUse::INTERFACE, false), (FontUse::HEADING, true)] {
            let face = fonts.face(font);
            for sign in "\u{2303}\u{2325}\u{21E7}\u{2318}\u{232B}\u{2191}\u{2193}".chars() {
                let (index, advance) = fonts.glyph(face, sign);
                assert_ne!(index, 0, "{sign}");
                // Where the core knew no width, the sign would be drawn small
                // enough for a cell.
                let width = widths.of(sign, is_bold) * 0.6;
                assert!((width - advance).abs() < 1e-3, "{sign}");
            }
        }
    }

    #[test]
    fn headings_and_slanted_letters_have_a_cut_of_the_interface() {
        let mut fonts = fonts();
        let slanted = FontUse {
            is_italic: true,
            ..FontUse::INTERFACE
        };
        let plain = fonts.face(FontUse::INTERFACE);
        let [heading, slanted] = [FontUse::HEADING, slanted].map(|font| fonts.face(font));
        assert!(plain != heading && plain != slanted && heading != slanted);
        // The core knows the widths of the bold one, and the slanted letters are as
        // wide as the upright ones.
        let [interface, _, _] = fonts.metrics(&Style::default(), 2.0);
        let widths = interface.widths.expect("widths of their own");
        for character in ['H', 'i', 'm'] {
            let (_, bold) = fonts.glyph(heading, character);
            assert!(
                (widths.of(character, true) * 0.6 - bold).abs() < 1e-3,
                "{character}"
            );
            let (_, upright) = fonts.glyph(plain, character);
            assert!((widths.of(character, false) * 0.6 - upright).abs() < 1e-3);
            assert!((fonts.glyph(slanted, character).1 - upright).abs() < 1e-3);
        }
        // An upright I has one width of ink all the way up, a leaning one more.
        let mut ink = |face: Face| {
            let glyph = at_the_pen(&mut fonts, face, 'l');
            let bitmap = fonts.rasterize(face, 60.0, &glyph, false);
            let bitmap = bitmap.expect("ink");
            let sum: u32 = bitmap.data.iter().map(|part| u32::from(*part)).sum();
            (bitmap.width, sum)
        };
        let [plain, heading, slanted] = [plain, heading, slanted].map(&mut ink);
        assert!(slanted.0 > plain.0 + 4, "{plain:?} {slanted:?}");
        assert!(heading.1 * 10 > plain.1 * 11, "{plain:?} {heading:?}");
    }

    #[test]
    fn the_bold_cut_has_more_ink_in_cells_of_the_same_width() {
        let mut fonts = fonts();
        for name in [CODE_FONT, CODE.0] {
            fonts.choose(&named(name));
            let cuts = [FontUse::TERMINAL, FontUse::STRONG];
            let [text, strong] = cuts.map(|font| fonts.face(font));
            assert_eq!(fonts.face(FontUse::TEXT), text);
            assert_ne!(text, strong, "{name}");
            let mut ink = |face: Face| {
                let (_, advance) = fonts.glyph(face, 'H');
                let glyph = at_the_pen(&mut fonts, face, 'H');
                let bitmap = fonts.rasterize(face, 40.0, &glyph, false);
                let data = bitmap.expect("ink").data;
                (
                    advance,
                    data.iter().map(|part| u32::from(*part)).sum::<u32>(),
                )
            };
            let (plain, bold) = (ink(text), ink(strong));
            assert!((plain.0 - bold.0).abs() < 1e-3, "{name}");
            assert!(bold.1 * 10 > plain.1 * 11, "{name}: {plain:?} {bold:?}");
        }
    }

    #[test]
    fn a_font_sets_its_ligatures_and_marks() {
        let mut fonts = fonts();
        let (_, cell) = fonts.glyph(SHIPPED, 'a');
        // An arrow is an empty glyph and one of its own in the last cell.
        let arrow = fonts.shape(SHIPPED, "->").expect("two glyphs");
        assert!((arrow.advance - 2.0 * cell).abs() < 1e-3);
        let [_, last] = &arrow.glyphs[..] else {
            panic!("{arrow:?}");
        };
        assert!((last.x - cell).abs() < 1e-3);
        assert_ne!(last.index, fonts.glyph(SHIPPED, '>').0);
        // Characters that do not join keep their glyphs.
        let word = fonts.shape(SHIPPED, "ab").expect("two glyphs");
        let indices: Vec<u16> = word.glyphs.iter().map(|glyph| glyph.index).collect();
        assert_eq!(indices, ['a', 'b'].map(|own| fonts.glyph(SHIPPED, own).0));
        // An accent finds its place above the letter, higher than above a low
        // one, and takes no room.
        let mut accent_above = |text: &str| {
            let letter = fonts.shape(SHIPPED, text).expect("a letter");
            assert!((letter.advance - cell).abs() < 1e-3);
            let [_, accent] = letter.glyphs[..] else {
                panic!("{letter:?}");
            };
            accent.y
        };
        let (low, high) = (accent_above("x\u{301}"), accent_above("b\u{301}"));
        assert!(high > low + 0.1, "{low} {high}");
        // What the font lacks is left out.
        let lacking = fonts.shape(SHIPPED, "a\u{6F22}").expect("a letter");
        assert_eq!(lacking.glyphs.len(), 1);
        assert!((lacking.advance - cell).abs() < 1e-3);
    }

    #[test]
    fn the_system_has_a_font_for_what_another_one_lacks() {
        let mut fonts = fonts();
        assert_eq!(fonts.glyph(SHIPPED, '\u{6F22}').0, 0);
        let chinese = fonts.substitute("\u{6F22}", false).expect("a font");
        assert_ne!(chinese, SHIPPED);
        let glyph = at_the_pen(&mut fonts, chinese, '\u{6F22}');
        let bitmap = fonts.rasterize(chinese, 20.0, &glyph, false);
        let bitmap = bitmap.expect("ink");
        assert_eq!(bitmap.pixels, Pixels::Coverage);
        assert!(bitmap.data.iter().any(|coverage| *coverage > 200));
        // The same font has the same number.
        assert_eq!(fonts.substitute("\u{6F22}", false), Some(chinese));
        // Emoji, a keycap among them, come in colours, from one font.
        let emoji = fonts.substitute("\u{1F600}", true).expect("a font");
        assert_eq!(fonts.substitute("1\u{FE0F}\u{20E3}", true), Some(emoji));
        let glyph = at_the_pen(&mut fonts, emoji, '\u{1F600}');
        let bitmap = fonts.rasterize(emoji, 20.0, &glyph, true);
        let bitmap = bitmap.expect("ink");
        assert_eq!(bitmap.pixels, Pixels::Color);
        let is_yellow = |[red, green, blue, alpha]: &[u8; 4]| {
            *alpha > 200 && *red > 180 && *green > 120 && *blue < 120
        };
        assert!(bitmap.data.as_chunks::<4>().0.iter().any(is_yellow));
        // A code point without a character has no font.
        assert_eq!(fonts.substitute("\u{378}", false), None);
    }

    #[test]
    fn the_signs_of_a_prompt_come_from_a_font_that_is_made_for_them() {
        let mut fonts = fonts();
        // The sign of Apple lies among them, and macOS has a font for it.
        let apple = fonts.sign(APPLE).expect("a font");
        at_the_pen(&mut fonts, apple, APPLE);
        // This one, a branch, only shows where somebody installed such a font.
        const BRANCH: char = '\u{E0A0}';
        let is_made = |name: String| rank_for_signs(&name).is_some();
        let is_there = family_names().any(is_made);
        let sign = fonts.sign(BRANCH);
        assert_eq!(sign.is_some(), is_there);
        if let Some(face) = sign {
            assert_ne!(face, SHIPPED);
            at_the_pen(&mut fonts, face, BRANCH);
        }
    }

    #[test]
    fn a_bitmap_holds_all_of_its_glyphs() {
        let mut fonts = fonts();
        let [one] = at_the_pen(&mut fonts, SHIPPED, 'H');
        let bitmap = |fonts: &mut WindowFonts, glyphs: &[PlacedGlyph]| {
            let bitmap = fonts.rasterize(SHIPPED, 20.0, glyphs, false);
            bitmap.expect("ink")
        };
        // It stands on the baseline: all of its ink is above it.
        let alone = bitmap(&mut fonts, &[one]);
        let height = i32::try_from(alone.height).expect("a small one");
        assert!(alone.top < -13 && alone.top + height <= 2, "{alone:?}");
        // A second glyph further right and higher, y pointing up.
        let other = PlacedGlyph {
            x: 24.0,
            y: 10.0,
            ..one
        };
        let both = bitmap(&mut fonts, &[one, other]);
        assert_eq!((both.left, both.top), (alone.left, alone.top - 10));
        assert_eq!(both.width, alone.width + 24);
        assert_eq!(both.height, alone.height + 10);
        // Neither their order nor the place of the first one counts.
        assert_eq!(bitmap(&mut fonts, &[other, one]), both);
        let moved = bitmap(&mut fonts, &[other]);
        let expected = (alone.left + 24, alone.top - 10);
        assert_eq!((moved.left, moved.top), expected);
        assert_eq!(moved.data, alone.data);
        // A space has no ink.
        let space = at_the_pen(&mut fonts, SHIPPED, ' ');
        let bitmap = fonts.rasterize(SHIPPED, 20.0, &space, false);
        assert_eq!(bitmap, None);
        assert_eq!(fonts.rasterize(SHIPPED, 20.0, &[], false), None);
    }
}
