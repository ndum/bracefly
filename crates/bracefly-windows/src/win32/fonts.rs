//! DirectWrite: the installed fonts, their glyphs, and what it finds out about a text.

use super::*;

constants! {
    u32 {
        DWRITE_NO_PALETTE_INDEX = 0xFFFF,
    }
}

numbers! {
    DWRITE_FONT_STYLE(i32) {
        DWRITE_FONT_STYLE_ITALIC = 2,
        DWRITE_FONT_STYLE_NORMAL = 0,
    }
    DWRITE_FONT_WEIGHT(i32) {
        DWRITE_FONT_WEIGHT_BOLD = 700,
        DWRITE_FONT_WEIGHT_NORMAL = 400,
        DWRITE_FONT_WEIGHT_SEMI_BOLD = 600,
    }
    DWRITE_READING_DIRECTION(i32) {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT = 0,
    }
    DWRITE_FONT_STRETCH(i32) {
        DWRITE_FONT_STRETCH_NORMAL = 5,
    }
    DWRITE_MEASURING_MODE(i32) {
        DWRITE_MEASURING_MODE_NATURAL = 0,
    }
    DWRITE_TEXT_ANTIALIAS_MODE(i32) {
        DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE = 1,
    }
    DWRITE_GRID_FIT_MODE(i32) {
        DWRITE_GRID_FIT_MODE_DEFAULT = 0,
    }
    DWRITE_RENDERING_MODE(i32) {
        DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC = 5,
    }
    DWRITE_FACTORY_TYPE(i32) {
        DWRITE_FACTORY_TYPE_SHARED = 0,
    }
    DWRITE_TEXTURE_TYPE(i32) {
        DWRITE_TEXTURE_ALIASED_1x1 = 0,
    }
}

structures! {
    DWRITE_COLOR_GLYPH_RUN {
        glyphRun: DWRITE_GLYPH_RUN,
        glyphRunDescription: *mut c_void,
        baselineOriginX: f32,
        baselineOriginY: f32,
        runColor: DWRITE_COLOR_F,
        paletteIndex: u16,
    }
    DWRITE_FONT_METRICS {
        designUnitsPerEm: u16,
        ascent: u16,
        descent: u16,
        lineGap: i16,
        capHeight: u16,
        xHeight: u16,
        underlinePosition: i16,
        underlineThickness: u16,
        strikethroughPosition: i16,
        strikethroughThickness: u16,
    }
    DWRITE_GLYPH_METRICS {
        leftSideBearing: i32,
        advanceWidth: u32,
        rightSideBearing: i32,
        topSideBearing: i32,
        advanceHeight: u32,
        bottomSideBearing: i32,
        verticalOriginY: i32,
    }
    DWRITE_GLYPH_OFFSET {
        advanceOffset: f32,
        ascenderOffset: f32,
    }
    DWRITE_GLYPH_RUN {
        fontFace: *mut c_void,
        fontEmSize: f32,
        glyphCount: u32,
        glyphIndices: *const u16,
        glyphAdvances: *const f32,
        glyphOffsets: *const DWRITE_GLYPH_OFFSET,
        isSideways: BOOL,
        bidiLevel: u32,
    }
    DWRITE_LINE_BREAKPOINT {
        _bitfield: u8,
    }
    DWRITE_SCRIPT_ANALYSIS {
        script: u16,
        shapes: i32,
    }
    DWRITE_SHAPING_GLYPH_PROPERTIES {
        _bitfield: u16,
    }
    DWRITE_SHAPING_TEXT_PROPERTIES {
        _bitfield: u16,
    }
    DWRITE_COLOR_F {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    }
}

functions! {
    "dwrite.dll" {
        fn DWriteCreateFactory(kind: DWRITE_FACTORY_TYPE) as (
                kind => DWRITE_FACTORY_TYPE, &IDWriteFactory2::ID => *const GUID,
            ) => IDWriteFactory2;
    }
}

interfaces! {
    IDWriteFactory: IUnknown = 0xb859ee5a_d838_4b5b_a2e8_1adc7d93db48 {
        3 fn GetSystemFontCollection(
            fonts: *mut Option<IDWriteFontCollection>, looks_again: bool,
        ) -> HRESULT as Result<()>;
        21 fn CreateTextAnalyzer() => IDWriteTextAnalyzer;
    }
    IDWriteFactory2: IDWriteFactory = 0x0439fc60_ca44_4994_8dee_3a9af7b732ec {
        26 fn GetSystemFontFallback() => IDWriteFontFallback;
        28 fn TranslateColorGlyphRun(
            x: f32, y: f32, run: *const DWRITE_GLYPH_RUN, about: Option<*const c_void>,
            measuring: DWRITE_MEASURING_MODE, matrix: Option<*const c_void>, palette: u32,
        ) => IDWriteColorGlyphRunEnumerator;
        30 fn CreateGlyphRunAnalysis(
            run: *const DWRITE_GLYPH_RUN, matrix: Option<*const c_void>,
            rendering: DWRITE_RENDERING_MODE, measuring: DWRITE_MEASURING_MODE,
            grid: DWRITE_GRID_FIT_MODE, smoothing: DWRITE_TEXT_ANTIALIAS_MODE, x: f32, y: f32,
        ) => IDWriteGlyphRunAnalysis;
    }
    IDWriteColorGlyphRunEnumerator: IUnknown = 0xd31fbe17_f157_41a2_8d24_cb779e0560e8 {
        3 fn MoveNext() => BOOL;
        4 fn GetCurrentRun() => *mut DWRITE_COLOR_GLYPH_RUN;
    }
    IDWriteFont: IUnknown = 0xacd16696_8c14_4f5d_877e_fe3fc1d32737 {
        3 fn GetFontFamily() => IDWriteFontFamily;
        13 fn CreateFontFace() => IDWriteFontFace;
    }
    IDWriteFont3: IDWriteFont = 0x29748ed6_8c9c_4a6a_be0b_d912e8538944 {
        20 fn Equals(other: &IDWriteFont) -> BOOL;
    }
    IDWriteFontCollection: IUnknown = 0xa84cee02_3eea_4eee_a827_87c1a02a0fcc {
        3 fn GetFontFamilyCount() -> u32;
        4 fn GetFontFamily(place: u32) => IDWriteFontFamily;
        5 fn FindFamilyName(
            name: PCWSTR, place: *mut u32, is_there: *mut BOOL,
        ) -> HRESULT as Result<()>;
    }
    IDWriteFontFace: IUnknown = 0x5f49804d_7024_4d43_bfa9_d25984f53849 {
        8 fn GetMetrics(measures: *mut DWRITE_FONT_METRICS);
        10 fn GetDesignGlyphMetrics(
            glyphs: *const u16, count: u32, measures: *mut DWRITE_GLYPH_METRICS,
            is_sideways: bool,
        ) -> HRESULT as Result<()>;
        11 fn GetGlyphIndices(
            characters: *const u32, count: u32, glyphs: *mut u16,
        ) -> HRESULT as Result<()>;
    }
    IDWriteFontFace2: IDWriteFontFace = 0xd8b768ff_64bc_4e66_982b_ec8e87f693f7 {
        30 fn IsColorFont() -> BOOL;
    }
    IDWriteFontFallback: IUnknown = 0xefa008f9_f7a1_48bf_b05c_f224713cc0ff {
        3 fn MapCharacters(
            source: &IDWriteTextAnalysisSource, first: u32, length: u32,
            fonts: Option<&IDWriteFontCollection>, name: PCWSTR, weight: DWRITE_FONT_WEIGHT,
            style: DWRITE_FONT_STYLE, stretch: DWRITE_FONT_STRETCH, mapped: *mut u32,
            font: *mut Option<IDWriteFont>, scale: *mut f32,
        ) -> HRESULT as Result<()>;
    }
    IDWriteFontFamily: IUnknown = 0xda20d8ef_812a_4c43_9802_62ec4abd7add {
        6 fn GetFamilyNames() => IDWriteLocalizedStrings;
        7 fn GetFirstMatchingFont(
            weight: DWRITE_FONT_WEIGHT, stretch: DWRITE_FONT_STRETCH, style: DWRITE_FONT_STYLE,
        ) => IDWriteFont;
    }
    IDWriteGlyphRunAnalysis: IUnknown = 0x7d97dbf7_e085_42d4_81e3_6a883bded118 {
        3 fn GetAlphaTextureBounds(kind: DWRITE_TEXTURE_TYPE) => RECT;
        4 fn CreateAlphaTexture(
            kind: DWRITE_TEXTURE_TYPE, area: *const RECT, picture: &mut [u8],
        ) as (
            kind => DWRITE_TEXTURE_TYPE, area => *const RECT, picture.as_mut_ptr() => *mut u8,
            count(picture) => u32,
        ) -> HRESULT as Result<()>;
    }
    IDWriteLocalizedStrings: IUnknown = 0x08256209_099a_4b34_b86d_c22b110e7771 {
        4 fn FindLocaleName(
            name: PCWSTR, place: *mut u32, is_there: *mut BOOL,
        ) -> HRESULT as Result<()>;
        7 fn GetStringLength(place: u32) => u32;
        8 fn GetString(place: u32, text: &mut [u16]) as (
                place => u32, text.as_mut_ptr() => *mut u16, count(text) => u32,
            ) -> HRESULT as Result<()>;
    }
    IDWriteNumberSubstitution: IUnknown = 0x14885cc9_bab0_4f90_b6ed_5c366a2cd03d {}
    IDWriteTextAnalyzer: IUnknown = 0xb7e6163e_7f46_43b4_84b3_e4e6249c365d {
        3 fn AnalyzeScript(
            source: &IDWriteTextAnalysisSource, first: u32, length: u32,
            sink: &IDWriteTextAnalysisSink,
        ) -> HRESULT as Result<()>;
        7 fn GetGlyphs(
            text: PCWSTR, length: u32, face: &IDWriteFontFace, is_sideways: bool,
            from_right: bool, script: *const DWRITE_SCRIPT_ANALYSIS, locale: PCWSTR,
            digits: Option<&IDWriteNumberSubstitution>, features: Option<*const *const c_void>,
            lengths: Option<*const u32>, count: u32, most: u32, clusters: *mut u16,
            properties: *mut DWRITE_SHAPING_TEXT_PROPERTIES, glyphs: *mut u16,
            looks: *mut DWRITE_SHAPING_GLYPH_PROPERTIES, found: *mut u32,
        ) -> HRESULT as Result<()>;
        8 fn GetGlyphPlacements(
            text: PCWSTR, clusters: *const u16, properties: *mut DWRITE_SHAPING_TEXT_PROPERTIES,
            length: u32, glyphs: *const u16, looks: *const DWRITE_SHAPING_GLYPH_PROPERTIES,
            found: u32, face: &IDWriteFontFace, size: f32, is_sideways: bool, from_right: bool,
            script: *const DWRITE_SCRIPT_ANALYSIS, locale: PCWSTR,
            features: Option<*const *const c_void>, lengths: Option<*const u32>, count: u32,
            advances: *mut f32, offsets: *mut DWRITE_GLYPH_OFFSET,
        ) -> HRESULT as Result<()>;
    }
}

offered! {
    IDWriteTextAnalysisSink: IDWriteTextAnalysisSink_Impl
        = 0x5810cd44_0ca0_4701_b3fa_bec5182ae4f6
    {
        3 fn SetScriptAnalysis(
            first: u32, length: u32, script: *const DWRITE_SCRIPT_ANALYSIS,
        ) -> HRESULT as Result<()>;
        4 fn SetLineBreakpoints(
            first: u32, length: u32, breaks: *const DWRITE_LINE_BREAKPOINT,
        ) -> HRESULT as Result<()>;
        5 fn SetBidiLevel(
            first: u32, length: u32, explicit: u8, resolved: u8,
        ) -> HRESULT as Result<()>;
        6 fn SetNumberSubstitution(
            first: u32, length: u32, digits: Option<&IDWriteNumberSubstitution>,
        ) -> HRESULT as Result<()>;
    }
    IDWriteTextAnalysisSource: IDWriteTextAnalysisSource_Impl
        = 0x688e1a58_5094_47c8_adc8_fbcea60ae92b
    {
        3 fn GetTextAtPosition(
            first: u32, text: *mut *mut u16, length: *mut u32,
        ) -> HRESULT as Result<()>;
        4 fn GetTextBeforePosition(
            first: u32, text: *mut *mut u16, length: *mut u32,
        ) -> HRESULT as Result<()>;
        5 fn GetParagraphReadingDirection() -> DWRITE_READING_DIRECTION;
        6 fn GetLocaleName(
            first: u32, length: *mut u32, locale: *mut *mut u16,
        ) -> HRESULT as Result<()>;
        7 fn GetNumberSubstitution(first: u32, length: *mut u32) => IDWriteNumberSubstitution;
    }
}
