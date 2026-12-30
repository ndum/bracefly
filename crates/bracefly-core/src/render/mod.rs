//! The half of the two renderers that does not depend on the system.
//!
//! Both renderers draw a [`Frame`] alike: every quad and every glyph becomes
//! one instance of a quad, which the vertex shader of Direct3D 11 or Metal
//! spreads to four vertices, and a glyph takes its coverage from a
//! one-channel atlas texture that the renderer fills with the glyphs its
//! system rasterises. The glyphs with colours of their own, the emoji, lie in
//! a second atlas, which is made when the first of them shows. This module
//! holds what the renderers share: the layout of an instance, which glyphs of
//! which font a character takes, the bookkeeping of the atlases, and the
//! hashes that tell which bands of a frame changed since the last one.

mod atlas;
mod bands;
mod bitmap;
mod list;
mod looks;
mod shape;

use std::collections::HashMap;

use self::atlas::Atlas;
use self::looks::Looks;
use self::shape::Shape;
use crate::frame::{Color, FontUse, Frame, Glyph, Layer, Mark, Print, Quad, Rect, Viewport};
use crate::icons::{self, Icon, Tint};
use crate::theme::Appearance;

pub use self::atlas::LARGEST_ATLAS;
pub use self::bands::{BAND_HEIGHT, FrameBands};
pub use self::bitmap::{GlyphBitmap, Pixels};
pub use self::list::{FontList, LoadedFont};
pub use self::shape::covered;

/// The side of the square glyph atlas at the start, in texels.
const ATLAS_SIZE: u32 = 1024;

/// The side of the atlas for glyphs with colours at the start, in texels.
const COLOR_ATLAS_SIZE: u32 = 512;

/// A picture goes into that atlas in strips of so many rows, and only those that show,
/// so that one can be as high as it wants.
const STRIP: u32 = 256;
/// How many frames without a picture come before the atlas is small again.
const REST: u32 = 200;

/// One quad as both vertex shaders read it: three vectors of four floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    /// The left edge, the top edge, the width and the height, in pixels.
    pub rect: [f32; 4],
    /// The colour of a rectangle or the tint of a glyph: red, green, blue
    /// and straight alpha, from zero to one.
    pub color: [f32; 4],
    /// Where the glyph lies in the atlas: left, top, width and height in
    /// texels. A height below zero, whose size counts, means a glyph with the
    /// colours that the second atlas holds. A width of zero draws a filled
    /// rectangle, and one below zero a part of a rectangle with round corners,
    /// which the four numbers then tell of as [`shape`] packs them.
    pub atlas: [f32; 4],
}

impl Instance {
    /// The part of the instance inside `edges`; `None` when nothing of it is.
    /// The part of a glyph takes the same part of its texels, one for each
    /// pixel, because both lie on whole pixels.
    fn cut(self, edges: Option<&Edges>) -> Option<Self> {
        let Some(edges) = edges else {
            return Some(self);
        };
        let [x, y, width, height] = self.rect;
        let left = x.max(edges.left);
        let top = y.max(edges.top);
        let width = (x + width).min(edges.right) - left;
        let height = (y + height).min(edges.bottom) - top;
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let rect = [left, top, width, height];
        let [column, row, texels, kind] = self.atlas;
        let atlas = if texels > 0.0 {
            [
                column + left - x,
                row + top - y,
                width,
                height.copysign(kind),
            ]
        } else if texels < 0.0 {
            Shape::from(self.atlas).cut(self.rect, rect).into()
        } else {
            self.atlas
        };
        Some(Self {
            rect,
            atlas,
            ..self
        })
    }
}

/// A font, by the number that the fonts of the window gave it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face(pub u16);

/// A glyph of a font at its place right of and above an origin on the
/// baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacedGlyph {
    /// Its number in the font; zero for the box that stands for a character
    /// the font lacks.
    pub index: u16,
    /// How far right of the origin it stands.
    pub x: f32,
    /// How far above the baseline it stands.
    pub y: f32,
}

/// A text set in a font, in em.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapedText {
    /// Its glyphs, from its start on.
    pub glyphs: Vec<PlacedGlyph>,
    /// How far the text reaches.
    pub advance: f32,
}

/// The fonts of a renderer, as its system provides them.
pub trait Fonts {
    /// The font that a window uses for `font`, which is asked for only once a frame
    /// shows it. Another font has another number; one that has no such cut stands
    /// for itself.
    fn face(&mut self, font: FontUse) -> Face;

    /// The number of the glyph for `character` in the font `face` and how far
    /// it reaches, in em. When the font lacks the character, that is zero and
    /// the glyph the box that stands for it.
    fn glyph(&mut self, face: Face, character: char) -> (u16, f32);

    /// The font in which the system shows the cluster `text`, when that is
    /// not to be the font it is set in: `in_color` the one with the emoji, if
    /// that has it. `None` when no font has it.
    fn substitute(&mut self, text: &str, in_color: bool) -> Option<Face>;

    /// The font for `character`, one of those that mean what a font wants, when that
    /// it is set in lacks it: an installed one that is made for the signs of
    /// prompts. `None` when none has it.
    fn sign(&mut self, character: char) -> Option<Face>;

    /// Sets `text` in the font `face`, with the ligatures and the places for
    /// marks that the font has. What the font lacks is left out and takes no
    /// room. `None` when the system fails to set it.
    fn shape(&mut self, face: Face, text: &str) -> Option<ShapedText>;

    /// Rasterises `glyphs` of the font `face` at `size` pixels into one
    /// bitmap. Their places are in pixels, too, from a whole pixel on.
    /// `in_color` asks for the colours of their own that the font has for
    /// them. `None` for glyphs without ink, such as a space, and for those that
    /// the system fails to draw, which it tells on standard error: a letter that
    /// lacks is less than a window that shows nothing new any more.
    fn rasterize(
        &mut self,
        face: Face,
        size: f32,
        glyphs: &[PlacedGlyph],
        in_color: bool,
    ) -> Option<GlyphBitmap>;
}

/// The two textures of a renderer that hold the glyphs, one for each kind of
/// pixels.
pub trait GlyphTextures {
    /// The error of the system.
    type Error;

    /// Makes the texture for `pixels` a square with sides of `side` texels,
    /// whatever it held.
    ///
    /// # Errors
    ///
    /// If the system gives no such texture; the one before then stays.
    fn resize(&mut self, pixels: Pixels, side: u32) -> Result<(), Self::Error>;

    /// Puts `bitmap` into the texture for its pixels, with its top left corner
    /// at the texel (`x`, `y`).
    ///
    /// # Errors
    ///
    /// If the system does not take it.
    fn upload(&mut self, x: u32, y: u32, bitmap: &GlyphBitmap) -> Result<(), Self::Error>;
}

/// Where a bitmap lies in its atlas and how it sits on its baseline origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    pixels: Pixels,
}

impl Entry {
    /// `bitmap`, which lies at the texel (`x`, `y`).
    const fn of(bitmap: &GlyphBitmap, x: u32, y: u32) -> Self {
        Self {
            x,
            y,
            width: bitmap.width,
            height: bitmap.height,
            left: bitmap.left,
            top: bitmap.top,
            pixels: bitmap.pixels,
        }
    }

    /// The instance that draws the bitmap in `color`, its origin at the whole
    /// pixel `left` on `baseline`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "glyph offsets and sizes and atlas places are small"
    )]
    fn instance(&self, left: f32, baseline: f32, color: Color) -> Instance {
        let (width, height) = (self.width as f32, self.height as f32);
        Instance {
            rect: [
                left + self.left as f32,
                baseline.round() + self.top as f32,
                width,
                height,
            ],
            color: color.to_f32(),
            atlas: [
                self.x as f32,
                self.y as f32,
                width,
                match self.pixels {
                    Pixels::Coverage => height,
                    Pixels::Color => -height,
                },
            ],
        }
    }
}

/// The whole pixels at which a layer is cut off.
#[derive(Clone, Copy)]
struct Edges {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl From<&Rect> for Edges {
    fn from(clip: &Rect) -> Self {
        Self {
            left: clip.x.round(),
            top: clip.y.round(),
            right: (clip.x + clip.width).round(),
            bottom: (clip.y + clip.height).round(),
        }
    }
}

/// The quads and glyphs of a frame that are drawn together.
#[derive(Clone, Copy)]
struct Part<'a> {
    /// Its font, by the number that [`Looks`] gave it.
    font: usize,
    has_ligatures: bool,
    edges: Option<Edges>,
    quads: &'a [Quad],
    glyphs: &'a [Glyph],
    icons: &'a [Mark],
    prints: &'a [Print],
}

impl<'a> Part<'a> {
    /// The part that `layer` is, in the font with the number `font`.
    fn of(layer: &'a Layer, font: usize) -> Self {
        Self {
            font,
            has_ligatures: layer.has_ligatures,
            edges: layer.clip.as_ref().map(Edges::from),
            quads: &layer.quads,
            glyphs: &layer.glyphs,
            icons: &layer.icons,
            prints: &layer.prints,
        }
    }
}

/// What became of a look that was not in its atlas yet.
enum Placed {
    /// It lies there now, or has no ink (`None`).
    Entry(Option<Entry>),
    /// The atlas for these pixels has no room left for it.
    Full(Pixels),
}

/// The glyphs of a window: how each character looks and which bitmap lies where in
/// the two atlases, whose textures belong to the renderer. The atlases begin again
/// from empty when one of them is full or when a font or its size changes. One
/// grows when the glyphs of a single frame do not fit, and is small again after
/// such a change. That with the colours holds pictures as well, and is small again
/// some time after the last of them.
#[derive(Debug, Default)]
pub struct GlyphAtlas {
    looks: Looks,
    /// The parts of each icon at its size, with their places.
    icons: HashMap<(Icon, u32), Vec<(Tint, Entry)>>,
    /// The strips of each picture, by its number and theirs, and how many frames had
    /// none since the last one.
    prints: HashMap<(u64, u32), Entry>,
    without: u32,
    /// The atlas of the glyphs that take the colour of the text, without a
    /// texture before the first frame.
    coverage: Atlas,
    /// That of the glyphs with colours, without one before the first of them.
    color: Atlas,
    /// How often they began.
    beginnings: u64,
}

impl GlyphAtlas {
    /// Empty atlases.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Fills `instances` with those that draw `frame` in `viewport`: the quads
    /// and then the glyphs of each of its layers, of the frame itself and of
    /// its overlay, each set in the font of its layer and cut off at its
    /// edges. A glyph that is in no atlas yet is rasterised by `fonts` and goes
    /// into one of the `textures`, which get their sizes here, too.
    ///
    /// What was in the list is gone. Its memory serves again, because the
    /// system would give a new one page by page for every frame, which took up
    /// to 30 % of the time of all this.
    ///
    /// When an atlas fills up, both are emptied of the glyphs of other frames,
    /// or it grows when there are none, and every glyph of the frame is placed
    /// again, so that no instance points to texels that a later glyph of the
    /// same frame overwrote. Glyphs that the largest atlas has no room for are
    /// left out.
    ///
    /// # Errors
    ///
    /// If a texture does not take a glyph.
    pub fn instances<T: GlyphTextures>(
        &mut self,
        frame: &Frame,
        viewport: &Viewport,
        fonts: &mut impl Fonts,
        textures: &mut T,
        instances: &mut Vec<Instance>,
    ) -> Result<(), T::Error> {
        instances.clear();
        if self.looks.prepare(viewport, fonts) || self.coverage.side == 0 {
            let colors = self.color.side.min(COLOR_ATLAS_SIZE);
            self.begin([ATLAS_SIZE, colors], textures)?;
        }
        let mut parts = Vec::with_capacity(frame.layers.len() + 2);
        for layer in &frame.layers {
            let font = self.looks.font(layer.font, layer.size, viewport, fonts);
            parts.push(Part::of(layer, font));
        }
        parts.push(Part {
            font: self.looks.font(FontUse::INTERFACE, None, viewport, fonts),
            has_ligatures: false,
            edges: None,
            quads: &frame.quads,
            glyphs: &frame.glyphs,
            icons: &frame.icons,
            prints: &frame.prints,
        });
        self.follow_prints(&parts, textures)?;
        let Layer { font, size, .. } = frame.overlay;
        let font = self.looks.font(font, size, viewport, fonts);
        parts.push(Part::of(&frame.overlay, font));
        let count = parts
            .iter()
            .map(|part| part.quads.len() + part.glyphs.len() + 3 * part.icons.len());
        instances.reserve(count.sum());
        let mut has_others = !(self.coverage.is_empty() && self.color.is_empty());
        let look = viewport.appearance;
        while let Some(full) = self.add(&parts, look, has_others, instances, fonts, textures)? {
            if !has_others {
                let side = self.atlas(full).side * 2;
                textures.resize(full, side)?;
                *self.atlas(full) = Atlas::new(side);
            }
            has_others = false;
            self.begin([self.coverage.side, self.color.side], textures)?;
            instances.clear();
        }
        Ok(())
    }

    /// Forgets both textures, because the renderer draws with another graphics
    /// device from now on. The next frame gives it new ones, places its glyphs
    /// there and counts as changed as a whole; how each character looks stays
    /// known.
    pub fn forget_textures(&mut self) {
        self.coverage = Atlas::default();
        self.color = Atlas::default();
    }

    /// What `instances`, the last ones, show over `background` in a window of
    /// `size` pixels, to find out what changes with the next ones.
    #[must_use]
    pub fn bands(&self, background: Color, instances: &[Instance], size: (u32, u32)) -> FrameBands {
        FrameBands::of(background, instances, size, self.beginnings)
    }

    /// Adds to `instances` those of `parts`. When an atlas is full on the way
    /// that can have room again, because glyphs of other frames lie in it
    /// (`has_others`) or because it can grow, it stops there and returns which
    /// one.
    fn add<T: GlyphTextures>(
        &mut self,
        parts: &[Part<'_>],
        appearance: Appearance,
        has_others: bool,
        instances: &mut Vec<Instance>,
        fonts: &mut impl Fonts,
        textures: &mut T,
    ) -> Result<Option<Pixels>, T::Error> {
        let mut shown = Vec::new();
        for part in parts {
            let edges = part.edges.as_ref();
            for quad in part.quads {
                shape::instances(quad, |instance| instances.extend(instance.cut(edges)));
            }
            let mut rest = part.glyphs;
            while !rest.is_empty() {
                let count = self.looks.show(part, rest, fonts, &mut shown);
                rest = &rest[count..];
                for glyph in &shown {
                    let left = glyph.x.floor();
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "a fraction times four is from zero to three"
                    )]
                    let quarter = (((glyph.x - left) * 4.0).floor() as usize).min(3);
                    let entry = match self.looks.get(glyph.look).places[quarter] {
                        Some(entry) => entry,
                        None => match self.place(glyph.look, quarter, fonts, textures)? {
                            Placed::Entry(entry) => entry,
                            Placed::Full(pixels)
                                if has_others || self.atlas(pixels).side < LARGEST_ATLAS =>
                            {
                                return Ok(Some(pixels));
                            }
                            Placed::Full(_) => None,
                        },
                    };
                    instances.extend(entry.and_then(|entry| {
                        let instance = entry.instance(left, glyph.baseline, glyph.color);
                        instance.cut(edges)
                    }));
                }
            }
            for mark in part.icons {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "an icon is small"
                )]
                let key = (mark.icon, mark.size.round().max(0.0) as u32);
                if !self.icons.contains_key(&key)
                    && !self.place_icon(key, textures)?
                    && (has_others || self.coverage.side < LARGEST_ATLAS)
                {
                    return Ok(Some(Pixels::Coverage));
                }
                for (tint, entry) in self.icons.get(&key).into_iter().flatten() {
                    let color = tint.color(appearance, mark.color);
                    let instance = entry.instance(mark.x.round(), mark.y, color);
                    instances.extend(instance.cut(edges));
                }
            }
            for print in part.prints {
                if !self.add_print(print, edges, instances, textures)?
                    && (has_others || self.color.side < LARGEST_ATLAS)
                {
                    return Ok(Some(Pixels::Color));
                }
            }
        }
        Ok(None)
    }

    /// Adds to `instances` the strips of `print` that show, after giving each a place
    /// in the atlas; returns whether there was room for all of them.
    fn add_print<T: GlyphTextures>(
        &mut self,
        print: &Print,
        edges: Option<&Edges>,
        instances: &mut Vec<Instance>,
        textures: &mut T,
    ) -> Result<bool, T::Error> {
        let bitmap = &print.bitmap;
        let white = Color::rgb(255, 255, 255);
        let row = 4 * bitmap.width as usize;
        let mut has_room = true;
        for (number, data) in (0..).zip(bitmap.data.chunks(row * STRIP as usize)) {
            let from = number * STRIP;
            let height = STRIP.min(bitmap.height - from);
            #[expect(clippy::cast_precision_loss, reason = "pixels of a picture")]
            let top = print.y.round() + from as f32;
            // What does not show needs no place.
            #[expect(clippy::cast_precision_loss, reason = "pixels of a strip")]
            let is_out = |edges: &Edges| top + height as f32 <= edges.top || top >= edges.bottom;
            if edges.is_some_and(is_out) {
                continue;
            }
            let key = (bitmap.number, number);
            let entry = match self.prints.get(&key) {
                Some(entry) => *entry,
                None => {
                    if self.color.side == 0 {
                        textures.resize(Pixels::Color, COLOR_ATLAS_SIZE)?;
                        self.color = Atlas::new(COLOR_ATLAS_SIZE);
                    }
                    let Some((x, y)) = self.color.allocate(bitmap.width, height) else {
                        has_room = false;
                        continue;
                    };
                    let strip = GlyphBitmap {
                        left: 0,
                        top: 0,
                        width: bitmap.width,
                        height,
                        pixels: Pixels::Color,
                        data: data.to_vec(),
                    };
                    textures.upload(x, y, &strip)?;
                    let entry = Entry::of(&strip, x, y);
                    self.prints.insert(key, entry);
                    entry
                }
            };
            let instance = entry.instance(print.x.round(), top, white);
            instances.extend(instance.cut(edges));
        }
        Ok(has_room)
    }

    /// Counts the frames without a picture, and has the atlas with the colours small
    /// again some time after the last one, because pictures take much of it.
    fn follow_prints<T: GlyphTextures>(
        &mut self,
        parts: &[Part<'_>],
        textures: &mut T,
    ) -> Result<(), T::Error> {
        if self.prints.is_empty() || parts.iter().any(|part| !part.prints.is_empty()) {
            self.without = 0;
            return Ok(());
        }
        self.without += 1;
        if self.without < REST {
            return Ok(());
        }
        let side = self.color.side.min(COLOR_ATLAS_SIZE);
        self.begin([self.coverage.side, side], textures)
    }

    /// Draws the parts of an icon at its size and gives them free places in the
    /// atlas; returns whether there was room.
    fn place_icon<T: GlyphTextures>(
        &mut self,
        (icon, side): (Icon, u32),
        textures: &mut T,
    ) -> Result<bool, T::Error> {
        let mut parts = Vec::new();
        let bitmaps: Vec<_> = match icon {
            Icon::Cell(sign) => vec![(Tint::Given, sign.rasterize())],
            Icon::Logo => icons::logo(side),
            _ => {
                let own = icon.parts().into_iter();
                own.map(|part| (part.tint, icons::rasterize(&part.shapes, side)))
                    .collect()
            }
        };
        for (tint, bitmap) in bitmaps {
            let Some(bitmap) = bitmap else {
                continue;
            };
            let Some((x, y)) = self.coverage.allocate(bitmap.width, bitmap.height) else {
                return Ok(false);
            };
            textures.upload(x, y, &bitmap)?;
            parts.push((tint, Entry::of(&bitmap, x, y)));
        }
        self.icons.insert((icon, side), parts);
        Ok(true)
    }

    /// The atlas for `pixels`.
    const fn atlas(&mut self, pixels: Pixels) -> &mut Atlas {
        match pixels {
            Pixels::Coverage => &mut self.coverage,
            Pixels::Color => &mut self.color,
        }
    }

    /// Empties both atlases, whose textures have sides of `sides` texels then;
    /// the texels of one that keeps its size are overwritten as new glyphs
    /// come.
    fn begin<T: GlyphTextures>(
        &mut self,
        sides: [u32; 2],
        textures: &mut T,
    ) -> Result<(), T::Error> {
        self.beginnings += 1;
        self.looks.forget_places();
        self.icons.clear();
        self.prints.clear();
        self.without = 0;
        for (pixels, side) in [Pixels::Coverage, Pixels::Color].into_iter().zip(sides) {
            if self.atlas(pixels).side != side {
                textures.resize(pixels, side)?;
            }
            *self.atlas(pixels) = Atlas::new(side);
        }
        Ok(())
    }

    /// Rasterises look `number` at position `quarter` between two pixels and
    /// gives it a free place in the atlas for it.
    fn place<T: GlyphTextures>(
        &mut self,
        number: usize,
        quarter: usize,
        fonts: &mut impl Fonts,
        textures: &mut T,
    ) -> Result<Placed, T::Error> {
        let look = self.looks.get(number);
        #[expect(clippy::cast_precision_loss, reason = "from zero to three")]
        let offset = quarter as f32 / 4.0;
        let glyphs = look.glyphs.iter().map(|glyph| PlacedGlyph {
            x: glyph.x + offset,
            ..*glyph
        });
        let glyphs: Vec<_> = glyphs.collect();
        let bitmap = fonts.rasterize(look.face, look.size, &glyphs, look.in_color);
        let mut entry = None;
        if let Some(bitmap) = bitmap {
            if bitmap.pixels == Pixels::Color && self.color.side == 0 {
                textures.resize(Pixels::Color, COLOR_ATLAS_SIZE)?;
                self.color = Atlas::new(COLOR_ATLAS_SIZE);
            }
            let atlas = self.atlas(bitmap.pixels);
            let Some((x, y)) = atlas.allocate(bitmap.width, bitmap.height) else {
                return Ok(Placed::Full(bitmap.pixels));
            };
            textures.upload(x, y, &bitmap)?;
            entry = Some(Entry::of(&bitmap, x, y));
        }
        self.looks.keep(number, quarter, entry);
        Ok(Placed::Entry(entry))
    }
}

#[cfg(test)]
mod tests;
