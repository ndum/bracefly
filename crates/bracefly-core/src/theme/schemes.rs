//! The colours in which the lines of a terminal show: those of the editor, light or
//! dark like its windows, or those of a well-known scheme that the settings name. Each
//! scheme has the values that its own project gives for terminals;
//! `THIRD-PARTY-NOTICES.md` names these projects.
//!
//! A program chooses its colours without knowing the ground, and some schemes give
//! faint colours to begin with. So what is drawn goes through [`super::readable`] with
//! every one of them.

use super::{Appearance, MIDDLE, Palette, luminance};
use crate::frame::Color;

/// The colours of the lines of a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scheme {
    /// The ground of the lines and of everything below the tabs.
    pub(crate) ground: Color,
    /// What has no colour of its own.
    pub(crate) text: Color,
    /// The cursor.
    pub(crate) cursor: Color,
    /// The ground of what is selected.
    pub(crate) selection: Color,
    /// The sixteen colours that programs know by their numbers, in the order of
    /// [`Palette::terminal`].
    pub(crate) numbered: [Color; 16],
}

impl Palette {
    /// The colours of the terminals where the settings name no scheme.
    pub(crate) const fn scheme(&self) -> Scheme {
        Scheme {
            ground: self.background,
            text: self.text,
            cursor: self.cursor,
            selection: self.selection,
            numbered: self.terminal,
        }
    }
}

impl Scheme {
    /// Whether what the editor draws on light or on dark grounds fits on this one.
    pub(crate) fn appearance(&self) -> Appearance {
        if luminance(self.ground) > MIDDLE {
            Appearance::Light
        } else {
            Appearance::Dark
        }
    }
}

/// The scheme called `name`, and without one of this name the colours of `palette`.
pub(crate) fn scheme_or(name: &str, palette: &Palette) -> Scheme {
    named(name).map_or_else(|| palette.scheme(), |(_, scheme)| *scheme)
}

/// The scheme called `name` in whichever letters, with its name as it is written.
pub(crate) fn named(name: &str) -> Option<&'static (&'static str, Scheme)> {
    let mut schemes = SCHEMES.iter();
    schemes.find(|(own, _)| own.eq_ignore_ascii_case(name))
}

/// The colour `0xRRGGBB`.
const fn hex(value: u32) -> Color {
    let [_, red, green, blue] = value.to_be_bytes();
    Color::rgb(red, green, blue)
}

/// The scheme with this ground, text, cursor and selection, and these numbered
/// colours.
const fn scheme([ground, text, cursor, selection]: [u32; 4], numbered: [u32; 16]) -> Scheme {
    let mut colors = [hex(0); 16];
    let mut at = 0;
    while at < colors.len() {
        colors[at] = hex(numbered[at]);
        at += 1;
    }
    Scheme {
        ground: hex(ground),
        text: hex(text),
        cursor: hex(cursor),
        selection: hex(selection),
        numbered: colors,
    }
}

/// The sixteen colours of Solarized, which are the same on both of its grounds.
#[rustfmt::skip]
const SOLARIZED: [u32; 16] = [
    0x07_3642, 0xDC_322F, 0x85_9900, 0xB5_8900, 0x26_8BD2, 0xD3_3682, 0x2A_A198, 0xEE_E8D5,
    0x00_2B36, 0xCB_4B16, 0x58_6E75, 0x65_7B83, 0x83_9496, 0x6C_71C4, 0x93_A1A1, 0xFD_F6E3,
];

/// The schemes that the settings know, by their names.
#[rustfmt::skip]
pub(crate) static SCHEMES: [(&str, Scheme); 8] = [
    ("Catppuccin Mocha", scheme(
        [0x1E_1E2E, 0xCD_D6F4, 0xF5_E0DC, 0x58_5B70],
        [
            0x45_475A, 0xF3_8BA8, 0xA6_E3A1, 0xF9_E2AF, 0x89_B4FA, 0xF5_C2E7, 0x94_E2D5, 0xA6_ADC8,
            0x58_5B70, 0xF3_7799, 0x89_D88B, 0xEB_D391, 0x74_A8FC, 0xF2_AEDE, 0x6B_D7CA, 0xBA_C2DE,
        ],
    )),
    ("Dracula", scheme(
        [0x28_2A36, 0xF8_F8F2, 0xF8_F8F2, 0x44_475A],
        [
            0x21_222C, 0xFF_5555, 0x50_FA7B, 0xF1_FA8C, 0xBD_93F9, 0xFF_79C6, 0x8B_E9FD, 0xF8_F8F2,
            0x62_72A4, 0xFF_6E6E, 0x69_FF94, 0xFF_FFA5, 0xD6_ACFF, 0xFF_92DF, 0xA4_FFFF, 0xFF_FFFF,
        ],
    )),
    ("Gruvbox Dark", scheme(
        [0x28_2828, 0xEB_DBB2, 0xEB_DBB2, 0x66_5C54],
        [
            0x28_2828, 0xCC_241D, 0x98_971A, 0xD7_9921, 0x45_8588, 0xB1_6286, 0x68_9D6A, 0xA8_9984,
            0x92_8374, 0xFB_4934, 0xB8_BB26, 0xFA_BD2F, 0x83_A598, 0xD3_869B, 0x8E_C07C, 0xEB_DBB2,
        ],
    )),
    ("Nord", scheme(
        [0x2E_3440, 0xD8_DEE9, 0xD8_DEE9, 0x4C_566A],
        [
            0x3B_4252, 0xBF_616A, 0xA3_BE8C, 0xEB_CB8B, 0x81_A1C1, 0xB4_8EAD, 0x88_C0D0, 0xE5_E9F0,
            0x4C_566A, 0xBF_616A, 0xA3_BE8C, 0xEB_CB8B, 0x81_A1C1, 0xB4_8EAD, 0x8F_BCBB, 0xEC_EFF4,
        ],
    )),
    ("One Dark", scheme(
        [0x28_2C34, 0xAB_B2BF, 0xAB_B2BF, 0x3E_4452],
        [
            0x28_2C34, 0xE0_6C75, 0x98_C379, 0xE5_C07B, 0x61_AFEF, 0xC6_78DD, 0x56_B6C2, 0xAB_B2BF,
            0x3E_4452, 0xBE_5046, 0x98_C379, 0xD1_9A66, 0x61_AFEF, 0xC6_78DD, 0x56_B6C2, 0x5C_6370,
        ],
    )),
    ("Solarized Dark", scheme([0x00_2B36, 0x83_9496, 0x83_9496, 0x07_3642], SOLARIZED)),
    ("Solarized Light", scheme([0xFD_F6E3, 0x65_7B83, 0x65_7B83, 0xEE_E8D5], SOLARIZED)),
    ("Tokyo Night", scheme(
        [0x1A_1B26, 0xC0_CAF5, 0xC0_CAF5, 0x28_3457],
        [
            0x15_161E, 0xF7_768E, 0x9E_CE6A, 0xE0_AF68, 0x7A_A2F7, 0xBB_9AF7, 0x7D_CFFF, 0xA9_B1D6,
            0x41_4868, 0xFF_899D, 0x9F_E044, 0xFA_BA4A, 0x8D_B0FF, 0xC7_A9FF, 0xA4_DAFF, 0xC0_CAF5,
        ],
    )),
];

#[cfg(test)]
mod tests {
    use super::{SCHEMES, Scheme, named, scheme_or};
    use crate::frame::Color;
    use crate::theme::{Appearance, DARK, LIGHT, contrast, readable};

    #[test]
    fn a_scheme_is_found_by_its_name_in_any_letters() {
        let (name, dark) = named("solarized DARK").expect("a scheme");
        assert_eq!(*name, "Solarized Dark");
        assert_eq!(dark.ground, Color::rgb(0x00, 0x2B, 0x36));
        assert_eq!(dark.numbered[1], Color::rgb(0xDC, 0x32, 0x2F));
        for name in ["", "Solarized", "solarized dark "] {
            assert!(named(name).is_none(), "{name:?}");
            assert_eq!(scheme_or(name, &LIGHT), LIGHT.scheme());
        }
        assert_eq!(
            scheme_or("nord", &LIGHT).ground,
            Color::rgb(0x2E, 0x34, 0x40)
        );
        // The list shows them as they stand here.
        assert!(SCHEMES.is_sorted_by_key(|(name, _)| *name));
    }

    #[test]
    fn a_scheme_goes_with_the_windows_of_its_ground() {
        for (name, scheme) in &SCHEMES {
            let is_light = scheme.appearance() == Appearance::Light;
            assert_eq!(is_light, *name == "Solarized Light", "{name}");
        }
        for own in [Appearance::Dark, Appearance::Light] {
            assert_eq!(own.palette().scheme().appearance(), own);
        }
    }

    /// Everything that a terminal draws of itself can be read or seen in every scheme.
    #[test]
    fn the_text_of_every_scheme_can_be_read() {
        let own = [("dark", DARK.scheme()), ("light", LIGHT.scheme())];
        for (name, scheme) in own.iter().chain(&SCHEMES) {
            let Scheme {
                ground,
                text,
                cursor,
                selection,
                numbered,
            } = *scheme;
            for back in [ground, selection] {
                for front in numbered.iter().chain([&text]) {
                    let ratio = contrast(readable(*front, back), back);
                    assert!(ratio >= 4.5, "{name}: {front:?} on {back:?} {ratio:.2}");
                }
            }
            // The text itself keeps its colour, or nearly so.
            assert!(contrast(text, ground) > 4.1, "{name}");
            assert!(contrast(cursor, ground) >= 3.0, "{name}");
            let dim = scheme.appearance().palette().dim;
            assert!(contrast(dim, ground) >= 3.0, "{name}");
        }
    }
}
