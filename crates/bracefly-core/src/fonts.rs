//! The fonts of the editor and their measures: the text shows in Cascadia Code
//! unless the settings name another font, a terminal in that of the text unless
//! they name one for it, and the interface in the font of the system, whose
//! letters have widths of their own.
//!
//! Windows has Cascadia Code. For macOS the program carries it in its bytes,
//! release 2407.24 as its variable file, unchanged and with its licence; the
//! layer of that system loads it without installing it.

use std::sync::OnceLock;

use crate::frame::FontMetrics;
use crate::ui::Style;

/// The font of the text unless the settings name another one.
pub const CODE_FONT: &str = "Cascadia Code";

/// That font, upright and in every weight, for the systems that lack it.
pub const CASCADIA_CODE: &[u8] = include_bytes!("../../../assets/fonts/CascadiaCode.ttf");

/// The SIL Open Font License 1.1 of Cascadia Code, which travels with every
/// copy of the font and is shown in About Bracefly where the program carries
/// it.
pub const CASCADIA_CODE_LICENSE: &str = include_str!("../../../assets/fonts/OFL.txt");

/// The height of a line of the interface as a multiple of the size of its
/// font.
const LINE_HEIGHT: f32 = 1.2;

/// The height of a line of a terminal as a multiple of what the letters of its font
/// need.
const TERMINAL_LINE: f32 = 1.2;

/// The height of the capital letters in em, about the same in every font for
/// reading. The capitals of the interface stand in the middle of their line,
/// beside the icons.
const CAPITALS: f32 = 0.7;

/// The width of a cell in em in the font of the interface, whose letters have
/// widths of their own. The parts of the interface are laid out in this unit.
const CELL: f32 = 0.6;

/// What a platform layer measures of a font for a list of characters: the number
/// of the glyph of each, which is zero for one that the font lacks, and how far it
/// reaches, in em.
type Measured = Vec<(u16, f32)>;

/// How wide the characters of the interface's font are, in its cells. The core
/// lays out every short text by them, so the system is asked for them once, and
/// for those of the bold cut once something shows in that.
#[derive(Debug)]
pub struct Widths {
    regular: Vec<f32>,
    bold: OnceLock<Vec<f32>>,
    measure_bold: fn(&[u32]) -> Measured,
}

impl PartialEq for Widths {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other) || self.regular == other.regular
    }
}

impl Widths {
    /// The first character and the one after the last of each stretch that is
    /// known: the alphabets in which most names are written, and signs, among
    /// them those on the keys of a Mac. Any other character takes one cell or
    /// two, and is drawn to fit in there.
    const KNOWN: [(u32, u32); 4] = [
        (0x20, 0x530),
        (0x1E00, 0x1F00),
        (0x2000, 0x2400),
        (0x2580, 0x2600),
    ];

    /// The widths of a font by what `measure` gives for a list of characters,
    /// asked once for all of them, and those of its bold cut by `measure_bold`.
    #[must_use]
    pub fn new(
        measure: impl FnOnce(&[u32]) -> Measured,
        measure_bold: fn(&[u32]) -> Measured,
    ) -> Self {
        Self {
            regular: Self::measured(measure),
            bold: OnceLock::new(),
            measure_bold,
        }
    }

    fn measured(measure: impl FnOnce(&[u32]) -> Measured) -> Vec<f32> {
        let known = Self::KNOWN.into_iter().flat_map(|(first, end)| first..end);
        let known: Vec<u32> = known.collect();
        let measured = measure(&known).into_iter().map(Some);
        let measured = measured.chain(std::iter::repeat(None)).take(known.len());
        let width = |measured: Option<(u16, f32)>| match measured {
            None | Some((0, _)) => 1.0,
            Some((_, advance)) => advance / CELL,
        };
        measured.map(width).collect()
    }

    /// The cells that `character` takes, one cluster by itself, in the regular cut
    /// or in the bold one.
    #[must_use]
    pub fn of(&self, character: char, is_bold: bool) -> f32 {
        let widths = if is_bold {
            self.bold.get_or_init(|| Self::measured(self.measure_bold))
        } else {
            &self.regular
        };
        let code = u32::from(character);
        let mut before = 0;
        for (first, end) in Self::KNOWN {
            if (first..end).contains(&code) {
                return widths[(before + code - first) as usize];
            }
            before += end - first;
        }
        1.0
    }
}

/// The measures of a font in its design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignMetrics {
    /// The design units per em.
    pub units_per_em: f32,
    /// The height above the baseline.
    pub ascent: f32,
    /// The depth below the baseline, as a positive number.
    pub descent: f32,
    /// The advance of every character of the monospaced font.
    pub advance: f32,
}

impl DesignMetrics {
    /// Reads the measures from the `head` and `hhea` tables of an OpenType
    /// font; `None` if it lacks them.
    #[must_use]
    pub fn read(font: &[u8]) -> Option<Self> {
        let head = table(font, *b"head")?;
        let hhea = table(font, *b"hhea")?;
        Some(Self {
            units_per_em: f32::from(u16_at(head, 18)?),
            ascent: f32::from(i16_at(hhea, 4)?),
            descent: -f32::from(i16_at(hhea, 6)?),
            advance: f32::from(u16_at(hhea, 10)?),
        })
    }

    /// The measures with the advance of the characters of a font for code,
    /// which `advance` gives in em; `None` when the letters, digits and signs
    /// of ASCII are not all there and equally wide.
    #[must_use]
    pub fn with_one_width(self, mut advance: impl FnMut(char) -> Option<f32>) -> Option<Self> {
        let width = advance(' ').filter(|width| *width > 0.0)?;
        let is_as_wide =
            |character| advance(character).is_some_and(|other| (other - width).abs() < 0.001);
        (' '..='~').all(is_as_wide).then_some(Self {
            advance: width * self.units_per_em,
            ..self
        })
    }

    /// The measures as the font of the text in a window of `scale` that looks
    /// like `style`.
    #[must_use]
    pub fn of_text(&self, style: &Style, scale: f32) -> FontMetrics {
        self.at_size(style.font_size * scale, style.line_height)
    }

    /// The measures as the font of the terminals in such a window.
    #[must_use]
    pub fn of_terminal(&self, style: &Style, scale: f32) -> FontMetrics {
        let needed = (self.ascent + self.descent) / self.units_per_em;
        self.at_size(style.terminal_font_size * scale, TERMINAL_LINE * needed)
    }

    /// The measures as the font of the interface in such a window, whose
    /// characters are as wide as `widths` says. Its lines have a height of
    /// their own, since the setting for it is one of the text.
    #[must_use]
    pub fn of_interface(
        &self,
        style: &Style,
        scale: f32,
        widths: Option<&'static Widths>,
    ) -> FontMetrics {
        let cell = widths.map_or(self.advance, |_| CELL * self.units_per_em);
        let font = Self {
            advance: cell,
            ..*self
        };
        let font = font.at_size(style.interface_font_size * scale, LINE_HEIGHT);
        FontMetrics {
            widths,
            ascent: ((font.line_height + CAPITALS * font.size) / 2.0).round(),
            ..font
        }
    }

    /// The measures at `size` pixels in lines of `line_height` times that
    /// size. The leading beyond the font's own ascent and descent is split
    /// between the top and the bottom of the line.
    fn at_size(&self, size: f32, line_height: f32) -> FontMetrics {
        let per_unit = size / self.units_per_em;
        let line_height = (size * line_height).round();
        let (ascent, descent) = (self.ascent * per_unit, self.descent * per_unit);
        FontMetrics {
            size,
            cell_width: self.advance * per_unit,
            line_height,
            ascent: ((line_height - ascent - descent) / 2.0 + ascent).round(),
            height: ascent + descent,
            widths: None,
            is_bold: false,
        }
    }
}

/// How well a font of the family `name` serves for the signs that a prompt has beside
/// its words, such as a folder or a branch: the lower, the better; `None` for one
/// that is not made for them. They lie where each font may have what it wants, so
/// another one has others there, and only the name tells them apart.
///
/// The usual fonts with those signs come first. Those with "Mono" have them as small
/// as a letter, and the letters of those with "Propo" differ in their widths; both
/// serve just as well where nothing else is there. A font for Powerline has a few of
/// them.
#[must_use]
pub fn rank_for_signs(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase();
    let last = name.rsplit(' ').next().unwrap_or_default();
    if name.contains("nerd font") {
        return Some(match last {
            "mono" => 1,
            "propo" => 2,
            _ => 0,
        });
    }
    match last {
        "nf" => Some(0),
        "nfm" => Some(1),
        "nfp" => Some(2),
        "pl" => Some(3),
        _ => name.contains("powerline").then_some(3),
    }
}

/// The bytes of the table `tag` of an OpenType font.
fn table(font: &[u8], tag: [u8; 4]) -> Option<&[u8]> {
    let count = usize::from(u16_at(font, 4)?);
    (0..count).find_map(|index| {
        let record = font.get(12 + 16 * index..28 + 16 * index)?;
        if record[..4] != tag {
            return None;
        }
        let offset = usize::try_from(u32_at(record, 8)?).ok()?;
        let length = usize::try_from(u32_at(record, 12)?).ok()?;
        font.get(offset..offset.checked_add(length)?)
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn i16_at(bytes: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use super::{
        CASCADIA_CODE, CASCADIA_CODE_LICENSE, CELL, DesignMetrics, Widths, rank_for_signs,
    };
    use crate::frame::FontMetrics;
    use crate::testing::uneven;
    use crate::ui::Style;

    #[test]
    fn the_font_file_is_truetype_with_its_licence() {
        assert_eq!(&CASCADIA_CODE[..4], &[0, 1, 0, 0], "a TrueType file");
        assert!(CASCADIA_CODE_LICENSE.contains("SIL Open Font License, Version 1.1"));
    }

    #[test]
    fn a_font_for_code_has_one_width() {
        // What a system tells of the font, without a width.
        let told = DesignMetrics {
            units_per_em: 2048.0,
            ascent: 1884.0,
            descent: 514.0,
            advance: 0.0,
        };
        // Characters beyond ASCII may be wider, such as Chinese ones.
        let one = |character: char| Some(if character.is_ascii() { 0.55 } else { 1.0 });
        let font = told.with_one_width(one).expect("one width");
        assert!((font.advance - 0.55 * 2048.0).abs() < 1e-3);
        assert_eq!((font.ascent, font.descent), (1884.0, 514.0));
        // The width can be off by a rounding, but no letter, digit or sign may
        // have one of its own or be missing.
        let with = |other: char, width: Option<f32>| {
            told.with_one_width(|character| {
                if character == other {
                    width
                } else {
                    Some(0.55)
                }
            })
        };
        assert!(with('m', Some(0.5505)).is_some());
        for other in [' ', 'i', 'W', '0', '~'] {
            assert_eq!(with(other, Some(0.56)), None, "{other:?}");
            assert_eq!(with(other, None), None, "{other:?}");
        }
        assert_eq!(told.with_one_width(|_| Some(0.0)), None);
    }

    #[test]
    fn the_measures_come_from_the_font_tables() {
        let design = DesignMetrics::read(CASCADIA_CODE).expect("head and hhea");
        assert_eq!(
            design,
            DesignMetrics {
                units_per_em: 2048.0,
                ascent: 1900.0,
                descent: 480.0,
                advance: 1200.0,
            }
        );
        // 13 pixels: the line is 15.6, rounded 16; the font fills 12.06 above
        // and 3.05 below the baseline, so the baseline sits at 12.51, rounded
        // 13.
        let style = Style {
            font_size: 13.0,
            line_height: 1.2,
            ..Style::default()
        };
        let normal = design.of_text(&style, 1.0);
        assert_eq!(
            (normal.size, normal.line_height, normal.ascent),
            (13.0, 16.0, 13.0)
        );
        assert!((normal.cell_width - 7.6172).abs() < 1e-4);
        let large = design.of_text(&style, 1.5);
        assert_eq!(
            (large.size, large.line_height, large.ascent),
            (19.5, 23.0, 18.0)
        );
        assert!((large.cell_width - 11.4258).abs() < 1e-4);
        // The size and the height of a line are those of the settings: 20
        // pixels in a line of 40 leave 16.8 for the leading, half of it above
        // the 18.6 of the font.
        let style = Style {
            font_size: 10.0,
            line_height: 2.0,
            interface_font_size: 15.0,
            ..style
        };
        let spread = design.of_text(&style, 2.0);
        assert_eq!(
            (spread.size, spread.line_height, spread.ascent),
            (20.0, 40.0, 27.0)
        );
        // So has a terminal, whose lines are 1.2 times as high as the font needs:
        // 20 pixels take 23.2, so a line has 28 and 2.4 of them above the 18.6.
        let style = Style {
            terminal_font_size: 10.0,
            font_size: 30.0,
            ..style
        };
        let terminal = design.of_terminal(&style, 2.0);
        assert_eq!(
            (terminal.size, terminal.line_height, terminal.ascent),
            (20.0, 28.0, 21.0)
        );
        assert_eq!(terminal.cell_width, spread.cell_width);
        // The interface has a size of its own in lines of the usual height:
        // capitals of 21 pixels in the middle of a line of 36.
        let interface = design.of_interface(&style, 2.0, None);
        assert_eq!(
            (interface.size, interface.line_height, interface.ascent),
            (30.0, 36.0, 29.0)
        );
        assert!((interface.cell_width - 17.5781).abs() < 1e-4);
        assert_eq!(DesignMetrics::read(&CASCADIA_CODE[..200]), None);
        // A font whose letters have widths of their own is laid out in cells
        // of 0.6 em, whatever its first letter is like.
        let wide = DesignMetrics {
            advance: 5000.0,
            ..design
        };
        let widths = Some(uneven());
        let own = wide.of_interface(&style, 2.0, widths);
        assert!((own.cell_width - 18.0).abs() < 1e-4);
        assert_eq!(
            own,
            FontMetrics {
                widths,
                cell_width: own.cell_width,
                ..interface
            }
        );
    }

    #[test]
    fn only_a_font_that_is_made_for_them_has_the_signs_of_a_prompt() {
        for (name, rank) in [
            ("MesloLGS NF", Some(0)),
            ("JetBrainsMono Nerd Font", Some(0)),
            ("Symbols Nerd Font", Some(0)),
            ("hack nerd font", Some(0)),
            ("JetBrainsMono Nerd Font Mono", Some(1)),
            ("Hack NFM", Some(1)),
            ("Hack Nerd Font Propo", Some(2)),
            ("Hack NFP", Some(2)),
            ("Meslo LG S for Powerline", Some(3)),
            ("Cascadia Code PL", Some(3)),
            ("Cascadia Code", None),
            ("Menlo", None),
            ("Wingdings", None),
            ("Segoe Fluent Icons", None),
            ("NF Sans", None),
            ("", None),
        ] {
            assert_eq!(rank_for_signs(name), rank, "{name}");
        }
    }

    #[test]
    fn letters_can_have_widths_of_their_own() {
        let font = Widths::new(
            |all| {
                let measure = |code: &u32| {
                    let code = u16::try_from(*code).expect("of the first plane");
                    let is_there = code != u16::from(b'x');
                    (u16::from(is_there), f32::from(code) * CELL)
                };
                all.iter().map(measure).collect()
            },
            |all| vec![(1, 2.0 * CELL); all.len()],
        );
        // The first and the last one of every stretch, and what lies between
        // them has one cell, as does what the font lacks.
        for code in [
            0x20_u16, 0x41, 0x52F, 0x1E00, 0x1EFF, 0x2000, 0x23FF, 0x2580, 0x25FF,
        ] {
            let character = char::from_u32(u32::from(code)).expect("a character");
            assert!(
                (font.of(character, false) - f32::from(code)).abs() < 0.01,
                "{code:x}"
            );
        }
        for other in [
            '\n', '\u{530}', '\u{1DFF}', '\u{1F00}', '\u{2400}', '\u{2600}', 'x',
        ] {
            assert_eq!(font.of(other, false), 1.0, "{other:?}");
            let bold = if other == 'x' { 2.0 } else { 1.0 };
            assert_eq!(font.of(other, true), bold, "{other:?}");
        }
        assert_eq!(font.of('A', true), 2.0);
        // A font that says nothing has cells.
        let silent = Widths::new(|_| Vec::new(), |_| Vec::new());
        assert_eq!(
            [false, true].map(|is_bold| silent.of('a', is_bold)),
            [1.0; 2]
        );
    }
}
