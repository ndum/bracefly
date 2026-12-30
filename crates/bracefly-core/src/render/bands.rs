//! Which parts of a frame changed since the last one.

use super::Instance;
use crate::frame::Color;

/// The height of the horizontal bands that tell which parts of a frame changed,
/// in pixels.
pub const BAND_HEIGHT: u32 = 32;

/// Numbers without a pattern for the hashes: the first 64 bits after the
/// point of the square roots of the first seven primes.
const KEYS: [u64; 7] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
];

/// The content of a frame in horizontal bands of [`BAND_HEIGHT`] pixels, as
/// hashes: each band covers the background and every instance that reaches into
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameBands {
    size: (u32, u32),
    /// How often the atlases had begun: a place in them then held something
    /// else.
    beginnings: u64,
    hashes: Vec<u64>,
}

impl FrameBands {
    /// The bands of the frame that `instances` draw over `background` in a
    /// window of `size` pixels, with glyphs from the atlases that have begun
    /// `beginnings` times.
    pub(super) fn of(
        background: Color,
        instances: &[Instance],
        size: (u32, u32),
        beginnings: u64,
    ) -> Self {
        let count = size.1.div_ceil(BAND_HEIGHT).max(1) as usize;
        let mut hashes = vec![hash(background.to_f32(), 0); count];
        #[expect(clippy::cast_precision_loss, reason = "a band height is small")]
        let band = BAND_HEIGHT as f32;
        for instance in instances {
            let shown = hash(instance.rect, 0) ^ hash(instance.color, 2) ^ hash(instance.atlas, 4);
            let [_, top, _, height] = instance.rect;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped band indices of a window"
            )]
            let (first, last) = (
                (top.max(0.0) / band).floor() as usize,
                ((top + height).max(0.0) / band).ceil() as usize,
            );
            for band in hashes.iter_mut().take(last).skip(first) {
                // The order counts: an instance covers those before it.
                *band = mixed(*band ^ shown, KEYS[6]);
            }
        }
        Self {
            size,
            beginnings,
            hashes,
        }
    }

    /// The rows of the bands that differ from `previous`, as spans from a
    /// first row to the row after the last, neighbouring bands joined: empty
    /// when nothing changed, `None` when the window changed its size or the
    /// atlases began again, so that everything counts as changed.
    #[must_use]
    pub fn changed_rows(&self, previous: &Self) -> Option<Vec<(u32, u32)>> {
        if (self.size, self.beginnings) != (previous.size, previous.beginnings) {
            return None;
        }
        let mut spans: Vec<(u32, u32)> = Vec::new();
        for (index, (old, new)) in previous.hashes.iter().zip(&self.hashes).enumerate() {
            if old == new {
                continue;
            }
            let top = u32::try_from(index).ok()?.checked_mul(BAND_HEIGHT)?;
            let bottom = (top + BAND_HEIGHT).min(self.size.1);
            match spans.last_mut() {
                Some(last) if last.1 == top => last.1 = bottom,
                _ => spans.push((top, bottom)),
            }
        }
        Some(spans)
    }
}

/// The hash of `values` with the two of the [`KEYS`] from `key` on.
fn hash(values: [f32; 4], key: usize) -> u64 {
    let [a, b, c, d] = values.map(|value| u64::from(value.to_bits()));
    mixed((a << 32 | b) ^ KEYS[key], (c << 32 | d) ^ KEYS[key + 1])
}

/// The two halves of the product of `a` and `b`, one over the other, in which
/// every bit depends on all of both. Fast hashes such as wyhash mix so. With
/// that of the standard library, comparing two frames often took longer than
/// making one.
fn mixed(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    #[expect(clippy::cast_possible_truncation, reason = "one half of the product")]
    let low = product as u64;
    low ^ (product >> 64) as u64
}

#[cfg(test)]
mod tests {
    use super::{FrameBands, hash};
    use crate::frame::Color;
    use crate::render::Instance;

    #[test]
    fn every_bit_of_the_values_counts() {
        let values = [1.0_f32, 2.0, 3.0, 4.0];
        let mut hashes = vec![hash(values, 0)];
        for bit in 0..128 {
            let mut other = values;
            let value = &mut other[bit / 32];
            *value = f32::from_bits(value.to_bits() ^ 1 << (bit % 32));
            hashes.push(hash(other, 0));
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 129);
    }

    #[test]
    fn every_value_of_an_instance_counts_and_so_does_the_order() {
        let one = Instance {
            rect: [1.0, 2.0, 3.0, 4.0],
            color: [0.25, 0.5, 0.75, 1.0],
            atlas: [5.0, 6.0, 7.0, 8.0],
        };
        let mut frames = vec![vec![], vec![one], vec![one, one]];
        for place in 0..12 {
            let mut other = one;
            let groups = [&mut other.rect, &mut other.color, &mut other.atlas];
            let value = &mut groups[place / 4][place % 4];
            *value = value.next_up();
            frames.extend([vec![other], vec![one, other], vec![other, one]]);
        }
        let bands = frames
            .iter()
            .map(|frame| FrameBands::of(Color::default(), frame, (200, 32), 1));
        let bands: Vec<_> = bands.collect();
        for (index, one) in bands.iter().enumerate() {
            assert!(!bands[..index].contains(one), "{:?}", frames[index]);
        }
    }

    #[test]
    fn bands_tell_which_rows_changed() {
        let size = (200, 100);
        let quad = |y: f32| Instance {
            rect: [0.0, y, 10.0, 10.0],
            ..Instance::default()
        };
        let background = Color::rgb(0, 0, 0);
        let first = FrameBands::of(background, &[quad(0.0), quad(70.0)], size, 1);
        let same = FrameBands::of(background, &[quad(0.0), quad(70.0)], size, 1);
        assert_eq!(same.changed_rows(&first), Some(vec![]));
        // The quad at 70 moves to 40: bands 1 and 2 change and join; the last
        // band ends with the window.
        let moved = FrameBands::of(background, &[quad(0.0), quad(40.0)], size, 1);
        assert_eq!(moved.changed_rows(&first), Some(vec![(32, 96)]));
        let low = FrameBands::of(background, &[quad(0.0), quad(95.0)], size, 1);
        assert_eq!(low.changed_rows(&same), Some(vec![(64, 100)]));
        // A new background changes every band; a new size tells nothing.
        let dark = FrameBands::of(Color::rgb(9, 9, 9), &[quad(0.0), quad(70.0)], size, 1);
        assert_eq!(dark.changed_rows(&first), Some(vec![(0, 100)]));
        let wider = FrameBands::of(background, &[quad(0.0), quad(70.0)], (300, 100), 1);
        assert_eq!(wider.changed_rows(&first), None);
        // So does the same place in an atlas that began again.
        let again = FrameBands::of(background, &[quad(0.0), quad(70.0)], size, 2);
        assert_eq!(again.changed_rows(&first), None);
    }
}
