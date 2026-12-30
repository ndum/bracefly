//! The bookkeeping of the glyph atlases: which place of a texture is free. The
//! textures themselves belong to the renderers.

/// The side up to which an atlas grows for the glyphs of one frame, as with a
/// large font in a large window.
pub const LARGEST_ATLAS: u32 = 4096;

/// The free room of a square texture, which is filled shelf by shelf with a
/// texel of space around each bitmap.
#[derive(Debug, Default)]
pub(super) struct Atlas {
    /// The side of the texture; zero as long as there is none.
    pub(super) side: u32,
    next_x: u32,
    next_y: u32,
    shelf: u32,
}

impl Atlas {
    /// An empty texture with sides of `side` texels.
    pub(super) const fn new(side: u32) -> Self {
        Self {
            side,
            next_x: 0,
            next_y: 0,
            shelf: 0,
        }
    }

    /// Whether nothing lies in it.
    pub(super) const fn is_empty(&self) -> bool {
        self.next_x == 0 && self.next_y == 0
    }

    /// A free place for a bitmap of `width` by `height`, with a texel of space
    /// around it, or `None` when the atlas is full.
    pub(super) fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width + 1 > self.side || height + 1 > self.side {
            return None;
        }
        if self.next_x + width + 1 > self.side {
            self.next_x = 0;
            self.next_y += self.shelf;
            self.shelf = 0;
        }
        if self.next_y + height + 1 > self.side {
            return None;
        }
        let place = (self.next_x, self.next_y);
        self.next_x += width + 1;
        self.shelf = self.shelf.max(height + 1);
        Some(place)
    }
}
