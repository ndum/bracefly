//! What the core hands to a platform layer to draw.
//!
//! A frame is a background colour and layers of quads and characters, all in
//! physical pixels; the layers of the text area are cut off at its edges, so
//! that a line or a character may show in part. The platform layers draw frames
//! with Direct3D 11 and Metal: rectangles directly, characters as glyphs of a
//! font from their glyph atlas. They know nothing of the text beyond that.

use std::sync::Arc;

use crate::access::Part;
use crate::fonts::Widths;
use crate::icons::Icon;
use crate::pictures::Bitmap;
use crate::unicode;

/// A colour with straight alpha, eight bits per channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity.
    pub a: u8,
}

impl Color {
    /// An opaque colour from red, green and blue.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// The colour with the opacity `a`, 255 for none of what lies below it.
    #[must_use]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// The channels as numbers from zero to one, in the order red, green,
    /// blue and alpha.
    #[must_use]
    pub fn to_f32(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a].map(|channel| f32::from(channel) / 255.0)
    }
}

/// A rectangle in physical pixels, from the top left corner of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The left edge.
    pub x: f32,
    /// The top edge.
    pub y: f32,
    /// The width.
    pub width: f32,
    /// The height.
    pub height: f32,
}

impl Rect {
    /// The four lines along its edges, inside it and as thick as `thick`.
    pub(crate) const fn edges(self, thick: f32) -> [Self; 4] {
        let Self {
            x,
            y,
            width,
            height,
        } = self;
        [
            Self {
                height: thick,
                ..self
            },
            Self {
                y: y + height - thick,
                height: thick,
                ..self
            },
            Self {
                width: thick,
                ..self
            },
            Self {
                x: x + width - thick,
                width: thick,
                ..self
            },
        ]
    }
}

/// A rectangle to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    /// Where to draw it.
    pub rect: Rect,
    /// Its colour.
    pub color: Color,
    /// How round its corners are, as the radius in pixels.
    pub radius: f32,
    /// What of it shows.
    pub fill: Fill,
}

/// What shows of a rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fill {
    /// All of it.
    #[default]
    Whole,
    /// A line inside of its edge, so many pixels thick.
    Edge(f32),
    /// What lies outside of its round corners: this takes the corners off all
    /// that was drawn before.
    Corners,
    /// A shadow, which fades over so many pixels to both sides of the edge.
    Shadow(f32),
}

impl Quad {
    /// A rectangle with square corners.
    pub(crate) fn new(rect: Rect, color: Color) -> Self {
        Self {
            rect,
            color,
            ..Self::default()
        }
    }

    /// A rectangle with corners of the radius `radius`.
    pub(crate) fn round(rect: Rect, color: Color, radius: f32) -> Self {
        Self {
            rect,
            color,
            radius,
            ..Self::default()
        }
    }

    /// The same rectangle with another `fill`.
    pub(crate) const fn filled(self, fill: Fill) -> Self {
        Self { fill, ..self }
    }
}

/// An icon to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Which one.
    pub icon: Icon,
    /// The left edge of its square, in physical pixels.
    pub x: f32,
    /// The top edge of its square.
    pub y: f32,
    /// The side of its square.
    pub size: f32,
    /// The colour of the parts that have none of their own.
    pub color: Color,
}

/// A picture to draw, a pixel of it for each of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Print {
    /// Its pixels.
    pub bitmap: Arc<Bitmap>,
    /// The left edge, in physical pixels.
    pub x: f32,
    /// The top edge.
    pub y: f32,
}

/// A character to draw. The characters of a grapheme cluster, such as a letter
/// and its accent, follow each other in the same place. The renderer turns them
/// together into glyphs of a font, draws them from its atlas and tints them. A
/// frame has thousands, so nothing is kept here that their place tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// The character.
    pub character: char,
    /// The left edge of the first cell of its cluster, in physical pixels; it
    /// may fall between pixels.
    pub x: f32,
    /// The baseline, in physical pixels.
    pub baseline: f32,
    /// The colour; that of its first character for a cluster.
    pub color: Color,
}

impl Glyph {
    /// Whether the glyph belongs to the same cluster as `other`.
    pub(crate) fn is_with(&self, other: &Self) -> bool {
        (self.x, self.baseline) == (other.x, other.baseline)
    }

    /// Adds the glyph to `glyphs`; `starts` says whether it starts a cluster.
    /// A mark that finds nothing to sit on, because the character before it is
    /// not drawn or there is none, gets a space for it.
    pub(crate) fn add_to(self, glyphs: &mut Vec<Self>, starts: bool) {
        if (!starts || unicode::is_mark(self.character))
            && !glyphs.last().is_some_and(|last| self.is_with(last))
        {
            glyphs.push(Self {
                character: ' ',
                ..self
            });
        }
        glyphs.push(self);
    }
}

/// Everything to draw in one frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The colour of the whole window behind the quads.
    pub background: Color,
    /// What ends at edges of its own: the line numbers, the text and the tab
    /// bar; drawn first, in order.
    pub layers: Vec<Layer>,
    /// The quads, drawn in order.
    pub quads: Vec<Quad>,
    /// The characters, drawn after the quads in the font of the interface.
    pub glyphs: Vec<Glyph>,
    /// The icons, drawn after the characters.
    pub icons: Vec<Mark>,
    /// The pictures, drawn after the icons.
    pub prints: Vec<Print>,
    /// The cursor among the quads, if there is one.
    pub caret: Option<Caret>,
    /// What is drawn over all of the above, such as the command palette.
    pub overlay: Layer,
    /// What all of this is, while somebody wants to know
    /// ([`Viewport::describes`]).
    pub parts: Vec<Part>,
}

impl Frame {
    /// Moves everything of `other` but its background and its overlay behind
    /// what is there. With `clip` nothing of it shows outside that.
    pub(crate) fn join(&mut self, mut other: Self, clip: Option<Rect>) {
        self.layers.append(&mut other.layers);
        self.parts.append(&mut other.parts);
        self.caret = other.caret.or(self.caret);
        if clip.is_some() {
            self.layers.push(Layer {
                clip,
                quads: other.quads,
                glyphs: other.glyphs,
                icons: other.icons,
                prints: other.prints,
                ..Layer::default()
            });
            return;
        }
        self.quads.append(&mut other.quads);
        self.glyphs.append(&mut other.glyphs);
        self.icons.append(&mut other.icons);
        self.prints.append(&mut other.prints);
    }

    /// Moves what `layer` has to the end of the quads and the characters.
    pub(crate) fn append(&mut self, layer: &mut Layer) {
        self.quads.append(&mut layer.quads);
        self.glyphs.append(&mut layer.glyphs);
        self.icons.append(&mut layer.icons);
        self.prints.append(&mut layer.prints);
        self.parts.append(&mut layer.parts);
        self.caret = layer.caret.or(self.caret);
    }

    /// Says that all parts that nobody has given a place yet belong to the part `rank` of
    /// the window, by which they are read.
    pub(crate) fn rank_parts(&mut self, rank: u8) {
        let layers = self.layers.iter_mut().flat_map(|layer| &mut layer.parts);
        for part in layers.chain(&mut self.parts) {
            part.rank_as(rank);
        }
    }

    /// Takes away what the frame says of itself: the parts of the window in the order in
    /// which they are drawn, and those above all others.
    pub(crate) fn take_parts(&mut self) -> (Vec<Part>, Vec<Part>) {
        let of_layer = |layer: &mut Layer| {
            let mut parts = std::mem::take(&mut layer.parts);
            if let Some(clip) = layer.clip {
                parts.retain_mut(|part| part.cut(clip));
            }
            parts
        };
        let mut parts: Vec<Part> = self.layers.iter_mut().flat_map(of_layer).collect();
        parts.append(&mut self.parts);
        (parts, of_layer(&mut self.overlay))
    }

    /// The cursor that typing goes to, next to which the system shows its own
    /// windows for the input. A field draws its cursor only while it has the
    /// keys, and over the text, whose cursor always shows.
    #[must_use]
    pub fn active_caret(&self) -> Option<Caret> {
        let fields = self.overlay.caret.or(self.caret);
        fields.or_else(|| self.layers.iter().find_map(|layer| layer.caret))
    }
}

/// One of the fonts of a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Family {
    /// That of the interface, which is the one of the system.
    #[default]
    Interface,
    /// That of the text, which the user chooses.
    Text,
    /// That of the terminals, which is the one of the text until the user chooses
    /// another.
    Terminal,
}

/// Which of the fonts of a window characters are set in, and in which cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontUse {
    /// Which font it is.
    pub family: Family,
    /// Whether it is its bold cut.
    pub is_bold: bool,
    /// Whether it is its slanted one.
    pub is_italic: bool,
}

impl FontUse {
    /// The font of the interface.
    pub const INTERFACE: Self = Self {
        family: Family::Interface,
        is_bold: false,
        is_italic: false,
    };
    /// Its bold cut, for headings.
    pub const HEADING: Self = Self {
        is_bold: true,
        ..Self::INTERFACE
    };
    /// The font of the text.
    pub const TEXT: Self = Self {
        family: Family::Text,
        ..Self::INTERFACE
    };
    /// The font of the terminals.
    pub const TERMINAL: Self = Self {
        family: Family::Terminal,
        ..Self::INTERFACE
    };
    /// Its bold cut, in which programs in a terminal show what they stress.
    pub const STRONG: Self = Self {
        is_bold: true,
        ..Self::TERMINAL
    };

    /// How many there are.
    pub(crate) const COUNT: usize = 12;

    /// Its number among all of them.
    pub(crate) const fn number(self) -> usize {
        self.family as usize + 3 * self.is_bold as usize + 6 * self.is_italic as usize
    }
}

/// Quads and the characters drawn after them, below or over a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    /// The font of its characters.
    pub font: FontUse,
    /// Their size in physical pixels; `None` for that of the font in the window.
    pub size: Option<f32>,
    /// Whether neighbouring characters may join into the ligatures of that
    /// font.
    pub has_ligatures: bool,
    /// What shows of the layer: nothing outside this rectangle, whose edges
    /// count as the nearest whole pixels; `None` cuts nothing off.
    pub clip: Option<Rect>,
    /// The quads, drawn in order.
    pub quads: Vec<Quad>,
    /// The characters, drawn after the quads.
    pub glyphs: Vec<Glyph>,
    /// The icons, drawn after the characters.
    pub icons: Vec<Mark>,
    /// The pictures, drawn after the icons.
    pub prints: Vec<Print>,
    /// The cursor among the quads; of several the primary one.
    pub caret: Option<Caret>,
    /// What the layer shows, as far as it is no part of something else, while
    /// somebody wants to know ([`Viewport::describes`]).
    pub parts: Vec<Part>,
}

/// The cursor that typing goes to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caret {
    /// Where it is, in physical pixels.
    pub rect: Rect,
    /// Where that stands which an input method composes at it, next to which the input
    /// method shows its proposals.
    pub composed: Option<Rect>,
}

impl From<Rect> for Caret {
    fn from(rect: Rect) -> Self {
        Self {
            rect,
            composed: None,
        }
    }
}

/// The measures of a font at its size and the scale of a window, in physical
/// pixels, which the platform layer takes from the font.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    /// The size of the font (its em).
    pub size: f32,
    /// The width of a cell: the advance of every character of a font for
    /// code, and for the font of the interface the unit in which its parts are
    /// laid out.
    pub cell_width: f32,
    /// The distance from one baseline to the next, in whole pixels.
    pub line_height: f32,
    /// The distance from the top of a line to its baseline, in whole pixels.
    pub ascent: f32,
    /// From the highest to the lowest place that the letters of the font reach,
    /// whatever the height of a line is.
    pub height: f32,
    /// How wide the characters are in a font whose letters have widths of
    /// their own; `None` for one in which each takes a cell.
    pub widths: Option<&'static Widths>,
    /// Whether it is the bold cut, whose letters have other widths.
    pub is_bold: bool,
}

impl FontMetrics {
    /// The same font at `size` pixels, with lines in the same proportion.
    pub(crate) fn at(self, size: f32) -> Self {
        let times = if self.size > 0.0 {
            size / self.size
        } else {
            0.0
        };
        Self {
            size,
            cell_width: self.cell_width * times,
            line_height: (self.line_height * times).round(),
            ascent: (self.ascent * times).round(),
            height: self.height * times,
            ..self
        }
    }

    /// Its bold cut at the same size.
    pub(crate) const fn bold(self) -> Self {
        Self {
            is_bold: true,
            ..self
        }
    }

    /// The cells that `character` takes as a cluster of its own, where each letter
    /// has a width of its own, and one cell elsewhere.
    pub(crate) fn width_of(&self, character: char) -> f32 {
        let widths = self.widths;
        widths.map_or(1.0, |widths| widths.of(character, self.is_bold))
    }

    /// The cells that the grapheme cluster `cluster` takes in this font: one or
    /// two, or the width of its first character.
    pub(crate) fn taken(&self, cluster: &str) -> f32 {
        let cells = unicode::cells(cluster);
        let first = cluster.chars().next();
        #[expect(clippy::cast_precision_loss, reason = "one or two cells")]
        let cells = if cells == 1 { None } else { Some(cells as f32) };
        cells
            .or_else(|| Some(self.width_of(first?)))
            .unwrap_or_default()
    }
}

/// What became of the font that the settings name for the text or for the
/// terminals. Unless it is the chosen one, they show in the font that ships with
/// the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFont {
    /// They show in it.
    #[default]
    Chosen,
    /// No font of this name is installed.
    Missing,
    /// Its characters have different widths.
    Uneven,
}

/// The measures of the look with the islands, in physical pixels: what lies
/// around the texts and the lists, and how much room their parts have. All of
/// them are zero in most tests. The parts then lie side by side, as large as
/// their texts and with square corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chrome {
    /// The height of the title bar that the editor draws; zero where the
    /// system draws it.
    pub title: f32,
    /// The width of the rail, the strip at the left with the buttons for the
    /// files, the search and the settings.
    pub rail: f32,
    /// The room between two islands and at the edges of the window.
    pub gap: f32,
    /// The radius of the corners of an island and of a box over the window.
    pub radius: f32,
    /// That of the corners of a row, a field or a button.
    pub corner: f32,
    /// The room beside the mark of a row.
    pub inset: f32,
    /// How much higher a row of a list is than its text.
    pub air: f32,
    /// The height of the heading of an island.
    pub head: f32,
    /// The side of the icon of a file.
    pub icon: f32,
}

impl Chrome {
    /// The measures in a window of the scale `scale`, whose title bar is `title`
    /// pixels high at 100 %.
    #[must_use]
    pub fn islands(scale: f32, title: f32) -> Self {
        let whole = |pixels: f32| (pixels * scale).round();
        Self {
            title: whole(title),
            rail: whole(40.0),
            gap: whole(8.0),
            radius: whole(10.0),
            corner: whole(6.0),
            inset: whole(6.0),
            air: whole(10.0),
            head: whole(34.0),
            icon: whole(16.0),
        }
    }
}

/// What a frame is drawn for: the size of the window in physical pixels, its
/// scale (its DPI divided by 96) and the measures of its fonts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
    /// The DPI of the window divided by 96.
    pub scale: f32,
    /// The measures of the font of the text and its line numbers.
    pub text: FontMetrics,
    /// Whether that is the font that the settings name.
    pub text_font: TextFont,
    /// The measures of the font of the terminals.
    pub terminal: FontMetrics,
    /// Whether that is the font that the settings name.
    pub terminal_font: TextFont,
    /// The measures of the font of everything else, which has a size of its
    /// own.
    pub interface: FontMetrics,
    /// Whether the text shows the ligatures of its font.
    pub has_ligatures: bool,
    /// Whether the system shows light or dark windows.
    pub appearance: crate::theme::Appearance,
    /// The measures of what lies around the texts and the lists.
    pub chrome: Chrome,
    /// Whether the window fills the screen; `None` where the system draws the
    /// buttons of the window and has its menus.
    pub is_maximized: Option<bool>,
    /// Whether what is drawn is described as well, for screen readers and other
    /// programs that read the window.
    pub describes: bool,
}

impl Viewport {
    /// The window as a rectangle, for the places of things in it.
    #[expect(
        clippy::cast_precision_loss,
        reason = "window sizes are far below 2^24"
    )]
    #[must_use]
    pub const fn area(&self) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width: self.width as f32,
            height: self.height as f32,
        }
    }

    /// The colours of the scheme the system shows.
    #[must_use]
    pub const fn palette(&self) -> &'static crate::theme::Palette {
        self.appearance.palette()
    }

    /// The measures of `font` at its usual size.
    pub(crate) const fn metrics(&self, font: FontUse) -> FontMetrics {
        let own = match font.family {
            Family::Interface => self.interface,
            Family::Text => self.text,
            Family::Terminal => self.terminal,
        };
        if font.is_bold { own.bold() } else { own }
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, Glyph};

    #[test]
    fn a_mark_sits_on_the_character_in_its_place_or_on_a_space() {
        let glyph = |character, x, baseline| Glyph {
            character,
            x,
            baseline,
            color: Color::rgb(1, 2, 3),
        };
        // What was drawn last and where the mark stands: in the same cell, in
        // another one, in the same column of another row, and in a row where
        // nothing shows before it.
        for (before, place, has_space) in [
            (Some(glyph('a', 8.0, 20.0)), (8.0, 20.0), false),
            (Some(glyph('a', 0.0, 20.0)), (8.0, 20.0), true),
            (Some(glyph('a', 8.0, 4.0)), (8.0, 20.0), true),
            (None, (8.0, 20.0), true),
        ] {
            // The same for a mark that begins its cluster, for one that does not
            // and for the second half of a flag.
            for (character, starts) in [('\u{301}', true), ('\u{301}', false), ('\u{1F1ED}', false)]
            {
                let mut glyphs = Vec::from_iter(before);
                let count = glyphs.len();
                let added = glyph(character, place.0, place.1);
                added.add_to(&mut glyphs, starts);
                let space = has_space.then(|| glyph(' ', place.0, place.1));
                let expected: Vec<Glyph> = space.into_iter().chain([added]).collect();
                assert_eq!(glyphs[count..], expected, "{character:?} after {before:?}");
            }
        }
        // Any other character stands alone.
        let mut glyphs = Vec::new();
        glyph('a', 8.0, 20.0).add_to(&mut glyphs, true);
        assert_eq!(glyphs, [glyph('a', 8.0, 20.0)]);
    }
}
