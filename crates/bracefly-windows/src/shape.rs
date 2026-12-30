//! What DirectWrite knows of a text: the glyphs that it takes in a font, with
//! the ligatures of the font and the places of its marks, and the font in which
//! the system shows a character that another one lacks.

use std::sync::{Arc, OnceLock};

use bracefly_core::render::{PlacedGlyph, ShapedText};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_GLYPH_OFFSET, DWRITE_LINE_BREAKPOINT, DWRITE_READING_DIRECTION,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_SCRIPT_ANALYSIS,
    DWRITE_SHAPING_GLYPH_PROPERTIES, DWRITE_SHAPING_TEXT_PROPERTIES, IDWriteFactory2, IDWriteFont,
    IDWriteFont3, IDWriteFontCollection, IDWriteFontFace, IDWriteFontFallback,
    IDWriteNumberSubstitution, IDWriteTextAnalysisSink, IDWriteTextAnalysisSink_Impl,
    IDWriteTextAnalysisSource, IDWriteTextAnalysisSource_Impl, IDWriteTextAnalyzer,
};
use windows::core::{ComObject, Error, Interface, OutRef, PCWSTR, Ref, Result, implement_decl, w};

/// The fonts of Windows with the emoji and with the other signs. The first one
/// is asked first for what is to have colours, because a digit in a key, for
/// one, would else show in the font of the interface of Windows. The second one
/// is asked first for the rest: Windows takes many signs from the font of the
/// emoji, too, where they are made for colours and larger.
const EMOJI: PCWSTR = w!("Segoe UI Emoji");
const SIGNS: PCWSTR = w!("Segoe UI Symbol");

/// A text that DirectWrite asks about itself, and that keeps the script it
/// finds for the start of the text.
struct Text {
    units: Vec<u16>,
    /// The language and the region of the user, closed by a null.
    locale: Arc<[u16]>,
    script: OnceLock<DWRITE_SCRIPT_ANALYSIS>,
}

implement_decl! { impl Text as Text_Impl: [IDWriteTextAnalysisSource, IDWriteTextAnalysisSink] }

/// Where `units` begin and how many they are, as DirectWrite takes an answer;
/// null for none.
fn answer(units: &[u16]) -> (*mut u16, u32) {
    let start = if units.is_empty() {
        std::ptr::null_mut()
    } else {
        units.as_ptr().cast_mut()
    };
    (start, count(units))
}

/// How many `items` there are.
fn count<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

impl IDWriteTextAnalysisSource_Impl for Text_Impl {
    fn GetTextAtPosition(
        &self,
        position: u32,
        text: *mut *mut u16,
        length: *mut u32,
    ) -> Result<()> {
        let after = self.units.get(position as usize..);
        // SAFETY: DirectWrite gives places for both answers and reads the text
        // only during the call to which this object was passed.
        unsafe { (*text, *length) = answer(after.unwrap_or_default()) };
        Ok(())
    }

    fn GetTextBeforePosition(
        &self,
        position: u32,
        text: *mut *mut u16,
        length: *mut u32,
    ) -> Result<()> {
        let before = self.units.get(..position as usize);
        // SAFETY: as above.
        unsafe { (*text, *length) = answer(before.unwrap_or_default()) };
        Ok(())
    }

    fn GetParagraphReadingDirection(&self) -> DWRITE_READING_DIRECTION {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    }

    fn GetLocaleName(&self, position: u32, length: *mut u32, locale: *mut *mut u16) -> Result<()> {
        // SAFETY: as above.
        unsafe {
            *length = count(&self.units).saturating_sub(position);
            *locale = self.locale.as_ptr().cast_mut();
        }
        Ok(())
    }

    fn GetNumberSubstitution(
        &self,
        position: u32,
        length: *mut u32,
        substitution: OutRef<IDWriteNumberSubstitution>,
    ) -> Result<()> {
        // SAFETY: as above.
        unsafe { *length = count(&self.units).saturating_sub(position) };
        substitution.write(None)
    }
}

impl IDWriteTextAnalysisSink_Impl for Text_Impl {
    fn SetScriptAnalysis(
        &self,
        _position: u32,
        _length: u32,
        script: *const DWRITE_SCRIPT_ANALYSIS,
    ) -> Result<()> {
        // The parts of the text come in order, and the first one counts for
        // the whole, which is a cluster or a word.
        // SAFETY: DirectWrite passes a script that it found.
        let _ = self.script.set(unsafe { *script });
        Ok(())
    }

    fn SetLineBreakpoints(
        &self,
        _position: u32,
        _length: u32,
        _breakpoints: *const DWRITE_LINE_BREAKPOINT,
    ) -> Result<()> {
        Ok(())
    }

    fn SetBidiLevel(&self, _: u32, _: u32, _explicit: u8, _resolved: u8) -> Result<()> {
        Ok(())
    }

    fn SetNumberSubstitution(
        &self,
        _position: u32,
        _length: u32,
        _substitution: Ref<IDWriteNumberSubstitution>,
    ) -> Result<()> {
        Ok(())
    }
}

/// Sets texts in fonts and finds fonts for texts. What it takes for that is
/// made when it is first needed, because most windows show neither ligatures
/// nor a character that their font lacks.
pub(crate) struct Shaper {
    factory: IDWriteFactory2,
    locale: Arc<[u16]>,
    analyzer: Option<IDWriteTextAnalyzer>,
    fallback: Option<(IDWriteFontFallback, IDWriteFontCollection)>,
}

impl Shaper {
    pub(crate) fn new(factory: &IDWriteFactory2) -> Self {
        // The documented size LOCALE_NAME_MAX_LENGTH; it stays empty when the
        // system does not answer.
        let mut locale = [0_u16; 85];
        // SAFETY: a plain query of the user's settings into this buffer.
        unsafe { GetUserDefaultLocaleName(&mut locale) };
        Self {
            factory: factory.clone(),
            locale: Arc::new(locale),
            analyzer: None,
            fallback: None,
        }
    }

    fn text(&self, text: &str) -> ComObject<Text> {
        ComObject::new(Text {
            units: text.encode_utf16().collect(),
            locale: Arc::clone(&self.locale),
            script: OnceLock::new(),
        })
    }

    /// Sets `text`, a cluster or a word, in the font `face`, with the features
    /// that the font wants for every text, such as its ligatures.
    pub(crate) fn shape(&mut self, face: &IDWriteFontFace, text: &str) -> Result<ShapedText> {
        let text = self.text(text);
        let length = count(&text.units);
        // The room that the documentation of `GetGlyphs` proposes.
        let most = length.saturating_mul(3) / 2 + 16;
        let mut clusters = vec![0_u16; length as usize];
        let mut properties = vec![DWRITE_SHAPING_TEXT_PROPERTIES::default(); length as usize];
        let mut indices = vec![0_u16; most as usize];
        let mut looks = vec![DWRITE_SHAPING_GLYPH_PROPERTIES::default(); most as usize];
        let mut advances = vec![0.0_f32; most as usize];
        let mut offsets = vec![DWRITE_GLYPH_OFFSET::default(); most as usize];
        let mut found = 0;
        // SAFETY: every list holds as many elements as the calls are told,
        // which write no more glyphs than there is room for; the text lives
        // until they return.
        unsafe {
            let analyzer = match &self.analyzer {
                Some(analyzer) => analyzer,
                None => self.analyzer.insert(self.factory.CreateTextAnalyzer()?),
            };
            let source: IDWriteTextAnalysisSource = text.to_interface();
            let sink: IDWriteTextAnalysisSink = text.to_interface();
            analyzer.AnalyzeScript(&source, 0, length, &sink)?;
            let script = text.script.get().copied().unwrap_or_default();
            let units = PCWSTR(text.units.as_ptr());
            analyzer.GetGlyphs(
                units,
                length,
                face,
                false,
                false,
                &raw const script,
                PCWSTR::null(),
                None,
                None,
                None,
                0,
                most,
                clusters.as_mut_ptr(),
                properties.as_mut_ptr(),
                indices.as_mut_ptr(),
                looks.as_mut_ptr(),
                &raw mut found,
            )?;
            // At a size of one, so that all measures are in em.
            analyzer.GetGlyphPlacements(
                units,
                clusters.as_ptr(),
                properties.as_mut_ptr(),
                length,
                indices.as_ptr(),
                looks.as_ptr(),
                found,
                face,
                1.0,
                false,
                false,
                &raw const script,
                PCWSTR::null(),
                None,
                None,
                0,
                advances.as_mut_ptr(),
                offsets.as_mut_ptr(),
            )?;
        }
        let mut shaped = ShapedText::default();
        let glyphs = indices.iter().zip(&advances).zip(&offsets);
        let glyphs = glyphs.take(found as usize);
        for ((index, advance), offset) in glyphs.filter(|((index, _), _)| **index != 0) {
            shaped.glyphs.push(PlacedGlyph {
                index: *index,
                x: shaped.advance + offset.advanceOffset,
                y: offset.ascenderOffset,
            });
            shaped.advance += advance;
        }
        Ok(shaped)
    }

    /// The font in which Windows shows the cluster `text`, or at least its
    /// start, `in_color` the one with the emoji, if that has it; `None` when no
    /// font has it.
    pub(crate) fn font_for(&mut self, text: &str, in_color: bool) -> Result<Option<IDWriteFont3>> {
        let text = self.text(text);
        let source: IDWriteTextAnalysisSource = text.to_interface();
        let length = count(&text.units);
        let mut font = None::<IDWriteFont>;
        // SAFETY: the text and the places for the answers live for the calls.
        unsafe {
            let (fallback, collection) = match &self.fallback {
                Some(fallback) => fallback,
                None => self.fallback.insert((
                    self.factory.GetSystemFontFallback()?,
                    installed_fonts(&self.factory)?,
                )),
            };
            // A font that is asked first is also taken for a letter alone when
            // it lacks the mark on it, so it must have the whole; else Windows
            // chooses by itself.
            for first in [if in_color { EMOJI } else { SIGNS }, PCWSTR::null()] {
                let (mut mapped, mut scale) = (0, 0.0);
                fallback.MapCharacters(
                    &source,
                    0,
                    length,
                    collection,
                    first,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    &raw mut mapped,
                    &raw mut font,
                    &raw mut scale,
                )?;
                if mapped == length {
                    break;
                }
            }
        }
        font.map(|font| font.cast()).transpose()
    }
}

/// The fonts that are installed. Windows learns of a new one by itself, a
/// little later; asking it to look costs a tenth of a second.
pub(crate) fn installed_fonts(factory: &IDWriteFactory2) -> Result<IDWriteFontCollection> {
    let mut collection = None;
    // SAFETY: the place for the answer lives for the call.
    unsafe { factory.GetSystemFontCollection(&raw mut collection, false)? };
    collection.ok_or_else(|| Error::from(E_FAIL))
}
