//! The two colour schemes of the editor: one light and one dark palette that follow
//! the system. Code is coloured in nine kinds. Every text, that of the code and that
//! of the interface, reaches 4.5:1 on each ground that it stands on, also on the
//! selection and the highlights, and every mark without text 3:1 (WCAG 2.2, 1.4.3 and
//! 1.4.11). The tests below check each of these pairs. The terminals can have colours
//! of their own, which are in [`schemes`].

pub(crate) mod schemes;

use std::sync::LazyLock;

use crate::frame::Color;

/// Whether the system shows light or dark windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    /// Light windows.
    Light,
    /// Dark windows.
    #[default]
    Dark,
}

impl Appearance {
    /// The palette of this appearance.
    #[must_use]
    pub const fn palette(self) -> &'static Palette {
        match self {
            Self::Light => &LIGHT,
            Self::Dark => &DARK,
        }
    }
}

/// The kinds of tokens that the lexers tell apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// Everything the other kinds leave: names, operators, punctuation.
    #[default]
    Text,
    /// Comments.
    Comment,
    /// Keywords, also true, false and null, escapes, the tags of HTML and
    /// JSX, headings and markers in Markdown, table headers in TOML and
    /// at-rules in CSS.
    Keyword,
    /// Strings, also attribute values and code in Markdown.
    String,
    /// Numbers, also the units and colours of CSS.
    Number,
    /// Keys in JSON, YAML, TOML and objects, fields, constants in capitals,
    /// CSS properties, HTML and JSX attributes, shell variables.
    Property,
    /// Names at their definition, Rust macros, link texts in Markdown.
    Function,
    /// Rust attributes, decorators, YAML anchors and tags, CSS selectors.
    Metadata,
    /// Types: those of the language, and names that stand for one.
    Type,
    /// Functions, methods and commands where they are called.
    Call,
}

/// The colours of one scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The background of the text, the file tree and the other islands.
    pub background: Color,
    /// The background of the lines that hold a cursor.
    pub current_line: Color,
    /// Plain text.
    pub text: Color,
    /// The cursor.
    pub cursor: Color,
    /// The background of a selection.
    pub selection: Color,
    /// Line numbers.
    pub line_number: Color,
    /// The numbers of the lines that hold a cursor.
    pub current_line_number: Color,
    /// The background of a matched bracket, and of the scope of the search's
    /// option In Selection.
    pub bracket_match: Color,
    /// The background of the matches of the search in the file, IntelliJ's
    /// colour.
    pub search_match: Color,
    /// The marks of spaces and tabs inside a selection.
    pub whitespace: Color,
    /// Those elsewhere, where all of them show.
    pub blank: Color,
    /// Comments.
    pub comment: Color,
    /// Keywords.
    pub keyword: Color,
    /// Strings.
    pub string: Color,
    /// Numbers.
    pub number: Color,
    /// Properties.
    pub property: Color,
    /// Functions.
    pub function: Color,
    /// Metadata.
    pub metadata: Color,
    /// Types.
    pub types: Color,
    /// The ground of the window between the islands, on which the title bar,
    /// the rail and the status bar stand.
    pub frame: Color,
    /// What lies under the pointer there.
    pub frame_hover: Color,
    /// The button of the rail whose part of the window shows.
    pub rail_on: Color,
    /// The icon of that button.
    pub rail_mark: Color,
    /// The background of the boxes over the window.
    pub panel: Color,
    /// The lines around such boxes and between parts of one island.
    pub border: Color,
    /// The background of a card on a page, such as those of the settings.
    pub card: Color,
    /// The line around a card and between its rows.
    pub card_line: Color,
    /// The background of a field.
    pub field: Color,
    /// The line around a field without the focus.
    pub field_line: Color,
    /// The background of a button.
    pub button: Color,
    /// That of the active tab.
    pub tab: Color,
    /// What lies under the pointer in an island.
    pub hover: Color,
    /// The line around a field with the focus, and the ground of what is
    /// chosen among several.
    pub accent: Color,
    /// A text on that ground.
    pub on_accent: Color,
    /// Names on the panels: the active tab, the rows of the tree and of the
    /// boxes.
    pub name: Color,
    /// The names of the other tabs.
    pub secondary: Color,
    /// Texts of lesser weight: folders, shortcuts, ignored names, crosses and
    /// the triangles of the tree.
    pub dim: Color,
    /// The characters that matched a query.
    pub matched: Color,
    /// The chosen row of a box or of the tree with the focus.
    pub chosen: Color,
    /// The chosen row of the tree without the focus.
    pub chosen_unfocused: Color,
    /// The row of the tree that holds the active tab's file.
    pub open_file: Color,
    /// The thumb of a scroll bar, which lets through what lies below it.
    pub thumb: Color,
    /// The thumb under the pointer, or while it is held.
    pub thumb_held: Color,
    /// The shadow of a box over the window.
    pub shadow: Color,
    /// What lies over the window behind a dialog.
    pub veil: Color,
    /// The background of a bar about a file's saving.
    pub notice: Color,
    /// The text of such a bar.
    pub notice_text: Color,
    /// The buttons of such a bar.
    pub notice_button: Color,
    /// A failed save and an invalid name.
    pub failed: Color,
    /// A file changed outside the editor while it held changes.
    pub changed: Color,
    /// A file that the last commit has otherwise, and the bar beside a line that
    /// does.
    pub modified: Color,
    /// A file and a line that it does not have.
    pub added: Color,
    /// A breakpoint, and the button that ends a program.
    pub point: Color,
    /// The buttons that start a program or have it go on.
    pub start: Color,
    /// The ground of a value that the last step changed.
    pub fresh: Color,
    /// The ground of a line that went, where two states of a text stand beside
    /// each other.
    pub gone: Color,
    /// That of the words in it that differ.
    pub gone_word: Color,
    /// The ground of a line that came.
    pub came: Color,
    /// That of the words in it that differ.
    pub came_word: Color,
    /// The ground of a row for which one of the texts has no line.
    pub no_line: Color,
    /// The sixteen colours that programs in a terminal know by their numbers:
    /// black, red, green, yellow, blue, magenta, cyan and white, and the same
    /// once more brighter.
    pub terminal: [Color; 16],
}

impl Palette {
    /// The colour of tokens of `kind`.
    #[must_use]
    pub const fn token(&self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Text => self.text,
            TokenKind::Comment => self.comment,
            TokenKind::Keyword => self.keyword,
            TokenKind::String => self.string,
            TokenKind::Number => self.number,
            TokenKind::Property => self.property,
            // One sees at the call which definition belongs to it.
            TokenKind::Function | TokenKind::Call => self.function,
            TokenKind::Metadata => self.metadata,
            TokenKind::Type => self.types,
        }
    }
}

/// The dark scheme: islands on a ground of ink.
pub const DARK: Palette = Palette {
    background: Color::rgb(0x24, 0x26, 0x2D),
    current_line: Color::rgb(0x2B, 0x2E, 0x36),
    text: Color::rgb(0xDF, 0xE2, 0xEA),
    cursor: Color::rgb(0x9D, 0xB8, 0xFF),
    selection: Color::rgb(0x2E, 0x3D, 0x6C),
    line_number: Color::rgb(0x8B, 0x92, 0xA5),
    current_line_number: Color::rgb(0xC3, 0xC8, 0xD6),
    bracket_match: Color::rgb(0x3B, 0x40, 0x4B),
    search_match: Color::rgb(0x4E, 0x3F, 0x19),
    whitespace: Color::rgb(0x91, 0x98, 0xAB),
    blank: Color::rgb(0x6F, 0x76, 0x88),
    comment: Color::rgb(0xA6, 0xAD, 0xBF),
    keyword: Color::rgb(0x9B, 0xB8, 0xFF),
    string: Color::rgb(0x93, 0xD3, 0x9F),
    number: Color::rgb(0xEC, 0xB9, 0x84),
    property: Color::rgb(0xE8, 0xA6, 0xD6),
    function: Color::rgb(0xCD, 0xB0, 0xF7),
    metadata: Color::rgb(0xDC, 0xC7, 0x7F),
    types: Color::rgb(0x7C, 0xD0, 0xD6),
    frame: Color::rgb(0x1B, 0x1D, 0x23),
    frame_hover: Color::rgb(0x2B, 0x2E, 0x37),
    rail_on: Color::rgb(0x2B, 0x3A, 0x66),
    rail_mark: Color::rgb(0xA9, 0xC1, 0xFF),
    panel: Color::rgb(0x29, 0x2C, 0x34),
    border: Color::rgb(0x3F, 0x43, 0x50),
    card: Color::rgb(0x29, 0x2C, 0x34),
    card_line: Color::rgb(0x36, 0x3A, 0x45),
    field: Color::rgb(0x1F, 0x21, 0x27),
    field_line: Color::rgb(0x4A, 0x4F, 0x5D),
    button: Color::rgb(0x3A, 0x3E, 0x4A),
    tab: Color::rgb(0x34, 0x38, 0x42),
    hover: Color::rgb(0x2D, 0x30, 0x38),
    accent: Color::rgb(0x40, 0x6D, 0xE6),
    on_accent: Color::rgb(0xFF, 0xFF, 0xFF),
    name: Color::rgb(0xDF, 0xE2, 0xEA),
    secondary: Color::rgb(0xB1, 0xB7, 0xC6),
    dim: Color::rgb(0xA6, 0xAD, 0xBE),
    matched: Color::rgb(0x8F, 0xB0, 0xFF),
    chosen: Color::rgb(0x2C, 0x3C, 0x69),
    chosen_unfocused: Color::rgb(0x36, 0x3A, 0x44),
    open_file: Color::rgb(0x31, 0x34, 0x3D),
    thumb: Color::rgb(0xB4, 0xBB, 0xCB).with_alpha(0xB0),
    thumb_held: Color::rgb(0xD3, 0xD8, 0xE4).with_alpha(0xD1),
    shadow: Color::rgb(0x00, 0x00, 0x00).with_alpha(0x73),
    veil: Color::rgb(0x00, 0x00, 0x00).with_alpha(0x5C),
    notice: Color::rgb(0x43, 0x29, 0x2C),
    notice_text: Color::rgb(0xF0, 0xD3, 0xD2),
    notice_button: Color::rgb(0x5F, 0x38, 0x3B),
    failed: Color::rgb(0xF4, 0x90, 0x8A),
    changed: Color::rgb(0xE3, 0xAB, 0x55),
    modified: Color::rgb(0x8F, 0xB0, 0xFF),
    added: Color::rgb(0x8A, 0xCF, 0x98),
    point: Color::rgb(0xFF, 0x7A, 0x80),
    start: Color::rgb(0x7A, 0xD7, 0x9A),
    fresh: Color::rgb(0x4B, 0x40, 0x20),
    gone: Color::rgb(0x40, 0x29, 0x2D),
    gone_word: Color::rgb(0x5F, 0x32, 0x38),
    came: Color::rgb(0x23, 0x3A, 0x2B),
    came_word: Color::rgb(0x28, 0x48, 0x31),
    no_line: Color::rgb(0x20, 0x22, 0x28),
    terminal: [
        Color::rgb(0x1B, 0x1D, 0x23),
        Color::rgb(0xF2, 0x8B, 0x85),
        Color::rgb(0x93, 0xD3, 0x9F),
        Color::rgb(0xDC, 0xC7, 0x7F),
        Color::rgb(0x9B, 0xB8, 0xFF),
        Color::rgb(0xE8, 0xA6, 0xD6),
        Color::rgb(0x7F, 0xCB, 0xD8),
        Color::rgb(0xC3, 0xC8, 0xD6),
        Color::rgb(0x91, 0x99, 0xAC),
        Color::rgb(0xFF, 0xA8, 0xA2),
        Color::rgb(0xAE, 0xE5, 0xB8),
        Color::rgb(0xF0, 0xDC, 0x98),
        Color::rgb(0xB8, 0xCC, 0xFF),
        Color::rgb(0xF5, 0xC0, 0xE6),
        Color::rgb(0xA0, 0xE1, 0xEC),
        Color::rgb(0xFF, 0xFF, 0xFF),
    ],
};

/// The light scheme: white islands on a calm ground.
pub const LIGHT: Palette = Palette {
    background: Color::rgb(0xFF, 0xFF, 0xFF),
    current_line: Color::rgb(0xF5, 0xF7, 0xFC),
    text: Color::rgb(0x1C, 0x21, 0x30),
    cursor: Color::rgb(0x2F, 0x5B, 0xE0),
    selection: Color::rgb(0xCF, 0xDE, 0xFC),
    line_number: Color::rgb(0x6F, 0x76, 0x8A),
    current_line_number: Color::rgb(0x3F, 0x46, 0x5C),
    bracket_match: Color::rgb(0xDF, 0xE4, 0xEE),
    search_match: Color::rgb(0xFF, 0xE0, 0x8A),
    whitespace: Color::rgb(0x74, 0x7B, 0x90),
    blank: Color::rgb(0x8C, 0x92, 0xA3),
    comment: Color::rgb(0x5A, 0x61, 0x77),
    keyword: Color::rgb(0x1F, 0x4F, 0xC4),
    string: Color::rgb(0x17, 0x69, 0x2F),
    number: Color::rgb(0x96, 0x46, 0x0A),
    property: Color::rgb(0x8B, 0x2F, 0x74),
    function: Color::rgb(0x6B, 0x3F, 0xA8),
    metadata: Color::rgb(0x73, 0x58, 0x00),
    types: Color::rgb(0x0B, 0x6A, 0x78),
    frame: Color::rgb(0xE6, 0xE9, 0xF1),
    frame_hover: Color::rgb(0xD6, 0xDB, 0xE7),
    rail_on: Color::rgb(0xD3, 0xDB, 0xF3),
    rail_mark: Color::rgb(0x2F, 0x5B, 0xE0),
    panel: Color::rgb(0xFF, 0xFF, 0xFF),
    border: Color::rgb(0xD5, 0xDA, 0xE6),
    card: Color::rgb(0xF8, 0xF9, 0xFC),
    card_line: Color::rgb(0xE6, 0xEA, 0xF3),
    field: Color::rgb(0xFF, 0xFF, 0xFF),
    field_line: Color::rgb(0xC3, 0xCA, 0xD9),
    button: Color::rgb(0xE9, 0xED, 0xF5),
    tab: Color::rgb(0xE8, 0xED, 0xFB),
    hover: Color::rgb(0xF1, 0xF3, 0xF8),
    accent: Color::rgb(0x34, 0x65, 0xE8),
    on_accent: Color::rgb(0xFF, 0xFF, 0xFF),
    name: Color::rgb(0x1C, 0x21, 0x30),
    secondary: Color::rgb(0x4F, 0x57, 0x6C),
    dim: Color::rgb(0x5F, 0x66, 0x7B),
    matched: Color::rgb(0x1F, 0x4F, 0xC4),
    chosen: Color::rgb(0xDF, 0xE8, 0xFD),
    chosen_unfocused: Color::rgb(0xE9, 0xEC, 0xF3),
    open_file: Color::rgb(0xEE, 0xF1, 0xF7),
    thumb: Color::rgb(0x4B, 0x52, 0x68).with_alpha(0xB2),
    thumb_held: Color::rgb(0x2E, 0x34, 0x46).with_alpha(0xC7),
    shadow: Color::rgb(0x1C, 0x21, 0x30).with_alpha(0x38),
    veil: Color::rgb(0x1C, 0x21, 0x30).with_alpha(0x1F),
    notice: Color::rgb(0xFD, 0xEC, 0xEB),
    notice_text: Color::rgb(0x6B, 0x20, 0x20),
    notice_button: Color::rgb(0xF8, 0xD3, 0xD1),
    failed: Color::rgb(0xC2, 0x2A, 0x2A),
    changed: Color::rgb(0x8A, 0x5A, 0x00),
    modified: Color::rgb(0x1F, 0x4F, 0xC4),
    added: Color::rgb(0x17, 0x69, 0x2F),
    point: Color::rgb(0xD4, 0x34, 0x3C),
    start: Color::rgb(0x1C, 0x7C, 0x45),
    fresh: Color::rgb(0xFF, 0xF1, 0xC9),
    gone: Color::rgb(0xFD, 0xEC, 0xEB),
    gone_word: Color::rgb(0xFA, 0xD6, 0xD3),
    came: Color::rgb(0xE5, 0xF5, 0xE8),
    came_word: Color::rgb(0xBF, 0xE6, 0xC7),
    no_line: Color::rgb(0xF3, 0xF5, 0xF9),
    terminal: [
        Color::rgb(0x1C, 0x21, 0x30),
        Color::rgb(0xBE, 0x2F, 0x35),
        Color::rgb(0x17, 0x69, 0x2F),
        Color::rgb(0x7A, 0x56, 0x00),
        Color::rgb(0x1F, 0x4F, 0xC4),
        Color::rgb(0x8B, 0x2F, 0x74),
        Color::rgb(0x0B, 0x61, 0x76),
        Color::rgb(0x5A, 0x61, 0x77),
        Color::rgb(0x6A, 0x71, 0x86),
        Color::rgb(0xC9, 0x3A, 0x3A),
        Color::rgb(0x1C, 0x7A, 0x3A),
        Color::rgb(0x8A, 0x64, 0x00),
        Color::rgb(0x2F, 0x5B, 0xE0),
        Color::rgb(0xA8, 0x39, 0x8C),
        Color::rgb(0x0C, 0x6F, 0x87),
        Color::rgb(0x1C, 0x21, 0x30),
    ],
};

/// How much light each value of a channel gives, from zero to one, after WCAG
/// 2.2.
static LIGHT_OF: LazyLock<[f64; 256]> = LazyLock::new(|| {
    let mut light = [0.0; 256];
    for (value, light) in (0..=u8::MAX).zip(&mut light) {
        let c = f64::from(value) / 255.0;
        *light = if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        };
    }
    light
});

/// The relative luminance of `color` after WCAG 2.2.
fn luminance(color: Color) -> f64 {
    let channel = |value: u8| LIGHT_OF[usize::from(value)];
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// The contrast ratio of two colours after WCAG 2.2: (L1 + 0.05) / (L2 +
/// 0.05), with the relative luminance of the lighter colour above.
#[must_use]
pub fn contrast(a: Color, b: Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The least contrast of a text on its ground.
const READABLE: f64 = 4.5;

/// The luminance of a ground on which white and black are read equally well; on a lighter
/// one black is read better.
const MIDDLE: f64 = 0.179;

/// `front` where one can read it on `back`, and otherwise the colour next to it
/// on the way to black or to white of which that holds. The programs in a
/// terminal choose their colours for a ground that they do not know.
pub(crate) fn readable(front: Color, back: Color) -> Color {
    if contrast(front, back) >= READABLE {
        return front;
    }
    // One of the two ends always reaches it.
    let end = if luminance(back) > MIDDLE { 0.0 } else { 255.0 };
    let mixed = |part: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between two channels"
        )]
        let channel = |value: u8| (f64::from(value) * (1.0 - part) + end * part).round() as u8;
        Color::rgb(channel(front.r), channel(front.g), channel(front.b))
    };
    let (mut below, mut enough) = (0.0, 1.0);
    for _ in 0..7 {
        let middle = f64::midpoint(below, enough);
        if contrast(mixed(middle), back) >= READABLE {
            enough = middle;
        } else {
            below = middle;
        }
    }
    mixed(enough)
}

#[cfg(test)]
mod tests {
    use super::{DARK, LIGHT, Palette, TokenKind, contrast, readable};
    use crate::frame::Color;

    /// Every colour of code with its name.
    fn code(palette: &Palette) -> Vec<(&'static str, Color)> {
        [
            ("text", TokenKind::Text),
            ("comment", TokenKind::Comment),
            ("keyword", TokenKind::Keyword),
            ("string", TokenKind::String),
            ("number", TokenKind::Number),
            ("property", TokenKind::Property),
            ("function", TokenKind::Function),
            ("metadata", TokenKind::Metadata),
            ("type", TokenKind::Type),
            ("call", TokenKind::Call),
        ]
        .into_iter()
        .map(|(name, kind)| (name, palette.token(kind)))
        .collect()
    }

    /// What `front`, which lets something through, looks like on `back`, as
    /// both renderers blend it.
    fn over(front: Color, back: Color) -> Color {
        let part = f64::from(front.a) / 255.0;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between the two channels"
        )]
        let blend = |front: u8, back: u8| {
            (f64::from(front) * part + f64::from(back) * (1.0 - part)).round() as u8
        };
        Color::rgb(
            blend(front.r, back.r),
            blend(front.g, back.g),
            blend(front.b, back.b),
        )
    }

    /// The pairs of colours that need a contrast, with the least ratio of each.
    #[expect(clippy::too_many_lines, reason = "a table")]
    fn pairs(palette: &Palette) -> Vec<(String, Color, Color, f64)> {
        let mut pairs = Vec::new();
        let mut add = |name: &str, front: Color, back: Color, least: f64| {
            pairs.push((name.to_owned(), front, back, least));
        };
        for (name, color) in code(palette) {
            add(name, color, palette.background, 4.5);
            add(name, color, palette.current_line, 4.5);
            add(name, color, palette.selection, 4.5);
            add(name, color, palette.bracket_match, 4.5);
            add(name, color, palette.search_match, 4.5);
        }
        // The line at which a program stands, with the values behind it.
        for (name, color) in code(palette) {
            add(name, color, palette.chosen, 4.5);
            add(name, color, palette.fresh, 4.5);
        }
        // Two states of a text beside each other.
        for (back_name, back) in [
            ("gone", palette.gone),
            ("gone word", palette.gone_word),
            ("came", palette.came),
            ("came word", palette.came_word),
        ] {
            for (name, color) in code(palette) {
                add(&format!("{name} on {back_name}"), color, back, 4.5);
            }
        }
        for (back_name, back) in [("gone", palette.gone), ("came", palette.came)] {
            let number = palette.current_line_number;
            add(&format!("number on {back_name}"), number, back, 4.5);
            // The bar at the place that the keys are at.
            add(&format!("bar on {back_name}"), palette.rail_mark, back, 3.0);
        }
        add("sign of what went", palette.failed, palette.gone, 4.5);
        add("sign of what came", palette.string, palette.came, 4.5);
        add("arrow", palette.rail_mark, palette.button, 3.0);
        add(
            "dim on current line",
            palette.dim,
            palette.current_line,
            4.5,
        );
        add(
            "number of the line",
            palette.current_line_number,
            palette.chosen,
            4.5,
        );
        add("line number", palette.line_number, palette.background, 4.5);
        add(
            "current line number",
            palette.current_line_number,
            palette.current_line,
            4.5,
        );
        for (back_name, back) in [
            ("panel", palette.panel),
            ("chosen", palette.chosen),
            ("chosen unfocused", palette.chosen_unfocused),
            ("open file", palette.open_file),
            ("hover", palette.hover),
            ("field", palette.field),
            ("background", palette.background),
        ] {
            add(&format!("name on {back_name}"), palette.name, back, 4.5);
            add(&format!("dim on {back_name}"), palette.dim, back, 4.5);
        }
        // What a file and a line are to the last commit.
        for (name, color) in [
            ("modified", palette.modified),
            ("added", palette.added),
            ("in conflict", palette.failed),
        ] {
            for (back_name, back) in [
                ("chosen", palette.chosen),
                ("chosen unfocused", palette.chosen_unfocused),
                ("open file", palette.open_file),
                ("hover", palette.hover),
                ("background", palette.background),
                ("current line", palette.current_line),
            ] {
                add(&format!("{name} on {back_name}"), color, back, 4.5);
            }
        }
        // The cards of a page, with the arrow that puts a default back and the bar
        // beside what was changed.
        for (name, color, least) in [
            ("name", palette.name, 4.5),
            ("secondary", palette.secondary, 4.5),
            ("dim", palette.dim, 4.5),
            ("failed", palette.failed, 4.5),
            ("mark", palette.rail_mark, 4.5),
            ("accent", palette.accent, 3.0),
        ] {
            add(&format!("{name} on card"), color, palette.card, least);
        }
        // What stands on the ground of the window, on tabs and on buttons.
        for (back_name, back) in [
            ("panel", palette.panel),
            ("background", palette.background),
            ("frame", palette.frame),
            ("frame hover", palette.frame_hover),
            ("tab", palette.tab),
            ("button", palette.button),
            ("hover", palette.hover),
        ] {
            add(
                &format!("secondary on {back_name}"),
                palette.secondary,
                back,
                4.5,
            );
            add(&format!("name on {back_name}"), palette.name, back, 4.5);
        }
        for (back_name, back) in [
            ("panel", palette.panel),
            ("background", palette.background),
            ("tab", palette.tab),
            ("hover", palette.hover),
        ] {
            add(&format!("failed on {back_name}"), palette.failed, back, 4.5);
            add(
                &format!("changed on {back_name}"),
                palette.changed,
                back,
                4.5,
            );
        }
        add("on accent", palette.on_accent, palette.accent, 4.5);
        add("matched on panel", palette.matched, palette.panel, 4.5);
        add("matched on chosen", palette.matched, palette.chosen, 4.5);
        add("notice text", palette.notice_text, palette.notice, 4.5);
        add(
            "notice text on button",
            palette.notice_text,
            palette.notice_button,
            4.5,
        );
        // Marks without text (1.4.11).
        for (back_name, back) in [
            ("background", palette.background),
            ("current line", palette.current_line),
            ("chosen", palette.chosen),
            ("frame", palette.frame),
            ("frame hover", palette.frame_hover),
            ("hover", palette.hover),
        ] {
            add(&format!("point on {back_name}"), palette.point, back, 3.0);
            add(&format!("start on {back_name}"), palette.start, back, 3.0);
        }
        add("arrow on chosen", palette.cursor, palette.chosen, 3.0);
        // The thumb of a scroll bar lies over the text and over the rows of the
        // lists.
        for (back_name, back) in [
            ("background", palette.background),
            ("current line", palette.current_line),
            ("selection", palette.selection),
            ("bracket match", palette.bracket_match),
            ("search match", palette.search_match),
            ("panel", palette.panel),
            ("chosen", palette.chosen),
            ("chosen unfocused", palette.chosen_unfocused),
            ("open file", palette.open_file),
        ] {
            for (name, thumb) in [("thumb", palette.thumb), ("held thumb", palette.thumb_held)] {
                add(
                    &format!("{name} on {back_name}"),
                    over(thumb, back),
                    back,
                    3.0,
                );
            }
        }
        // The cursor's colour also draws the box around the current match of
        // the search.
        for (back_name, back) in [
            ("background", palette.background),
            ("current line", palette.current_line),
            ("selection", palette.selection),
            ("search match", palette.search_match),
        ] {
            add(&format!("cursor on {back_name}"), palette.cursor, back, 3.0);
        }
        add(
            "whitespace on selection",
            palette.whitespace,
            palette.selection,
            3.0,
        );
        for (back_name, back) in [
            ("background", palette.background),
            ("current line", palette.current_line),
        ] {
            add(&format!("blank on {back_name}"), palette.blank, back, 2.85);
        }
        for (back_name, back) in [
            ("panel", palette.panel),
            ("background", palette.background),
            ("field", palette.field),
        ] {
            add(&format!("accent on {back_name}"), palette.accent, back, 3.0);
        }
        add("mark of the rail", palette.rail_mark, palette.rail_on, 3.0);
        pairs
    }

    #[test]
    fn both_palettes_meet_the_contrasts_of_q105_and_q181() {
        for (scheme, palette) in [("dark", &DARK), ("light", &LIGHT)] {
            for (name, front, back, least) in pairs(palette) {
                let ratio = contrast(front, back);
                assert!(
                    ratio >= least,
                    "{scheme}: {name} reaches {ratio:.2}:1, below {least}:1"
                );
            }
        }
    }

    #[test]
    fn the_colours_of_a_terminal_can_be_read() {
        for palette in [&DARK, &LIGHT] {
            // Black is for a ground and not for a text on the dark one.
            for (number, color) in palette.terminal.iter().enumerate().skip(1) {
                let ratio = contrast(*color, palette.background);
                assert!(ratio >= 4.5, "{number}: {ratio:.2}");
            }
        }
        // What a program chooses changes only where nobody could read it, and
        // then no further than it has to.
        let grounds = [
            DARK.background,
            LIGHT.background,
            LIGHT.selection,
            DARK.accent,
        ];
        let fronts = (0..=u8::MAX).step_by(15);
        let fronts = fronts.map(|part| Color::rgb(part, 128, 255 - part));
        for front in fronts {
            for back in grounds {
                let shown = readable(front, back);
                let (before, after) = (contrast(front, back), contrast(shown, back));
                if before >= 4.5 {
                    assert_eq!(shown, front);
                } else {
                    assert!((4.5..4.8).contains(&after), "{front:?} {back:?} {after}");
                }
            }
        }
        let same = readable(DARK.background, DARK.background);
        assert!(contrast(same, DARK.background) >= 4.5);
    }

    #[test]
    fn the_contrast_follows_the_wcag_formula() {
        let black = Color::rgb(0, 0, 0);
        let white = Color::rgb(255, 255, 255);
        assert!((contrast(black, white) - 21.0).abs() < 1e-9);
        assert!((contrast(white, white) - 1.0).abs() < 1e-9);
        // Values computed with the same formula elsewhere.
        let ground = Color::rgb(0x1E, 0x1F, 0x22);
        assert!((contrast(Color::rgb(0xBC, 0xBE, 0xC4), ground) - 8.87).abs() < 0.01);
        assert!((contrast(Color::rgb(0x4B, 0x50, 0x59), ground) - 2.03).abs() < 0.01);
    }
}
