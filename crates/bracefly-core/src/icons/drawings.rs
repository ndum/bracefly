//! What each icon looks like: its parts, from the lowest one on, with the paths
//! that [`super::paths`] reads. The drawing of a language stands in its
//! definition and takes the colours and the shapes from here.

use super::{Icon, Paint, Part, Shape, Tint};
use crate::frame::Color;

/// The thickness of the lines of a button and of the picture of a file.
const BUTTON: Paint = Paint::Line(1.35);
pub(crate) const PICTURE: Paint = Paint::Line(1.25);
/// That of the lines on the buttons of a window.
const FINE: Paint = Paint::Line(1.0);

/// A drawing before it is taken apart.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Drawing {
    /// Parts of one colour each.
    Parts(&'static [(Tint, &'static [(Paint, &'static str)])]),
    /// The letters of a language in its two colours, for light and for dark
    /// windows, on a ground that has a little of them.
    Badge(&'static str, [u32; 2]),
}

use Drawing::{Badge, Parts};

/// An opaque colour from its three bytes.
const fn rgb(bytes: u32) -> Color {
    let [_, red, green, blue] = bytes.to_be_bytes();
    Color::rgb(red, green, blue)
}

/// Two colours, for light and for dark windows.
const fn own(light: u32, dark: u32) -> Tint {
    Tint::Own(rgb(light), rgb(dark))
}

pub(crate) const GREY: Tint = own(0x6B_75_90, 0x9A_A4_BB);
pub(crate) const BLUE: Tint = own(0x2B_6C_B8, 0x7A_B4_F5);
pub(crate) const GREEN: Tint = own(0x2B_80_55, 0x74_C6_9A);
pub(crate) const ORANGE: Tint = own(0xC2_4C_1A, 0xF5_9A_70);
pub(crate) const RED: Tint = own(0xBE_38_38, 0xF0_93_8A);
pub(crate) const PINK: Tint = own(0xB8_3A_78, 0xF0_8F_BB);
pub(crate) const VIOLET: Tint = own(0x86_50_C0, 0xC9_A2_F0);
pub(crate) const GOLD: Tint = own(0x96_69_00, 0xE0_B5_4A);
const BROWN: Tint = own(0x86_66_38, 0xD6_B9_8A);
pub(crate) const TEAL: Tint = own(0x2E_78_94, 0x7C_C4_E0);

/// The colours of a folder, behind and in front.
const FOLDER: Tint = own(0x6F_9B_F0, 0x5F_8A_DC);
const FRONT: Tint = own(0xA9_C4_FA, 0x8F_B2_F5);

/// The edge of a sheet of paper with a folded corner.
const SHEET: &str = "M3.4 3.2C3.4 2.3 4.1 1.6 5 1.6H9.3L12.6 4.9V12.8C12.6 13.7 11.9 14.4 11 14.4\
                     H5C4.1 14.4 3.4 13.7 3.4 12.8ZM9.2 1.8V5H12.4";
/// The edge of a window.
const WINDOW: &str = "B1.6 2.6 12.8 10.8 2.2";
/// A wheel with eight teeth.
const WHEEL: &str = "M6.9 3.43L7.12 1.76H8.88L9.1 3.43L10.46 3.99L11.79 2.97L13.03 4.21L12.01 5.54\
                     L12.57 6.9L14.24 7.12V8.88L12.57 9.1L12.01 10.46L13.03 11.79L11.79 13.03\
                     L10.46 12.01L9.1 12.57L8.88 14.24H7.12L6.9 12.57L5.54 12.01L4.21 13.03\
                     L2.97 11.79L3.99 10.46L3.43 9.1L1.76 8.88V7.12L3.43 6.9L3.99 5.54L2.97 4.21\
                     L4.21 2.97L5.54 3.99Z";
/// Two branches of a history.
const BRANCH: &str = "O4.6 3.7 1.8O4.6 12.3 1.8O11.4 5.5 1.8M4.6 5.5V10.5M11.4 7.3C11.4 10 7.2 9.5 \
                      5.5 10.8";
/// Lines with a knob each, for what can be set.
pub(crate) const KNOBS: &str = "O9.4 4.4 1.5O6 8 1.5O10.4 11.6 1.5M2.4 4.4H7.7M11.1 4.4H13.6M2.4 8H4.3M7.7 8H\
                     13.6M2.4 11.6H8.7M12.1 11.6H13.6";
/// A window with a prompt in it.
pub(crate) const PROMPT: &[(Paint, &str)] = &[
    (PICTURE, WINDOW),
    (PICTURE, "M4.4 6L6.4 8L4.4 10M8.4 10.2H11.6"),
];
/// The sign that begins a colour or a name in CSS.
pub(crate) const HASH: &str = "M6.6 2.8L5.2 13.2M10.8 2.8L9.4 13.2M3 6H13.4M2.6 10H13";

/// A sheet of paper with lines on it.
pub(crate) const TEXT: &[(Tint, &[(Paint, &str)])] = &[(
    GREY,
    &[(PICTURE, SHEET), (PICTURE, "M5.8 7.8H10.2M5.8 10.6H10.2")],
)];

/// The drawing of `icon`.
#[expect(clippy::too_many_lines, reason = "a table with a row for each of them")]
fn drawing(icon: Icon) -> Drawing {
    match icon {
        Icon::Files => Parts(&[(
            Tint::Given,
            &[(
                BUTTON,
                "M1.8 4.4C1.8 3.5 2.5 2.8 3.4 2.8H6.1L7.7 4.6H12.6C13.5 4.6 14.2 5.3 14.2 6.2V11.6\
                 C14.2 12.5 13.5 13.2 12.6 13.2H3.4C2.5 13.2 1.8 12.5 1.8 11.6Z",
            )],
        )]),
        Icon::Find => Parts(&[(Tint::Given, &[(BUTTON, "O7.1 7.1 4.5M10.5 10.5L13.8 13.8")])]),
        Icon::Settings => Parts(&[(Tint::Given, &[(BUTTON, WHEEL), (BUTTON, "O8 8 2")])]),
        Icon::History => Parts(&[(
            Tint::Given,
            &[(BUTTON, "O8 8 5.9"), (BUTTON, "M8 4.6V8.2L10.4 9.7")],
        )]),
        Icon::Look => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O8 8 5.9"),
                (
                    Paint::Area,
                    "M8 2.1C11.3 2.1 13.9 4.7 13.9 8C13.9 11.3 11.3 13.9 8 13.9Z",
                ),
            ],
        )]),
        Icon::Letter => Parts(&[(
            Tint::Given,
            &[(BUTTON, "M3.1 4.7V3.1H12.9V4.7M8 3.1V12.9M6.2 12.9H9.8")],
        )]),
        Icon::Keyboard => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "B1.7 4 12.6 8 1.8"),
                (
                    Paint::Area,
                    "O4.1 6.6 .75O6.7 6.6 .75O9.3 6.6 .75O11.9 6.6 .75",
                ),
                (BUTTON, "M5.3 9.5H10.7"),
            ],
        )]),
        Icon::Save => Parts(&[(
            Tint::Given,
            &[
                (
                    BUTTON,
                    "M2.7 4C2.7 3.3 3.3 2.7 4 2.7H10.5L13.3 5.5V12C13.3 12.7 12.7 13.3 12 13.3H4\
                     C3.3 13.3 2.7 12.7 2.7 12Z",
                ),
                (BUTTON, "M5.3 2.9V5.8H9.8V2.9M4.9 13.1V9.3H11.1V13.1"),
            ],
        )]),
        Icon::Languages => Parts(&[(
            Tint::Given,
            &[(BUTTON, "M5.2 4.4L1.8 8L5.2 11.6M10.8 4.4L14.2 8L10.8 11.6")],
        )]),
        Icon::Shortcut => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "B1.8 1.8 12.4 12.4 2.7"),
                (BUTTON, "M5.8 10.8V5.2M5.8 8.6L9.8 5.2M7.4 7.4L10.1 10.8"),
            ],
        )]),
        Icon::About => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O8 8 5.9"),
                (BUTTON, "M8 7.5V11"),
                (Paint::Area, "O8 5.2 .85"),
            ],
        )]),
        Icon::Shield => Parts(&[(
            Tint::Given,
            &[
                (
                    BUTTON,
                    "M8 1.7L13.3 3.7V7.6C13.3 10.9 11.1 13.2 8 14.4C4.9 13.2 2.7 10.9 2.7 7.6V3.7Z",
                ),
                (BUTTON, "M5.6 8L7.4 9.8L10.5 6.2"),
            ],
        )]),
        Icon::Lines => Parts(&[(
            Tint::Given,
            &[(BUTTON, "M2.7 4H13.3M2.7 8H13.3M2.7 12H8.9")],
        )]),
        Icon::Halves => Parts(&[(
            Tint::Given,
            &[(BUTTON, "B1.8 2.7 12.4 10.6 1.8"), (BUTTON, "M8 2.7V13.3")],
        )]),
        Icon::Preview => Parts(&[(
            Tint::Given,
            &[
                (
                    BUTTON,
                    "M1.4 8C3 5.1 5.4 3.6 8 3.6C10.6 3.6 13 5.1 14.6 8C13 10.9 10.6 12.4 8 12.4\
                     C5.4 12.4 3 10.9 1.4 8Z",
                ),
                (BUTTON, "O8 8 2"),
            ],
        )]),
        Icon::Done => Parts(&[(
            Tint::Given,
            &[(Paint::Line(1.8), "M3.9 8.3L6.8 11.2L12.1 5.4")],
        )]),
        Icon::Passed => Parts(&[(
            Tint::Given,
            &[(BUTTON, "O8 8 5.9"), (BUTTON, "M5.4 8.2L7.2 10L10.7 6.1")],
        )]),
        Icon::Failed => Parts(&[(
            Tint::Given,
            &[(BUTTON, "O8 8 5.9"), (BUTTON, "M6 6L10 10M10 6L6 10")],
        )]),
        Icon::Pending => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O8 8 5.9"),
                (Paint::Area, "O5.4 8 .85O8 8 .85O10.6 8 .85"),
            ],
        )]),
        Icon::Warning => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "M8 2.2L14.4 13.4H1.6Z"),
                (BUTTON, "M8 6.3V9.4"),
                (Paint::Area, "O8 11.4 .85"),
            ],
        )]),
        Icon::Globe => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O8 8 5.9M2.1 8H13.9"),
                (
                    BUTTON,
                    "M8 2.1C10 3.8 10.8 5.7 10.8 8C10.8 10.3 10 12.2 8 13.9C6 12.2 5.2 10.3 5.2 8\
                     C5.2 5.7 6 3.8 8 2.1",
                ),
            ],
        )]),
        Icon::Private => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "B3.4 7 9.2 6.6 1.5"),
                (
                    BUTTON,
                    "M5.4 7V5.2C5.4 3.6 6.5 2.5 8 2.5C9.5 2.5 10.6 3.6 10.6 5.2V7",
                ),
            ],
        )]),
        Icon::Server => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "B2.2 2.7 11.6 4.6 1.3B2.2 8.7 11.6 4.6 1.3"),
                (Paint::Area, "O5 5 .85O5 11 .85"),
            ],
        )]),
        Icon::People => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O5.9 5.4 2.3"),
                (
                    BUTTON,
                    "M1.9 13C1.9 10.8 3.6 9.6 5.9 9.6C8.2 9.6 9.9 10.8 9.9 13M10.3 3.3C11.5 3.5 12.3 4.4 \
                     12.3 5.5C12.3 6.6 11.6 7.4 10.6 7.7M11.6 9.8C13.2 10.2 14.1 11.3 14.1 13",
                ),
            ],
        )]),
        Icon::Request => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "O4.4 3.7 1.8O4.4 12.3 1.8O11.6 12.3 1.8"),
                (
                    BUTTON,
                    "M4.4 5.5V10.5M11.6 10.5V6.6C11.6 5 10.8 4 9.2 4H7.6M9.5 2.1L7.6 4L9.5 5.9",
                ),
            ],
        )]),
        Icon::Fetch => Parts(&[(
            Tint::Given,
            &[(
                BUTTON,
                "M13.4 8C13.4 10.98 10.98 13.4 8 13.4C5.02 13.4 2.6 10.98 2.6 8C2.6 5.02 5.02 2.6 8 2.6\
                 C10 2.6 11.7 3.6 12.7 5.3M12.9 2.5V5.4H10",
            )],
        )]),
        Icon::Pull => Parts(&[(Tint::Given, &[(BUTTON, "M8 2.9V13M3.9 8.9L8 13L12.1 8.9")])]),
        Icon::Push => Parts(&[(Tint::Given, &[(BUTTON, "M8 13.1V3M3.9 7.1L8 3L12.1 7.1")])]),
        Icon::Close => Parts(&[(
            Tint::Given,
            &[(BUTTON, "M4.4 4.4L11.6 11.6M11.6 4.4L4.4 11.6")],
        )]),
        Icon::Unsaved => Parts(&[(Tint::Given, &[(Paint::Area, "O8 8 3")])]),
        Icon::Opened => Parts(&[(Tint::Given, &[(BUTTON, "M4.2 6.2L8 10L11.8 6.2")])]),
        Icon::Closed => Parts(&[(Tint::Given, &[(BUTTON, "M6.2 4.2L10 8L6.2 11.8")])]),
        Icon::Minimize => Parts(&[(Tint::Given, &[(FINE, "M3 8H13")])]),
        Icon::Maximize => Parts(&[(Tint::Given, &[(FINE, "B3.2 3.2 9.6 9.6 1.4")])]),
        Icon::Restore => Parts(&[(
            Tint::Given,
            &[
                (FINE, "B3 5.2 7.8 7.8 1.2"),
                (
                    FINE,
                    "M5.4 5V4.6C5.4 3.7 6 3 7 3H11.2C12.3 3 13 3.7 13 4.8V9C13 10 12.3 10.6 11.4 \
                     10.6H11",
                ),
            ],
        )]),
        Icon::CloseWindow => Parts(&[(
            Tint::Given,
            &[(FINE, "M3.2 3.2L12.8 12.8M12.8 3.2L3.2 12.8")],
        )]),
        Icon::Folder => Parts(&[
            (
                FOLDER,
                &[(
                    Paint::Area,
                    "M1.5 4C1.5 3.2 2.2 2.5 3 2.5H6.1C6.5 2.5 6.9 2.7 7.2 3L8.3 4.2H13C13.8 4.2 \
                     14.5 4.9 14.5 5.7V12C14.5 12.8 13.8 13.5 13 13.5H3C2.2 13.5 1.5 12.8 1.5 12Z",
                )],
            ),
            (
                FRONT,
                &[(
                    Paint::Area,
                    "M1.5 6.8H14.5V12C14.5 12.8 13.8 13.5 13 13.5H3C2.2 13.5 1.5 12.8 1.5 12Z",
                )],
            ),
        ]),
        Icon::File => Parts(&[(GREY, &[(PICTURE, SHEET)])]),
        Icon::Text => Parts(TEXT),
        Icon::Document => Parts(&[(RED, &[(PICTURE, SHEET), (Paint::Area, "B5.4 7.6 5.2 4 .8")])]),
        Icon::Lock => Parts(&[(
            GREY,
            &[
                (PICTURE, "B3.2 7 9.6 6.8 1.6"),
                (
                    PICTURE,
                    "M5.3 7V5.2C5.3 3.6 6.5 2.4 8 2.4C9.5 2.4 10.7 3.6 10.7 5.2V7",
                ),
                (Paint::Line(1.5), "M8 9.7V11"),
            ],
        )]),
        Icon::Git => Parts(&[(ORANGE, &[(PICTURE, BRANCH)])]),
        Icon::Branch => Parts(&[(Tint::Given, &[(BUTTON, BRANCH)])]),
        Icon::Picture => Parts(&[(
            VIOLET,
            &[
                (PICTURE, WINDOW),
                (Paint::Area, "O5.4 6.2 1.2"),
                (PICTURE, "M2.4 12L6 8.6L8.3 10.6L10.7 7.9L13.6 11"),
            ],
        )]),
        Icon::Archive => Parts(&[(
            BROWN,
            &[
                (PICTURE, "B1.8 2.6 12.4 3.4 1"),
                (
                    PICTURE,
                    "M2.8 6.2V11.8C2.8 12.7 3.5 13.4 4.4 13.4H11.6C12.5 13.4 13.2 12.7 13.2 \
                     11.8V6.2M6.4 8.8H9.6",
                ),
            ],
        )]),
        Icon::Font => Parts(&[(GREY, &[(PICTURE, "M2.8 13L7.2 3H8.8L13.2 13M4.6 9.6H11.4")])]),
        Icon::Media => Parts(&[(
            PINK,
            &[
                (PICTURE, WINDOW),
                (Paint::Area, "M6.6 5.6L10.6 8L6.6 10.4Z"),
            ],
        )]),
        Icon::Key => Parts(&[(GOLD, &[(PICTURE, "O5 8 2.8M7.8 8H14V10.4M11.2 8V9.9")])]),
        Icon::Table => Parts(&[(
            GREEN,
            &[
                (PICTURE, WINDOW),
                (PICTURE, "M1.8 6.2H14.2M1.8 9.8H14.2M6 6.2V13.2"),
            ],
        )]),
        Icon::Program => Parts(&[(GREY, &[(PICTURE, WHEEL), (PICTURE, "O8 8 1.9")])]),
        Icon::Terminal => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, WINDOW),
                (BUTTON, "M4.7 5.9L7.1 8L4.7 10.1M8.6 10.3H11.3"),
            ],
        )]),
        Icon::Run => Parts(&[(Tint::Given, &[(Paint::Area, "M4.8 3L12.6 8L4.8 13Z")])]),
        Icon::Bug => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "B4.9 4.2 6.2 8.9 3.1"),
                (
                    BUTTON,
                    "M8 7.1V12.9M5.9 4.7L4.6 3M10.1 4.7L11.4 3M4.9 8.6H2.2M11.1 8.6H13.8M5.1 10.9\
                     L3.1 12.4M10.9 10.9L12.9 12.4M5 6.5L3.1 5.3M11 6.5L12.9 5.3",
                ),
            ],
        )]),
        Icon::Resume => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "M3.1 3.1V12.9"),
                (Paint::Area, "M6.2 3.2L13.6 8L6.2 12.8Z"),
            ],
        )]),
        Icon::StepOver => Parts(&[(
            Tint::Given,
            &[
                (
                    BUTTON,
                    "M2.7 8.4C3.1 6.2 4.9 4.4 7.2 4.1C9.5 3.8 11.7 4.9 12.7 7M13.2 3.7V7.3H9.6",
                ),
                (Paint::Area, "O8 12 1.3"),
            ],
        )]),
        Icon::StepInto => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "M8 2.2V9.3M5.1 6.7L8 9.6L10.9 6.7"),
                (Paint::Area, "O8 12.8 1.3"),
            ],
        )]),
        Icon::StepOut => Parts(&[(
            Tint::Given,
            &[
                (BUTTON, "M8 9.8V2.7M5.1 5.3L8 2.4L10.9 5.3"),
                (Paint::Area, "O8 12.8 1.3"),
            ],
        )]),
        Icon::Stop => Parts(&[(Tint::Given, &[(Paint::Area, "B4 4 8 8 1.3")])]),
        Icon::Here => Parts(&[(Tint::Given, &[(Paint::Area, "M4 2.9L12 8L4 13.1Z")])]),
        Icon::Add => Parts(&[(Tint::Given, &[(BUTTON, "M8 3.6V12.4M3.6 8H12.4")])]),
        Icon::More => Parts(&[(Tint::Given, &[(BUTTON, "M4.8 6.6L8 9.8L11.2 6.6")])]),
        Icon::Hide => Parts(&[(Tint::Given, &[(BUTTON, "M3.8 8H12.2")])]),
        // The colours are those that the names have in a text, as far as they have one.
        Icon::Function => Badge("F", [0x6B_3F_A8, 0xCD_B0_F7]),
        Icon::Type => Badge("T", [0x0B_6A_78, 0x7C_D0_D6]),
        Icon::Field => Badge("P", [0x8B_2F_74, 0xE8_A6_D6]),
        Icon::Constant => Badge("C", [0x96_46_0A, 0xEC_B9_84]),
        Icon::Variable => Badge("V", [0x5C_66_80, 0x9A_A4_BB]),
        Icon::Module => Badge("M", [0x2B_80_55, 0x74_C6_9A]),
        // They are drawn by themselves.
        Icon::Logo | Icon::Cell(_) => Parts(&[]),
        Icon::Code(language) => language.definition().icon,
    }
}

/// The letters of the badges, each in a box that is six units high, with its
/// width in the same units.
const LETTERS: &[(char, f32, &str)] = &[
    ('A', 4.2, "M0 6L2.1 0L4.2 6M.7 4.1H3.5"),
    (
        'B',
        3.8,
        "M0 0V6H2.2C3.2 6 3.8 5.4 3.8 4.4C3.8 3.4 3.2 2.9 2.2 2.9H0M0 0H2C3 0 3.5 .5 3.5 1.4C3.5 \
         2.4 3 2.9 2 2.9",
    ),
    (
        'C',
        4.0,
        "M4 1C3.6 .4 3 0 2.2 0C.9 0 0 1.2 0 3C0 4.8 .9 6 2.2 6C3 6 3.6 5.6 4 5",
    ),
    ('D', 4.0, "M0 0V6H1.7C3.2 6 4 4.9 4 3C4 1.1 3.2 0 1.7 0Z"),
    ('E', 3.4, "M3.4 0H0V6H3.4M0 2.9H2.9"),
    ('F', 3.4, "M0 6V0H3.4M0 2.9H2.8"),
    (
        'G',
        4.2,
        "M4 1C3.6 .4 3 0 2.2 0C.9 0 0 1.2 0 3C0 4.8 .9 6 2.2 6C3.5 6 4.2 5.2 4.2 4V3.2H2.6",
    ),
    ('H', 4.0, "M0 0V6M4 0V6M0 2.9H4"),
    ('I', 0.1, "M0 0V6"),
    ('J', 3.0, "M3 0V4.2C3 5.4 2.4 6 1.4 6C.7 6 .2 5.7 0 5.1"),
    ('K', 3.8, "M0 0V6M3.6 0L0 3.7M1.4 2.4L3.8 6"),
    ('L', 3.2, "M0 0V6H3.2"),
    ('M', 4.6, "M0 6V0L2.3 3.6L4.6 0V6"),
    ('N', 4.2, "M0 6V0L4.2 6V0"),
    (
        'O',
        4.4,
        "M2.2 0C.9 0 0 1.2 0 3C0 4.8 .9 6 2.2 6C3.5 6 4.4 4.8 4.4 3C4.4 1.2 3.5 0 2.2 0Z",
    ),
    (
        'P',
        3.8,
        "M0 6V0H2.1C3.2 0 3.8 .7 3.8 1.7C3.8 2.8 3.2 3.4 2.1 3.4H0",
    ),
    (
        'Q',
        4.4,
        "M2.2 0C.9 0 0 1.2 0 3C0 4.8 .9 6 2.2 6C3.5 6 4.4 4.8 4.4 3C4.4 1.2 3.5 0 2.2 0ZM2.8 4.4L4.4 \
         6.2",
    ),
    (
        'R',
        3.9,
        "M0 6V0H2.1C3.2 0 3.8 .7 3.8 1.7C3.8 2.7 3.2 3.3 2.1 3.3H0M2 3.3L3.9 6",
    ),
    (
        'S',
        3.7,
        "M3.5 .9C3.2 .3 2.6 0 1.9 0C.9 0 .2 .6 .2 1.5C.2 3.6 3.7 2.4 3.7 4.5C3.7 5.4 2.9 6 1.9 6\
         C1 6 .3 5.7 0 5",
    ),
    ('T', 4.0, "M0 0H4M2 0V6"),
    ('U', 4.0, "M0 0V3.9C0 5.2 .8 6 2 6C3.2 6 4 5.2 4 3.9V0"),
    ('V', 4.2, "M0 0L2.1 6L4.2 0"),
    ('W', 5.4, "M0 0L1.4 6L2.7 1.4L4 6L5.4 0"),
    ('X', 4.0, "M0 0L4 6M4 0L0 6"),
    ('Y', 4.2, "M0 0L2.1 3.2L4.2 0M2.1 3.2V6"),
    ('Z', 3.8, "M0 0H3.8L0 6H3.8"),
    ('+', 3.2, "M0 3H3.2M1.6 1.4V4.6"),
    ('#', 4.0, "M1.3 .5L.8 5.5M3.3 .5L2.8 5.5M.1 2.1H4M0 3.9H3.9"),
];

/// The badge with `letters`: the ground, and the letters in the middle of it.
fn badge(letters: &str, [light, dark]: [u32; 2]) -> Vec<Part> {
    let (size, line) = if letters.len() > 1 {
        (0.95, 1.3)
    } else {
        (1.2, 1.5)
    };
    let known = |letter: char| LETTERS.iter().find(|(known, ..)| *known == letter);
    let gap = 1.9;
    let shown: Vec<_> = letters.chars().filter_map(known).collect();
    let widths = shown.iter().map(|(_, width, _)| width * size + gap);
    let mut left = 8.0 - (widths.sum::<f32>() - gap) / 2.0;
    let mut shapes = Vec::new();
    for (_, width, path) in shown {
        shapes.push(Shape {
            paint: Paint::Line(line),
            path: (*path).to_owned(),
            place: [left, 8.0 - 3.0 * size, size],
        });
        left += width * size + gap;
    }
    let ground = Shape {
        paint: Paint::Area,
        path: "B1 1 14 14 3.4".to_owned(),
        place: WHOLE,
    };
    vec![
        Part {
            tint: Tint::Own(rgb(light).with_alpha(0x26), rgb(dark).with_alpha(0x33)),
            shapes: vec![ground],
        },
        Part {
            tint: own(light, dark),
            shapes,
        },
    ]
}

/// Where a shape stands that is drawn as it is written.
const WHOLE: [f32; 3] = [0.0, 0.0, 1.0];

/// The parts of `icon`.
pub(super) fn parts(icon: Icon) -> Vec<Part> {
    let parts = match drawing(icon) {
        Badge(letters, colors) => return badge(letters, colors),
        Parts(parts) => parts,
    };
    let shape = |&(paint, path): &(Paint, &str)| Shape {
        paint,
        path: path.to_owned(),
        place: WHOLE,
    };
    let part = |&(tint, shapes): &(Tint, &[(Paint, &str)])| Part {
        tint,
        shapes: shapes.iter().map(shape).collect(),
    };
    parts.iter().map(part).collect()
}
