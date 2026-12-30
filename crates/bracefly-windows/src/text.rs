//! The fonts of a window and their glyphs from DirectWrite.
//!
//! All of them are installed ones, so the program carries none: the interface
//! shows in the font of Windows, and the text and the terminals in the fonts that
//! the settings name, which is Cascadia Code at first. DirectWrite rasterises the
//! glyphs in grayscale into one-channel bitmaps for the glyph atlas of the
//! renderer, and an emoji as layers of one colour each, which the core puts
//! together.

use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use bracefly_core::fonts::{CODE_FONT, DesignMetrics, Widths};
use bracefly_core::frame::{Family, FontMetrics, FontUse, TextFont};
use bracefly_core::render::{
    Face, FontList, Fonts, GlyphBitmap, LoadedFont, Pixels, PlacedGlyph, ShapedText,
};
use bracefly_core::ui::Style;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_COLOR_GLYPH_RUN, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_METRICS,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_GLYPH_METRICS,
    DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_GRID_FIT_MODE_DEFAULT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_NO_PALETTE_INDEX,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    DWRITE_TEXTURE_ALIASED_1x1, DWriteCreateFactory, IDWriteFactory2, IDWriteFactory5,
    IDWriteFont3, IDWriteFontFace, IDWriteFontFace2, IDWriteFontFamily,
};
use windows::core::{BOOL, Error, Interface, PCWSTR, Result, w};

use crate::shape::{Shaper, installed_fonts};
use crate::wide;

/// The families for the interface: that of Windows 11 in its cut for texts, and
/// that of the versions before.
const INTERFACE: [&str; 2] = ["Segoe UI Variable Text", "Segoe UI"];

/// Those for the text while the settings name no other font that counts. Every
/// Windows has the last ones.
const CODE: [&str; 4] = [CODE_FONT, "Cascadia Mono", "Consolas", "Courier New"];

/// A font that is ready to draw.
struct Loaded {
    face: IDWriteFontFace,
    /// The installed font that it is.
    font: IDWriteFont3,
    /// Its measures. Only those of a font of the window have an advance.
    design: DesignMetrics,
    /// Whether it has glyphs in colours of their own.
    has_colors: bool,
}

impl Loaded {
    /// Loads an installed font.
    fn new(font: IDWriteFont3) -> Result<Self> {
        let mut metrics = DWRITE_FONT_METRICS::default();
        // SAFETY: plain queries; the place for the measures lives for the
        // call.
        let (face, has_colors) = unsafe {
            let face: IDWriteFontFace = (**font).CreateFontFace()?;
            face.GetMetrics(&raw mut metrics);
            let colors = face.cast::<IDWriteFontFace2>();
            (face, colors.is_ok_and(|face| face.IsColorFont().as_bool()))
        };
        Ok(Self {
            face,
            font,
            design: DesignMetrics {
                units_per_em: f32::from(metrics.designUnitsPerEm.max(1)),
                ascent: f32::from(metrics.ascent),
                descent: f32::from(metrics.descent),
                advance: 0.0,
            },
            has_colors,
        })
    }

    /// The glyphs for `characters` and how far each reaches, as
    /// [`glyph`](LoadedFont::glyph) gives them one by one.
    fn glyphs(&self, characters: &[u32]) -> Vec<(u16, f32)> {
        let mut indices = vec![0_u16; characters.len()];
        let mut metrics = vec![DWRITE_GLYPH_METRICS::default(); characters.len()];
        let count = u32::try_from(characters.len()).unwrap_or(0);
        // SAFETY: as many places for the glyphs and their measures as there are
        // characters. What fails leaves its zeros behind.
        unsafe {
            let (glyphs, metrics) = (indices.as_mut_ptr(), metrics.as_mut_ptr());
            let _ = self
                .face
                .GetGlyphIndices(characters.as_ptr(), count, glyphs);
            let _ = self
                .face
                .GetDesignGlyphMetrics(glyphs, count, metrics, false);
        }
        let measured = indices.into_iter().zip(metrics);
        #[expect(clippy::cast_precision_loss, reason = "an advance is a small number")]
        let advance = |metrics: DWRITE_GLYPH_METRICS| metrics.advanceWidth as f32;
        measured
            .map(|(index, metrics)| (index, advance(metrics) / self.design.units_per_em))
            .collect()
    }

    /// Whether it is the installed font `font`.
    fn is(&self, font: &IDWriteFont3) -> bool {
        // SAFETY: a plain comparison of two fonts.
        unsafe { self.font.Equals(font) }.as_bool()
    }
}

impl LoadedFont for Loaded {
    fn is_same(&self, other: &Self) -> bool {
        self.is(&other.font)
    }

    fn design(&self) -> &DesignMetrics {
        &self.design
    }

    fn set_design(&mut self, design: DesignMetrics) {
        self.design = design;
    }

    fn glyph(&self, character: char) -> (u16, f32) {
        let code = u32::from(character);
        let mut index = 0_u16;
        let mut metrics = DWRITE_GLYPH_METRICS::default();
        let (face, metric) = (&self.face, &raw mut metrics);
        // SAFETY: one character in, one glyph and its measures out, all owned
        // here. What fails leaves its zeros behind.
        unsafe {
            let _ = face.GetGlyphIndices(&raw const code, 1, &raw mut index);
            let _ = face.GetDesignGlyphMetrics(&raw const index, 1, metric, false);
        }
        #[expect(clippy::cast_precision_loss, reason = "an advance is a small number")]
        let advance = metrics.advanceWidth as f32;
        (index, advance / self.design.units_per_em)
    }

    /// The one of its family. Windows slants the upright one where that has none.
    /// Headings of the interface are half as heavy as what a terminal stresses,
    /// as in the windows of the system.
    fn cut(&self, font: FontUse) -> Option<Self> {
        let weight = match (font.is_bold, font.family) {
            (false, _) => DWRITE_FONT_WEIGHT_NORMAL,
            (true, Family::Interface) => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            (true, _) => DWRITE_FONT_WEIGHT_BOLD,
        };
        let style = if font.is_italic {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };
        // SAFETY: a plain query.
        let family = unsafe { self.font.GetFontFamily() }.ok()?;
        Self::new(nearest(&family, weight, style).ok()?).ok()
    }
}

/// The factory that every part of the program shares. Windows allows its use
/// from any thread.
fn factory() -> Result<IDWriteFactory5> {
    // SAFETY: a plain call.
    unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
}

/// The font of `family` with the weight `weight` and the style `style`, or the one
/// that comes next to it.
fn nearest(
    family: &IDWriteFontFamily,
    weight: DWRITE_FONT_WEIGHT,
    style: DWRITE_FONT_STYLE,
) -> Result<IDWriteFont3> {
    // SAFETY: a plain query.
    let font = unsafe { family.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style)? };
    font.cast()
}

/// The regular font of `family`.
fn regular(family: &IDWriteFontFamily) -> Result<IDWriteFont3> {
    nearest(family, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL)
}

/// The installed family `name`, in any language of its names.
fn family(factory: &IDWriteFactory2, name: &str) -> Result<Option<IDWriteFontFamily>> {
    let name = wide(name);
    let (mut index, mut exists) = (0, BOOL::default());
    // SAFETY: the name ends with a null and lives, like the places for the
    // answers, for the call.
    unsafe {
        let fonts = installed_fonts(factory)?;
        let name = PCWSTR(name.as_ptr());
        fonts.FindFamilyName(name, &raw mut index, &raw mut exists)?;
        exists
            .as_bool()
            .then(|| fonts.GetFontFamily(index))
            .transpose()
    }
}

/// The regular font of the family `name`, if that is installed.
fn installed(factory: &IDWriteFactory2, name: &str) -> Option<Loaded> {
    let family = family(factory, name).ok()??;
    Loaded::new(regular(&family).ok()?).ok()
}

/// The font of Windows for its own interface.
fn of_interface(factory: &IDWriteFactory2) -> Option<Loaded> {
    INTERFACE.iter().find_map(|name| installed(factory, name))
}

/// What the bold cut of that font measures, which is asked once, for the first
/// window that shows a heading.
fn measure_bold(characters: &[u32]) -> Vec<(u16, f32)> {
    let factory = factory().and_then(|factory| factory.cast());
    let font = factory.ok().and_then(|factory| of_interface(&factory));
    let bold = font.and_then(|font| font.cut(FontUse::HEADING));
    bold.map_or_else(Vec::new, |bold| bold.glyphs(characters))
}

/// The English name of `family`, or its first one when it has none.
fn family_name(family: &IDWriteFontFamily) -> Result<String> {
    let (mut index, mut exists) = (0, BOOL::default());
    // SAFETY: the places for the answers live for the calls, and the buffer
    // has room for the name and the null that ends it.
    unsafe {
        let names = family.GetFamilyNames()?;
        names.FindLocaleName(w!("en-us"), &raw mut index, &raw mut exists)?;
        let index = if exists.as_bool() { index } else { 0 };
        let mut name = vec![0; names.GetStringLength(index)? as usize + 1];
        names.GetString(index, &mut name)?;
        name.pop();
        Ok(String::from_utf16_lossy(&name))
    }
}

/// The names of the installed families that `counts`.
fn family_names(
    factory: &IDWriteFactory2,
    counts: impl Fn(&IDWriteFontFamily) -> bool,
) -> Vec<String> {
    let Ok(fonts) = installed_fonts(factory) else {
        return Vec::new();
    };
    // SAFETY: a plain query.
    let count = unsafe { fonts.GetFontFamilyCount() };
    let name = |index: u32| {
        // SAFETY: the number of a family.
        let family = unsafe { fonts.GetFontFamily(index) }.ok()?;
        counts(&family).then(|| family_name(&family).ok())?
    };
    (0..count).filter_map(name).collect()
}

/// The names of the installed families in which a text can show, for the list
/// of the settings: those that [`WindowFonts::choose`] takes. It opens every
/// font, so it is for a thread.
pub(crate) fn fonts_of_one_width() -> Vec<String> {
    let fits = |family: &IDWriteFontFamily| {
        let font = regular(family).and_then(Loaded::new);
        font.is_ok_and(|font| font.of_one_width().is_some())
    };
    let factory = factory().and_then(|factory| factory.cast());
    factory.map_or_else(|_| Vec::new(), |factory| family_names(&factory, fits))
}

/// The fonts of a window: that of the interface, those that the text and the
/// terminals are set in, and those for what they lack.
pub(crate) struct WindowFonts {
    factory: IDWriteFactory2,
    list: FontList<Loaded>,
    shaper: Shaper,
}

impl WindowFonts {
    /// Finds the font of the interface and that in which the text and the terminals
    /// show until [`choose`](Self::choose) names other ones.
    pub(crate) fn new() -> Result<Self> {
        let factory: IDWriteFactory2 = factory()?.cast()?;
        let code = CODE.iter().find_map(|name| {
            let mut font = installed(&factory, name)?;
            font.design = font.of_one_width()?;
            Some(font)
        });
        let mut list = FontList::new(code.ok_or_else(|| Error::from(E_FAIL))?);
        if let Some(font) = of_interface(&factory) {
            // Every window shows in the same one.
            static WIDTHS: OnceLock<Widths> = OnceLock::new();
            let widths = || Widths::new(|all| font.glyphs(all), measure_bold);
            let widths = WIDTHS.get_or_init(widths);
            list.set_interface(font, widths);
        }
        Ok(Self {
            shaper: Shaper::new(&factory),
            factory,
            list,
        })
    }

    /// Sets the text and the terminals in the regular fonts of the families that
    /// `style` names, when those are installed and have one width for all characters,
    /// and otherwise in the one that they have without a choice.
    pub(crate) fn choose(&mut self, style: &Style) {
        self.list
            .choose(style, |name| installed(&self.factory, name));
    }

    /// What became of the font chosen last for the text, and of that for the terminals.
    pub(crate) const fn chosen(&self) -> [TextFont; 2] {
        self.list.chosen_fonts()
    }

    /// The number of the installed font `font`, which it gets when it shows
    /// for the first time.
    fn load(&mut self, font: IDWriteFont3) -> Option<Face> {
        let known = self.list.find(|known| known.is(&font));
        known.or_else(|| self.list.load(Loaded::new(font).ok()?))
    }

    /// The measures of the font of the interface, of that of the text and of that of
    /// the terminals in `style`, for a window of `scale`.
    pub(crate) fn metrics(&self, style: &Style, scale: f32) -> [FontMetrics; 3] {
        self.list.metrics(style, scale)
    }

    /// How much of the pixels `run` covers at `origin`; `None` without ink.
    ///
    /// # Safety
    ///
    /// `run` must point to a glyph run whose lists are valid.
    unsafe fn coverage(
        &self,
        run: *const DWRITE_GLYPH_RUN,
        origin: (f32, f32),
    ) -> Result<Option<GlyphBitmap>> {
        // SAFETY: the caller answers for the run, and the bitmap is as large
        // as the bounds the analysis gives.
        unsafe {
            let analysis = self.factory.CreateGlyphRunAnalysis(
                run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_DEFAULT,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                origin.0,
                origin.1,
            )?;
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let width = u32::try_from(bounds.right - bounds.left).unwrap_or(0);
            let height = u32::try_from(bounds.bottom - bounds.top).unwrap_or(0);
            if width == 0 || height == 0 {
                return Ok(None);
            }
            let mut data = vec![0; width as usize * height as usize];
            analysis.CreateAlphaTexture(
                DWRITE_TEXTURE_ALIASED_1x1,
                &raw const bounds,
                &mut data,
            )?;
            Ok(Some(GlyphBitmap {
                left: bounds.left,
                top: bounds.top,
                width,
                height,
                pixels: Pixels::Coverage,
                data,
            }))
        }
    }

    /// `run` at `origin` in the colours of its font, or as
    /// [`coverage`](Self::coverage) does it when that has none for its glyphs.
    ///
    /// # Safety
    ///
    /// `run` must point to a glyph run whose lists are valid.
    unsafe fn colors(
        &self,
        run: *const DWRITE_GLYPH_RUN,
        origin: (f32, f32),
    ) -> Result<Option<GlyphBitmap>> {
        // SAFETY: the caller answers for the run; each layer is valid until
        // the next one is asked for.
        unsafe {
            let Ok(layers) = self.factory.TranslateColorGlyphRun(
                origin.0,
                origin.1,
                run,
                None,
                DWRITE_MEASURING_MODE_NATURAL,
                None,
                0,
            ) else {
                return self.coverage(run, origin);
            };
            let mut bitmaps = Vec::new();
            while layers.MoveNext()?.as_bool() {
                let layer = &*layers.GetCurrentRun()?;
                let origin = (layer.baselineOriginX, layer.baselineOriginY);
                let bitmap = self.coverage(&raw const layer.glyphRun, origin)?;
                bitmaps.extend(bitmap.map(|bitmap| (bitmap, color_of(layer))));
            }
            Ok(GlyphBitmap::from_layers(&bitmaps))
        }
    }
}

/// The colour of `layer`: red, green, blue and alpha.
fn color_of(layer: &DWRITE_COLOR_GLYPH_RUN) -> [f32; 4] {
    // A layer can ask for the colour of the text, which one bitmap for every
    // text cannot have. The emoji of Windows have none; a grey shows on light
    // and on dark.
    if u32::from(layer.paletteIndex) == DWRITE_NO_PALETTE_INDEX {
        return [0.5, 0.5, 0.5, 1.0];
    }
    let color = layer.runColor;
    [color.r, color.g, color.b, color.a]
}

impl Fonts for WindowFonts {
    fn face(&mut self, font: FontUse) -> Face {
        self.list.face(font)
    }

    fn glyph(&mut self, face: Face, character: char) -> (u16, f32) {
        self.list[face].glyph(character)
    }

    fn substitute(&mut self, text: &str, in_color: bool) -> Option<Face> {
        let font = self.shaper.font_for(text, in_color).ok()??;
        self.load(font)
    }

    fn sign(&mut self, character: char) -> Option<Face> {
        let factory = &self.factory;
        let names = || family_names(factory, |_| true);
        let find = |name: &str| installed(factory, name);
        self.list.for_sign(character, names, find)
    }

    fn shape(&mut self, face: Face, text: &str) -> Option<ShapedText> {
        self.shaper.shape(&self.list[face].face, text).ok()
    }

    fn rasterize(
        &mut self,
        face: Face,
        size: f32,
        glyphs: &[PlacedGlyph],
        in_color: bool,
    ) -> Option<GlyphBitmap> {
        let first = glyphs.first()?;
        let loaded = &self.list[face];
        let indices: Vec<u16> = glyphs.iter().map(|glyph| glyph.index).collect();
        let advances = vec![0.0_f32; glyphs.len()];
        // The run begins at the first glyph, and the others stand relative to
        // that.
        let offsets: Vec<DWRITE_GLYPH_OFFSET> = glyphs
            .iter()
            .map(|glyph| DWRITE_GLYPH_OFFSET {
                advanceOffset: glyph.x - first.x,
                ascenderOffset: glyph.y - first.y,
            })
            .collect();
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(loaded.face.clone())),
            fontEmSize: size,
            glyphCount: u32::try_from(glyphs.len()).unwrap_or(0),
            glyphIndices: indices.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            glyphOffsets: offsets.as_ptr(),
            isSideways: false.into(),
            bidiLevel: 0,
        };
        let origin = (first.x, -first.y);
        // SAFETY: the glyph run points to lists of its length that live until
        // the bitmap is made; the reference to the font face it holds is
        // released right after.
        let bitmap = unsafe {
            let bitmap = if in_color && loaded.has_colors {
                self.colors(&raw const run, origin)
            } else {
                self.coverage(&raw const run, origin)
            };
            ManuallyDrop::drop(&mut run.fontFace);
            bitmap
        };
        bitmap.unwrap_or_else(|error| {
            bracefly_core::report!("bracefly: a glyph cannot be drawn: {error}");
            None
        })
    }
}

#[cfg(test)]
mod tests {
    //! With fonts that every Windows 11 has. The builds on GitHub run on a Windows
    //! Server, which can lack some of them; a test that looks at one ends there early.

    use std::sync::Arc;

    use bracefly_core::fonts::{CODE_FONT, rank_for_signs};
    use bracefly_core::frame::{FontUse, TextFont};
    use bracefly_core::render::{Face, Fonts, LoadedFont, Pixels, PlacedGlyph};
    use bracefly_core::ui::Style;

    use super::{
        INTERFACE, WindowFonts, family, family_name, family_names, fonts_of_one_width, installed,
    };

    /// A font for code, how wide it is in em, and one for reading.
    const CODE: (&str, f32) = ("Consolas", 0.549_8);
    const READING: &str = "Arial";

    fn fonts() -> WindowFonts {
        WindowFonts::new().expect("the fonts of Windows")
    }

    /// Whether one of `names` is missing, which is a mistake but for the builds on GitHub.
    fn lacks(fonts: &WindowFonts, names: &[&str]) -> bool {
        let is_missing = |name: &&&str| installed(&fonts.factory, name).is_none();
        let missing: Vec<_> = names.iter().filter(is_missing).collect();
        let is_on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
        assert!(missing.is_empty() || is_on_github, "{missing:?}");
        !missing.is_empty()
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
        if lacks(&fonts, &[CODE_FONT, CODE.0, READING]) {
            return;
        }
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
            assert_ne!(fonts.metrics(&style, 2.0), usual);
            fonts.choose(&named(name));
            assert_eq!(fonts.metrics(&style, 2.0), usual, "{name}");
        }
    }

    #[test]
    fn a_font_that_does_not_count_says_why() {
        let mut fonts = fonts();
        if lacks(&fonts, &[CODE.0, READING]) {
            return;
        }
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
    fn the_list_has_the_fonts_in_which_a_text_shows_and_no_others() {
        let mut fonts = fonts();
        if lacks(&fonts, &[CODE.0, READING]) {
            return;
        }
        let listed = fonts_of_one_width();
        assert!(listed.iter().any(|name| name == CODE.0), "{listed:?}");
        let names = family_names(&fonts.factory, |_| true);
        assert!(names.iter().any(|name| name == READING), "{names:?}");
        for name in names {
            fonts.choose(&named(&name));
            let counts = fonts.chosen() == [TextFont::Chosen; 2];
            assert_eq!(listed.contains(&name), counts, "{name}");
        }
    }

    #[test]
    fn the_interface_shows_in_the_font_of_windows_with_its_widths() {
        let mut fonts = fonts();
        if lacks(&fonts, &INTERFACE[..1]) {
            return;
        }
        let face = fonts.face(FontUse::INTERFACE);
        let family = family(&fonts.factory, INTERFACE[0]).expect("no error");
        let family = family.expect("the font of Windows 11");
        assert_eq!(family_name(&family).expect("its name"), INTERFACE[0]);
        let same = installed(&fonts.factory, INTERFACE[0]).expect("the font");
        assert!(fonts.list[face].is_same(&same));
        assert_ne!(face, fonts.face(FontUse::TEXT));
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
            assert_eq!(fonts.glyph(face, character), together, "{character:?}");
        }
        let [wide, narrow] = ['W', 'i'].map(|character| fonts.glyph(face, character).1);
        assert!(wide > 0.8 && narrow < 0.3, "{wide} {narrow}");
    }

    #[test]
    fn headings_and_slanted_letters_have_a_cut_of_the_interface() {
        let mut fonts = fonts();
        if lacks(&fonts, &INTERFACE[..1]) {
            return;
        }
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
        if lacks(&fonts, &[CODE_FONT, CODE.0]) {
            return;
        }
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
        if lacks(&fonts, &[CODE_FONT]) {
            return;
        }
        let code = fonts.face(FontUse::TEXT);
        let (_, cell) = fonts.glyph(code, 'a');
        // An arrow is an empty glyph and one of its own in the last cell.
        let arrow = fonts.shape(code, "->").expect("two glyphs");
        assert!((arrow.advance - 2.0 * cell).abs() < 1e-3);
        let [_, last] = &arrow.glyphs[..] else {
            panic!("{arrow:?}");
        };
        assert!((last.x - cell).abs() < 1e-3);
        assert_ne!(last.index, fonts.glyph(code, '>').0);
        // Characters that do not join keep their glyphs.
        let word = fonts.shape(code, "ab").expect("two glyphs");
        let indices: Vec<u16> = word.glyphs.iter().map(|glyph| glyph.index).collect();
        assert_eq!(indices, ['a', 'b'].map(|own| fonts.glyph(code, own).0));
        // An accent finds its place above the letter, higher than above a low
        // one, and takes no room.
        let mut accent_above = |text: &str| {
            let letter = fonts.shape(code, text).expect("a letter");
            assert!((letter.advance - cell).abs() < 1e-3);
            let [_, accent] = letter.glyphs[..] else {
                panic!("{letter:?}");
            };
            accent.y
        };
        let (low, high) = (accent_above("x\u{301}"), accent_above("b\u{301}"));
        assert!(high > low + 0.1, "{low} {high}");
        // What the font lacks is left out.
        let lacking = fonts.shape(code, "a\u{6F22}").expect("a letter");
        assert_eq!(lacking.glyphs.len(), 1);
        assert!((lacking.advance - cell).abs() < 1e-3);
    }

    #[test]
    fn the_system_has_a_font_for_what_another_one_lacks() {
        let mut fonts = fonts();
        if lacks(&fonts, &["Segoe UI Emoji", "Segoe UI Symbol"]) {
            return;
        }
        let code = fonts.face(FontUse::TEXT);
        assert_eq!(fonts.glyph(code, '\u{6F22}').0, 0);
        let chinese = fonts.substitute("\u{6F22}", false).expect("a font");
        assert_ne!(chinese, code);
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
        // Without them a heart comes from a font for signs, where it is about
        // as wide as a letter is high.
        let sign = fonts.substitute("\u{2764}", false).expect("a font");
        let (heart, width) = fonts.glyph(sign, '\u{2764}');
        assert!(heart != 0 && width < 1.1, "{width}");
        // A letter with a mark that this font lacks gets one with both.
        let letter = fonts.substitute("a\u{363}", false).expect("a font");
        at_the_pen(&mut fonts, letter, 'a');
        at_the_pen(&mut fonts, letter, '\u{363}');
        // A code point without a character has no font.
        assert_eq!(fonts.substitute("\u{378}", false), None);
    }

    #[test]
    fn the_signs_of_a_prompt_come_from_a_font_that_is_made_for_them() {
        // A branch, which only shows where somebody installed such a font.
        const BRANCH: char = '\u{E0A0}';
        let mut fonts = fonts();
        let code = fonts.face(FontUse::TEXT);
        let names = family_names(&fonts.factory, |_| true);
        let is_there = names.iter().any(|name| rank_for_signs(name).is_some());
        let sign = fonts.sign(BRANCH);
        assert_eq!(sign.is_some(), is_there);
        if let Some(face) = sign {
            assert_ne!(face, code);
            at_the_pen(&mut fonts, face, BRANCH);
        }
    }

    #[test]
    fn a_bitmap_holds_all_of_its_glyphs() {
        let mut fonts = fonts();
        if lacks(&fonts, &[CODE_FONT]) {
            return;
        }
        let code = fonts.face(FontUse::TEXT);
        let [one] = at_the_pen(&mut fonts, code, 'H');
        let bitmap = |fonts: &mut WindowFonts, glyphs: &[PlacedGlyph]| {
            let bitmap = fonts.rasterize(code, 20.0, glyphs, false);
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
        let space = at_the_pen(&mut fonts, code, ' ');
        let bitmap = fonts.rasterize(code, 20.0, &space, false);
        assert_eq!(bitmap, None);
        assert_eq!(fonts.rasterize(code, 20.0, &[], false), None);
        // One that the system does not draw costs nothing else.
        assert_eq!(fonts.rasterize(code, f32::NAN, &[one], false), None);
    }
}
