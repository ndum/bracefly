//! Core Text: fonts, their glyphs, and the lines that they make.

use super::*;

things! {
    CTFont;
    CTFontDescriptor;
    CTLine;
    CTRun;
}

numbers! {
    CTFontOrientation(u32) {
        Default = 0,
    }
    CTFontUIFontType(u32) {
        System = 2,
        EmphasizedSystem = 3,
    }
}

flags! {
    CTFontSymbolicTraits(u32) {
        TraitBold = 1 << 1,
        TraitColorGlyphs = 1 << 13,
    }
}

#[cfg_attr(target_os = "macos", link(name = "CoreText", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static kCTFontAttributeName: &'static CFString;
    pub(crate) safe static kCTFontFamilyNameAttribute: &'static CFString;
    pub(crate) safe static kCTFontVariationAttribute: &'static CFString;

    pub(crate) fn CTFontCreateCopyWithAttributes(
        font: &CTFont,
        size: f64,
        matrix: *const CGAffineTransform,
        attributes: Option<&CTFontDescriptor>,
    ) -> Option<Retained<CTFont>>;
    pub(crate) fn CTFontCreateCopyWithSymbolicTraits(
        font: &CTFont,
        size: f64,
        matrix: *const CGAffineTransform,
        value: CTFontSymbolicTraits,
        mask: CTFontSymbolicTraits,
    ) -> Option<Retained<CTFont>>;
    pub(crate) fn CTFontCreateForStringWithLanguage(
        font: &CTFont,
        text: &CFString,
        range: CFRange,
        language: Option<&CFString>,
    ) -> Option<Retained<CTFont>>;
    pub(crate) safe fn CTFontCreateUIFontForLanguage(
        kind: CTFontUIFontType,
        size: f64,
        language: Option<&CFString>,
    ) -> Option<Retained<CTFont>>;
    pub(crate) fn CTFontCreateWithFontDescriptor(
        descriptor: &CTFontDescriptor,
        size: f64,
        matrix: *const CGAffineTransform,
    ) -> Option<Retained<CTFont>>;
    pub(crate) fn CTFontCreateWithName(
        name: &CFString,
        size: f64,
        matrix: *const CGAffineTransform,
    ) -> Option<Retained<CTFont>>;

    pub(crate) safe fn CTFontCopyFamilyName(font: &CTFont) -> Option<Retained<CFString>>;
    pub(crate) safe fn CTFontGetAscent(font: &CTFont) -> f64;
    pub(crate) safe fn CTFontGetDescent(font: &CTFont) -> f64;
    pub(crate) safe fn CTFontGetSymbolicTraits(font: &CTFont) -> CTFontSymbolicTraits;
    pub(crate) safe fn CTFontGetUnitsPerEm(font: &CTFont) -> u32;

    pub(crate) fn CTFontDrawGlyphs(
        font: &CTFont,
        glyphs: *const u16,
        places: *const CGPoint,
        count: usize,
        context: &CGContext,
    );
    pub(crate) fn CTFontGetAdvancesForGlyphs(
        font: &CTFont,
        orientation: CTFontOrientation,
        glyphs: *const u16,
        advances: *mut CGSize,
        count: CFIndex,
    ) -> f64;
    pub(crate) fn CTFontGetBoundingRectsForGlyphs(
        font: &CTFont,
        orientation: CTFontOrientation,
        glyphs: *const u16,
        bounds: *mut CGRect,
        count: CFIndex,
    ) -> CGRect;
    pub(crate) fn CTFontGetGlyphsForCharacters(
        font: &CTFont,
        characters: *const u16,
        glyphs: *mut u16,
        count: CFIndex,
    ) -> bool;

    pub(crate) safe fn CTFontDescriptorCreateMatchingFontDescriptor(
        descriptor: &CTFontDescriptor,
        mandatory: Option<&CFSet>,
    ) -> Option<Retained<CTFontDescriptor>>;
    pub(crate) fn CTFontDescriptorCreateWithAttributes(
        attributes: &CFDictionary<CFString, CFType>,
    ) -> Option<Retained<CTFontDescriptor>>;

    pub(crate) safe fn CTFontManagerCopyAvailableFontFamilyNames()
    -> Option<Retained<CFArray<CFString>>>;
    pub(crate) safe fn CTFontManagerCreateFontDescriptorFromData(
        data: &CFData,
    ) -> Option<Retained<CTFontDescriptor>>;

    pub(crate) safe fn CTLineCreateWithAttributedString(
        text: &CFAttributedString,
    ) -> Option<Retained<CTLine>>;
    pub(crate) safe fn CTLineGetGlyphRuns(line: &CTLine) -> Option<&CFArray<CTRun>>;

    pub(crate) safe fn CTRunGetAttributes(run: &CTRun) -> Option<&CFDictionary<CFString, CFType>>;
    pub(crate) safe fn CTRunGetGlyphCount(run: &CTRun) -> CFIndex;
    pub(crate) fn CTRunGetAdvances(run: &CTRun, range: CFRange, advances: *mut CGSize);
    pub(crate) fn CTRunGetGlyphs(run: &CTRun, range: CFRange, glyphs: *mut u16);
    pub(crate) fn CTRunGetPositions(run: &CTRun, range: CFRange, places: *mut CGPoint);
}
