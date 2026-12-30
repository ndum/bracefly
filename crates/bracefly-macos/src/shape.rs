//! What Core Text knows of a text and of the installed fonts: the glyphs that a
//! text takes in a font, with the ligatures of the font and the places of its
//! marks, the font in which the system shows a character that another one
//! lacks, and a font by its name.

use std::ptr::NonNull;

use bracefly_core::render::{PlacedGlyph, ShapedText};
use objc2_core_foundation::{
    CFArray, CFAttributedString, CFDictionary, CFNumber, CFRange, CFRetained, CFSet, CFString,
    CFType, CGAffineTransform, CGPoint, CGSize, kCFTypeSetCallBacks,
};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontManagerCopyAvailableFontFamilyNames, CTFontSymbolicTraits,
    CTLine, CTRun, kCTFontAttributeName, kCTFontFamilyNameAttribute, kCTFontVariationAttribute,
};

/// A font of macOS by its PostScript name.
pub(crate) fn system_font(name: &'static str) -> CFRetained<CTFont> {
    let name = CFString::from_static_str(name);
    // SAFETY: a null matrix stands for the identity.
    unsafe { CTFont::with_name(&name, 0.0, std::ptr::null()) }
}

/// The names of the installed families. Those of the system for itself begin
/// with a point and stay out.
pub(crate) fn family_names() -> impl Iterator<Item = String> {
    // SAFETY: the function returns an array of strings.
    let names = unsafe {
        let names = CTFontManagerCopyAvailableFontFamilyNames();
        CFRetained::cast_unchecked::<CFArray<CFString>>(names)
    };
    let names = names.to_vec().into_iter().map(|name| name.to_string());
    names.filter(|name| !name.starts_with('.'))
}

/// The regular font of the installed family `name`; `None` when there is no
/// such family.
pub(crate) fn installed_font(name: &str) -> Option<CFRetained<CTFont>> {
    let name = CFString::from_str(name);
    // SAFETY: a constant of Core Text.
    let key = unsafe { kCTFontFamilyNameAttribute };
    let attributes = CFDictionary::<CFString, CFString>::from_slices(&[key], &[&name]);
    let mut keys = [std::ptr::from_ref(key).cast()];
    // SAFETY: the set takes one string and keeps it; the attributes map a name
    // of Core Text to a value of its type; a null matrix stands for the
    // identity.
    unsafe {
        let mandatory = CFSet::new(None, keys.as_mut_ptr(), 1, &raw const kCFTypeSetCallBacks)?;
        let wanted = CTFontDescriptor::with_attributes(attributes.as_opaque());
        let found = wanted.matching_font_descriptor(Some(&mandatory))?;
        Some(CTFont::with_font_descriptor(&found, 0.0, std::ptr::null()))
    }
}

/// The bold cut of `font`: that of its family or, for a font with all weights in
/// one file, the same file with more weight. `None` when there is neither.
pub(crate) fn bold_font(font: &CTFont) -> Option<CFRetained<CTFont>> {
    /// The axis of the weight, `wght`, and the weight of bold letters on it.
    const WEIGHT: i32 = i32::from_be_bytes(*b"wght");
    const BOLD: f64 = 700.0;
    let bold = CTFontSymbolicTraits::TraitBold;
    // SAFETY: a null matrix keeps that of the font.
    let own = unsafe { font.copy_with_symbolic_traits(0.0, std::ptr::null(), bold, bold) };
    if own.is_some() {
        return own;
    }
    let (axis, weight) = (CFNumber::new_i32(WEIGHT), CFNumber::new_f64(BOLD));
    let weights = CFDictionary::<CFNumber, CFNumber>::from_slices(&[&*axis], &[&*weight]);
    // SAFETY: a constant of Core Text.
    let key = unsafe { kCTFontVariationAttribute };
    let attributes =
        CFDictionary::<CFString, CFDictionary>::from_slices(&[key], &[weights.as_opaque()]);
    // SAFETY: the attributes map a name of Core Text to a value of its type; a
    // null matrix keeps that of the font.
    let heavy = unsafe {
        let wanted = CTFontDescriptor::with_attributes(attributes.as_opaque());
        font.copy_with_attributes(0.0, std::ptr::null(), Some(&wanted))
    };
    // A font without that axis comes back as it was.
    (&*heavy != font).then_some(heavy)
}

/// The letters of `font` leaning to the right, as Windows draws them where a family
/// has no slanted cut. Each stays as wide as it is, which those of a cut need not.
pub(crate) fn slanted_font(font: &CTFont) -> CFRetained<CTFont> {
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
    unsafe { font.copy_with_attributes(0.0, &raw const matrix, None) }
}

/// The font in which macOS shows the cluster `text`: `first` or one that the
/// system has instead of it, in the language of the user; `None` when no font
/// has it.
pub(crate) fn font_for(first: &CTFont, text: &str) -> Option<CFRetained<CTFont>> {
    let text = CFString::from_str(text);
    let range = CFRange::new(0, text.length());
    // SAFETY: the range is that of the text, and the name is a plain query.
    let (font, name) = unsafe {
        let font = first.for_string_with_language(&text, range, None);
        let name = font.family_name().to_string();
        (font, name)
    };
    // The system always gives a font, and this one for what no font has.
    (name.trim_start_matches('.') != "LastResort").then_some(font)
}

/// Sets `text`, a cluster or a word, in `font`, with the features that the
/// font wants for every text, such as its ligatures. `units_per_em` is the
/// size of the font, so that all measures are in em.
pub(crate) fn shape(font: &CTFont, units_per_em: f32, text: &str) -> Option<ShapedText> {
    // SAFETY: a constant of Core Text.
    let key = unsafe { kCTFontAttributeName };
    let attributes = CFDictionary::<CFString, CTFont>::from_slices(&[key], &[font]);
    let text = CFString::from_str(text);
    // SAFETY: the attributes map a name of Core Text to a value of its type,
    // and the runs of the line are what the array holds.
    let (line, runs) = unsafe {
        let text = CFAttributedString::new(None, Some(&text), Some(attributes.as_opaque()))?;
        let line = CTLine::with_attributed_string(&text);
        let runs = CFRetained::cast_unchecked::<CFArray<CTRun>>(line.glyph_runs());
        (line, runs)
    };
    #[expect(clippy::cast_possible_truncation, reason = "places in one word")]
    let in_em = |units: f64| units as f32 / units_per_em;
    let own: &CFType = font;
    let mut shaped = ShapedText::default();
    // How far the glyphs reach that are left out.
    let mut left_out = 0.0;
    for run in runs.iter() {
        // SAFETY: the attributes of a run map names to values.
        let attributes = unsafe {
            CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(run.attributes())
        };
        let (glyphs, width) = glyphs_of(&run);
        // Core Text takes what the font lacks from another one.
        if attributes.get(key).is_some_and(|used| *used == *own) {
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
    drop(line);
    Some(shaped)
}

/// The glyphs of `run` with their places in the line, and how far they reach.
fn glyphs_of(run: &CTRun) -> (Vec<(u16, CGPoint)>, f64) {
    // SAFETY: a plain query.
    let count = usize::try_from(unsafe { run.glyph_count() }).unwrap_or(0);
    let mut glyphs = vec![0_u16; count];
    let mut places = vec![CGPoint::default(); count];
    let mut advances = vec![CGSize::default(); count];
    // The length zero means all of them.
    let all = CFRange::new(0, 0);
    // SAFETY: each list has room for every glyph of the run.
    unsafe {
        run.glyphs(all, NonNull::from(glyphs.as_mut_slice()).cast());
        run.positions(all, NonNull::from(places.as_mut_slice()).cast());
        run.advances(all, NonNull::from(advances.as_mut_slice()).cast());
    }
    let width = advances.iter().map(|advance| advance.width).sum();
    let glyphs = glyphs.into_iter().zip(places);
    // The last number stands for a glyph that shaping took away.
    let glyphs = glyphs.filter(|(index, _)| *index != u16::MAX);
    (glyphs.collect(), width)
}
