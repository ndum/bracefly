//! What Core Text knows of a text and of the installed fonts: the glyphs that a
//! text takes in a font, with the ligatures of the font and the places of its
//! marks, the font in which the system shows a character that another one
//! lacks, and a font by its name.

use crate::apple::{
    CFAttributedStringCreate, CFDictionary, CFNumber, CFRange, CFSet, CFString, CFType,
    CGAffineTransform, CGPoint, CGSize, CTFont, CTFontCopyFamilyName,
    CTFontCreateCopyWithAttributes, CTFontCreateCopyWithSymbolicTraits,
    CTFontCreateForStringWithLanguage, CTFontCreateWithFontDescriptor, CTFontCreateWithName,
    CTFontDescriptorCreateMatchingFontDescriptor, CTFontDescriptorCreateWithAttributes,
    CTFontManagerCopyAvailableFontFamilyNames, CTFontSymbolicTraits,
    CTLineCreateWithAttributedString, CTLineGetGlyphRuns, CTRun, CTRunGetAdvances,
    CTRunGetAttributes, CTRunGetGlyphCount, CTRunGetGlyphs, CTRunGetPositions, Retained,
    autoreleasepool, kCTFontAttributeName, kCTFontFamilyNameAttribute, kCTFontVariationAttribute,
};
use std::ptr::null;

use bracefly_core::render::{PlacedGlyph, ShapedText};

/// A font of macOS by its PostScript name.
pub(crate) fn system_font(name: &str) -> Option<Retained<CTFont>> {
    // SAFETY: a null matrix stands for the identity.
    unsafe { CTFontCreateWithName(&CFString::from_str(name), 0.0, null()) }
}

/// The names of the installed families. Those of the system for itself begin
/// with a point and stay out.
pub(crate) fn family_names() -> impl Iterator<Item = String> {
    // macOS sorts them and leaves an object behind for each comparison, also on a thread.
    let names = autoreleasepool(|| {
        CTFontManagerCopyAvailableFontFamilyNames().map_or_else(Vec::new, |names| {
            names.iter().map(ToString::to_string).collect::<Vec<_>>()
        })
    });
    names.into_iter().filter(|name| !name.starts_with('.'))
}

/// The regular font of the installed family `name`; `None` when there is no
/// such family.
pub(crate) fn installed_font(name: &str) -> Option<Retained<CTFont>> {
    let key = kCTFontFamilyNameAttribute;
    let attributes = CFDictionary::from_slices([key], [&*CFString::from_str(name)]);
    // SAFETY: the attributes map a name of Core Text to a value of its type; a null
    // matrix stands for the identity.
    unsafe {
        let wanted = CTFontDescriptorCreateWithAttributes(attributes.of_any_values())?;
        let mandatory = CFSet::of(key);
        let found = CTFontDescriptorCreateMatchingFontDescriptor(&wanted, Some(&mandatory))?;
        CTFontCreateWithFontDescriptor(&found, 0.0, null())
    }
}

/// The bold cut of `font`: that of its family or, for a font with all weights in
/// one file, the same file with more weight. `None` when there is neither.
pub(crate) fn bold_font(font: &CTFont) -> Option<Retained<CTFont>> {
    /// The axis of the weight, `wght`, and the weight of bold letters on it.
    const WEIGHT: i32 = i32::from_be_bytes(*b"wght");
    const BOLD: f64 = 700.0;
    let bold = CTFontSymbolicTraits::TraitBold;
    // SAFETY: a null matrix keeps that of the font.
    let own = unsafe { CTFontCreateCopyWithSymbolicTraits(font, 0.0, null(), bold, bold) };
    if own.is_some() {
        return own;
    }
    let (axis, weight) = (CFNumber::from_i32(WEIGHT), CFNumber::from_f64(BOLD));
    let weights = CFDictionary::from_slices([&*axis], [&*weight]);
    let attributes = CFDictionary::from_slices([kCTFontVariationAttribute], [&*weights]);
    // SAFETY: the attributes map a name of Core Text to a value of its type; a
    // null matrix keeps that of the font.
    let heavy = unsafe {
        let wanted = CTFontDescriptorCreateWithAttributes(attributes.of_any_values())?;
        CTFontCreateCopyWithAttributes(font, 0.0, null(), Some(&wanted))?
    };
    // A font without that axis comes back as it was.
    (&*heavy != font).then_some(heavy)
}

/// The letters of `font` leaning to the right, as Windows draws them where a family
/// has no slanted cut. Each stays as wide as it is, which those of a cut need not.
pub(crate) fn slanted_font(font: &CTFont) -> Option<Retained<CTFont>> {
    /// How far a letter leans for each pixel of its height.
    const SLANT: f64 = 0.2;
    let matrix = CGAffineTransform {
        a: 1.0,
        b: 0.0,
        c: SLANT,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };
    // SAFETY: the matrix lives for the call, which copies it.
    unsafe { CTFontCreateCopyWithAttributes(font, 0.0, &raw const matrix, None) }
}

/// The font in which macOS shows the cluster `text`: `first` or one that the
/// system has instead of it, in the language of the user; `None` when no font
/// has it.
pub(crate) fn font_for(first: &CTFont, text: &str) -> Option<Retained<CTFont>> {
    let text = CFString::from_str(text);
    let whole = CFRange {
        location: 0,
        length: text.len(),
    };
    // SAFETY: the range is that of the text.
    let font = unsafe { CTFontCreateForStringWithLanguage(first, &text, whole, None) }?;
    let name = CTFontCopyFamilyName(&font)?.to_string();
    // The system always gives a font, and this one for what no font has.
    (name.trim_start_matches('.') != "LastResort").then_some(font)
}

/// Sets `text`, a cluster or a word, in `font`, with the features that the
/// font wants for every text, such as its ligatures. `units_per_em` is the
/// size of the font, so that all measures are in em.
pub(crate) fn shape(font: &CTFont, units_per_em: f32, text: &str) -> Option<ShapedText> {
    let key = kCTFontAttributeName;
    let attributes = CFDictionary::from_slices([key], [font]);
    let (text, attributes) = (CFString::from_str(text), attributes.of_any_values());
    // SAFETY: the attributes map a name of Core Text to a value of its type.
    let text = unsafe { CFAttributedStringCreate(None, &text, Some(attributes)) }?;
    let line = CTLineCreateWithAttributedString(&text)?;
    #[expect(clippy::cast_possible_truncation, reason = "places in one word")]
    let in_em = |units: f64| units as f32 / units_per_em;
    let own: &CFType = font;
    let mut shaped = ShapedText::default();
    // How far the glyphs reach that are left out.
    let mut left_out = 0.0;
    for run in CTLineGetGlyphRuns(&line)?.iter() {
        let used = CTRunGetAttributes(run).and_then(|attributes| attributes.get(key));
        let (glyphs, width) = glyphs_of(run);
        // Core Text takes what the font lacks from another one.
        if used.is_some_and(|used| used == own) {
            shaped.advance += in_em(width);
            let glyphs = glyphs.into_iter().map(|(index, place)| PlacedGlyph {
                index,
                x: in_em(place.x - left_out),
                y: in_em(place.y),
            });
            shaped.glyphs.extend(glyphs);
        } else {
            left_out += width;
        }
    }
    Some(shaped)
}

/// The glyphs of `run` with their places in the line, and how far they reach.
fn glyphs_of(run: &CTRun) -> (Vec<(u16, CGPoint)>, f64) {
    let count = usize::try_from(CTRunGetGlyphCount(run)).unwrap_or(0);
    let mut glyphs = vec![0_u16; count];
    let mut places = vec![CGPoint::default(); count];
    let mut advances = vec![CGSize::default(); count];
    // The length zero means all of them.
    let all = CFRange::default();
    // SAFETY: each list has room for every glyph of the run.
    unsafe {
        CTRunGetGlyphs(run, all, glyphs.as_mut_ptr());
        CTRunGetPositions(run, all, places.as_mut_ptr());
        CTRunGetAdvances(run, all, advances.as_mut_ptr());
    }
    let width = advances.iter().map(|advance| advance.width).sum();
    let glyphs = glyphs.into_iter().zip(places);
    // The last number stands for a glyph that shaping took away.
    let glyphs = glyphs.filter(|(index, _)| *index != u16::MAX);
    (glyphs.collect(), width)
}
