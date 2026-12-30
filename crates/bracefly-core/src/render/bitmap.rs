//! The pictures of glyphs that the systems rasterise.

/// What the pixels of a bitmap hold, each kind in an atlas of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// How much of each pixel the glyph covers, in one byte. The glyph takes
    /// the colour of the text.
    Coverage,
    /// Red, green, blue and straight alpha, a byte each, for a glyph with
    /// colours of its own such as an emoji.
    Color,
}

impl Pixels {
    /// The bytes of a pixel.
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Coverage => 1,
            Self::Color => 4,
        }
    }
}

/// The bitmap of one or more glyphs, placed relative to the baseline origin it
/// was rasterised at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphBitmap {
    /// The left edge, in pixels right of the origin.
    pub left: i32,
    /// The top edge, in pixels below the origin; negative above it.
    pub top: i32,
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// What its pixels hold.
    pub pixels: Pixels,
    /// The pixels, in rows of `width` from the top.
    pub data: Vec<u8>,
}

impl GlyphBitmap {
    /// One bitmap in colours of `layers`, each a coverage that is filled with
    /// a colour (red, green, blue and straight alpha, from zero to one) and
    /// lies over the ones before it; `None` without a pixel.
    #[must_use]
    pub fn from_layers(layers: &[(Self, [f32; 4])]) -> Option<Self> {
        let edges = layers.iter().map(|(layer, _)| {
            let right = layer.left.saturating_add_unsigned(layer.width);
            let bottom = layer.top.saturating_add_unsigned(layer.height);
            [layer.left, layer.top, right, bottom]
        });
        let [left, top, right, bottom] = edges.reduce(|one, two| {
            [
                one[0].min(two[0]),
                one[1].min(two[1]),
                one[2].max(two[2]),
                one[3].max(two[3]),
            ]
        })?;
        let (width, height) = (right.abs_diff(left), bottom.abs_diff(top));
        if width == 0 || height == 0 {
            return None;
        }
        // Premultiplied while the layers are laid over each other.
        let mut sum = vec![[0.0_f32; 4]; width as usize * height as usize];
        for (layer, [red, green, blue, alpha]) in layers {
            let column = layer.left.abs_diff(left) as usize;
            let row = layer.top.abs_diff(top) as usize;
            let rows = sum.chunks_exact_mut(width as usize).skip(row);
            let sources = layer.data.chunks_exact((layer.width as usize).max(1));
            for (target, source) in rows.zip(sources) {
                for (pixel, coverage) in target[column..].iter_mut().zip(source) {
                    let alpha = alpha * f32::from(*coverage) / 255.0;
                    for (below, over) in pixel.iter_mut().zip([*red, *green, *blue, 1.0]) {
                        *below = *below * (1.0 - alpha) + over * alpha;
                    }
                }
            }
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a part of one as a byte"
        )]
        let byte = |part: f32| (part * 255.0).round() as u8;
        let data = sum.iter().flat_map(|&[red, green, blue, alpha]| {
            let straight = |part: f32| if alpha > 0.0 { part / alpha } else { 0.0 };
            [straight(red), straight(green), straight(blue), alpha].map(byte)
        });
        Some(Self {
            left,
            top,
            width,
            height,
            pixels: Pixels::Color,
            data: data.collect(),
        })
    }

    /// Turns the colours of `data`, which are multiplied by their alpha, as
    /// Core Graphics draws them, into those of [`Pixels::Color`].
    pub fn make_straight(data: &mut [u8]) {
        for [red, green, blue, alpha] in data.as_chunks_mut::<4>().0 {
            let whole = u16::from(*alpha).max(1);
            for part in [red, green, blue] {
                let straight = (u16::from(*part) * 255 + whole / 2) / whole;
                *part = u8::try_from(straight).unwrap_or(u8::MAX);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GlyphBitmap, Pixels};

    fn layer(place: [i32; 2], size: [u32; 2], data: &[u8]) -> GlyphBitmap {
        GlyphBitmap {
            left: place[0],
            top: place[1],
            width: size[0],
            height: size[1],
            pixels: Pixels::Coverage,
            data: data.to_vec(),
        }
    }

    #[test]
    fn layers_lie_over_each_other_in_one_bitmap() {
        // A red pair of pixels, the second half covered, and a blue one that
        // lies under it to the right and over its second pixel.
        let red = layer([-1, -2], [2, 1], &[255, 128]);
        let blue = layer([0, -2], [1, 2], &[128, 255]);
        let layers = [
            (red.clone(), [1.0, 0.0, 0.0, 1.0]),
            (blue, [0.0, 0.0, 1.0, 1.0]),
        ];
        let bitmap = GlyphBitmap::from_layers(&layers).expect("pixels");
        assert_eq!((bitmap.left, bitmap.top), (-1, -2));
        assert_eq!((bitmap.width, bitmap.height), (2, 2));
        assert_eq!(bitmap.pixels, Pixels::Color);
        let pixels = bitmap.data.as_chunks::<4>().0;
        // Half of blue over half of red covers three quarters, two thirds of
        // that in blue; where nothing lies all is zero.
        assert_eq!(
            pixels,
            [
                [255, 0, 0, 255],
                [85, 0, 170, 192],
                [0; 4],
                [0, 0, 255, 255]
            ]
        );
        // A colour can let the ones below through.
        let glass = [0.0, 1.0, 0.0, 0.2];
        let bitmap = GlyphBitmap::from_layers(&[(red, glass)]).expect("pixels");
        assert_eq!(bitmap.data, [0, 255, 0, 51, 0, 255, 0, 26]);
        // Without a layer, and with one that has no pixels.
        assert_eq!(GlyphBitmap::from_layers(&[]), None);
        let empty = layer([3, 3], [0, 0], &[]);
        assert_eq!(GlyphBitmap::from_layers(&[(empty, glass)]), None);
    }

    #[test]
    fn colours_come_out_of_their_alpha() {
        let mut data = [100, 50, 0, 200, 128, 0, 64, 128, 0, 0, 0, 0, 9, 8, 7, 255];
        GlyphBitmap::make_straight(&mut data);
        assert_eq!(
            data,
            [128, 64, 0, 200, 255, 0, 128, 128, 0, 0, 0, 0, 9, 8, 7, 255]
        );
        assert_eq!((Pixels::Coverage.bytes(), Pixels::Color.bytes()), (1, 4));
    }
}
