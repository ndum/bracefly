//! The signs that programs in a terminal draw boxes, bars and pointed ends
//! with. Those of a font leave gaps where a line is higher than its letters or
//! a cell has no whole number of pixels. These fill their cell exactly, so that
//! they join with those beside and below it.

use std::ops::Range;

use super::paths::{Point, draw, ellipse, fill};
use crate::render::{GlyphBitmap, Pixels};

/// A sign and the size of its cell, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellSign {
    character: char,
    width: u16,
    height: u16,
}

/// The arms of the signs from U+2500 to U+257F: the left, the upper, the right
/// and the lower one, each none (0), light (1), heavy (2) or double (3). Those
/// that are no such arms have dots.
const ARMS: &str = "\
    1010 2020 0101 0202 .... .... .... .... .... .... .... .... 0011 0021 0012 0022 \
    1001 2001 1002 2002 0110 0120 0210 0220 1100 2100 1200 2200 0111 0121 0211 0112 \
    0212 0221 0122 0222 1101 2101 1201 1102 1202 2201 2102 2202 1011 2011 1021 2021 \
    1012 2012 1022 2022 1110 2110 1120 2120 1210 2210 1220 2220 1111 2111 1121 2121 \
    1211 1112 1212 2211 1221 2112 1122 2221 2122 2212 1222 2222 .... .... .... .... \
    3030 0303 0031 0013 0033 3001 1003 3003 0130 0310 0330 3100 1300 3300 0131 0313 \
    0333 3101 1303 3303 3031 1013 3033 3130 1310 3330 3131 1313 3333 .... .... .... \
    .... .... .... .... 1000 0100 0010 0001 2000 0200 0020 0002 1020 0102 2010 0201";

/// The parts of the signs from U+2596 to U+259F: the upper left, the upper
/// right, the lower left and the lower right quarter, one bit for each.
const QUARTERS: [u8; 10] = [
    0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
];

/// The pixels of a cell, each with how much of it is covered.
struct Mask {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Mask {
    /// Covers the pixels in `columns` and `rows` with `part`; what lies outside
    /// of the cell is left out.
    fn paint(&mut self, columns: Range<i32>, rows: Range<i32>, part: u8) {
        let within = |range: Range<i32>, size: usize| {
            let place = |at: i32| usize::try_from(at).unwrap_or(0).min(size);
            place(range.start)..place(range.end)
        };
        let columns = within(columns, self.width);
        for row in within(rows, self.height) {
            let start = row * self.width;
            if !columns.is_empty() {
                self.data[start + columns.start..start + columns.end].fill(part);
            }
        }
    }
}

const ALL: u8 = u8::MAX;

/// The lines through the middle of a cell along one axis.
#[derive(Clone, Copy)]
struct Middle {
    /// Where the light line begins, and how thick it is.
    at: i32,
    thin: i32,
}

impl Middle {
    /// How far a line of `weight` reaches beyond the light one on each side.
    const fn beyond(self, weight: u8) -> i32 {
        match weight {
            2 => (self.thin + 1) / 2,
            3 => self.thin,
            _ => 0,
        }
    }

    /// The pixels that a line of `weight` covers, for a double one with its
    /// inside.
    const fn band(self, weight: u8) -> Range<i32> {
        let beyond = self.beyond(weight);
        self.at - beyond..self.at + self.thin + beyond
    }

    /// The inside of a double line.
    const fn inside(self) -> Range<i32> {
        self.at..self.at + self.thin
    }
}

impl CellSign {
    /// `character` in a cell of `width` by `height` pixels; `None` for one that
    /// a font has to show.
    pub(crate) fn new(character: char, width: f32, height: f32) -> Option<Self> {
        let is_drawn = matches!(
            character,
            '\u{2500}'..='\u{259F}'
                | '\u{E0B0}'..='\u{E0B4}'
                | '\u{E0B6}'
                | '\u{E0B8}'
                | '\u{E0BA}'
                | '\u{E0BC}'
                | '\u{E0BE}'
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the size of a cell, not below zero"
        )]
        let [width, height] = [width, height].map(|side| side.round() as u16);
        (is_drawn && width > 0 && height > 0).then_some(Self {
            character,
            width,
            height,
        })
    }

    /// Its pixels.
    pub(crate) fn rasterize(self) -> Option<GlyphBitmap> {
        let (width, height) = (i32::from(self.width), i32::from(self.height));
        let mut mask = Mask {
            width: usize::from(self.width),
            height: usize::from(self.height),
            data: vec![0; usize::from(self.width) * usize::from(self.height)],
        };
        match self.character {
            '\u{2500}'..='\u{257F}' => self.lines(&mut mask),
            '\u{2580}'..='\u{259F}' => self.blocks(&mut mask),
            _ => self.ends(&mut mask),
        }
        let is_seen = mask.data.iter().any(|part| *part > 0);
        is_seen.then(|| GlyphBitmap {
            left: 0,
            top: 0,
            width: width.unsigned_abs(),
            height: height.unsigned_abs(),
            pixels: Pixels::Coverage,
            data: mask.data,
        })
    }

    /// The middle lines from left to right and from top to bottom, the first
    /// one by its rows and the second one by its columns.
    fn middles(self) -> [Middle; 2] {
        let thin = ((i32::from(self.width) + 4) / 8).max(1);
        [self.height, self.width].map(|side| Middle {
            at: (i32::from(side) - thin) / 2,
            thin,
        })
    }

    /// The signs with lines.
    fn lines(self, mask: &mut Mask) {
        let [across, down] = self.middles();
        let index = self.character as usize - 0x2500;
        let arms = ARMS.split_ascii_whitespace().nth(index).unwrap_or("....");
        let weight = |at: usize| arms.as_bytes()[at].wrapping_sub(b'0');
        let sides = [i32::from(self.width), i32::from(self.height)];
        if arms != "...." {
            let arms = [0, 1, 2, 3].map(weight);
            let [left, up, right, bottom] = arms;
            // The outsides of the double lines, then their insides, and then
            // the others, which can go through them.
            for step in 0..3 {
                arm(
                    mask,
                    step,
                    [left, right],
                    [up, bottom],
                    [across, down],
                    sides[0],
                    false,
                );
                arm(
                    mask,
                    step,
                    [up, bottom],
                    [left, right],
                    [down, across],
                    sides[1],
                    true,
                );
            }
            return;
        }
        // Lines with gaps: how many parts, how heavy, and from top to bottom.
        let dashed = match index {
            0x04 | 0x05 => Some((3, index - 0x04, false)),
            0x06 | 0x07 => Some((3, index - 0x06, true)),
            0x08 | 0x09 => Some((4, index - 0x08, false)),
            0x0A | 0x0B => Some((4, index - 0x0A, true)),
            0x4C | 0x4D => Some((2, index - 0x4C, false)),
            0x4E | 0x4F => Some((2, index - 0x4E, true)),
            _ => None,
        };
        if let Some((count, heavier, is_down)) = dashed {
            let (middle, side) = if is_down {
                (down, sides[1])
            } else {
                (across, sides[0])
            };
            let band = middle.band(if heavier == 1 { 2 } else { 1 });
            let gap = (side / count / 3).max(1);
            for part in 0..count {
                let from = part * side / count + gap / 2;
                let along = from..(part + 1) * side / count - (gap - gap / 2);
                if is_down {
                    mask.paint(band.clone(), along, ALL);
                } else {
                    mask.paint(along, band.clone(), ALL);
                }
            }
            return;
        }
        // The round corners and the slanted lines.
        #[expect(clippy::cast_precision_loss, reason = "the size of a cell")]
        let [width, height] = sides.map(|side| side as f32);
        #[expect(clippy::cast_precision_loss, reason = "the size of a cell")]
        let [x, y] = [down, across].map(|middle| middle.at as f32 + middle.thin as f32 / 2.0);
        #[expect(clippy::cast_precision_loss, reason = "the size of a cell")]
        let half = across.thin as f32 / 2.0;
        // Beyond the edges, so that nothing ends inside of the cell.
        let (left, right, top, bottom) = (-2.0, width + 2.0, -2.0, height + 2.0);
        let corner = |to_x: f32, to_y: f32| {
            // Straight already where it leaves the cell.
            let radius = (width.min(height) / 2.0 - 1.5).max(0.0);
            let (sx, sy) = ((to_x - x).signum(), (to_y - y).signum());
            let center = [x + sx * radius, y + sy * radius];
            let turn = |part: u8| {
                let angle = f32::from(part) / 8.0 * std::f32::consts::FRAC_PI_2;
                let (sin, cos) = angle.sin_cos();
                [center[0] - sx * radius * sin, center[1] - sy * radius * cos]
            };
            let mut line = vec![[to_x, y]];
            line.extend((0..=8).map(turn));
            line.push([x, to_y]);
            line
        };
        let slope = width / height * 2.0;
        let rising = vec![[right - 2.0 + slope, top], [-slope, bottom]];
        let falling = vec![[-slope, top], [right - 2.0 + slope, bottom]];
        let lines = match index {
            0x6D => vec![corner(right, bottom)],
            0x6E => vec![corner(left, bottom)],
            0x6F => vec![corner(left, top)],
            0x70 => vec![corner(right, top)],
            0x71 => vec![rising],
            0x72 => vec![falling],
            _ => vec![rising, falling],
        };
        stroke(mask, &lines, half);
    }

    /// The signs that cover a part of the cell.
    fn blocks(self, mask: &mut Mask) {
        let (width, height) = (i32::from(self.width), i32::from(self.height));
        let eighths = |side: i32, count: i32| (side * count + 4) / 8;
        let index = i32::try_from(self.character as u32 - 0x2580).unwrap_or(0);
        let all = 0..width;
        match index {
            0x00 => mask.paint(all, 0..eighths(height, 4), ALL),
            0x01..=0x08 => mask.paint(all, height - eighths(height, index)..height, ALL),
            0x09..=0x0F => mask.paint(0..eighths(width, 16 - index), 0..height, ALL),
            0x10 => mask.paint(eighths(width, 4)..width, 0..height, ALL),
            0x11 => mask.paint(all, 0..height, 64),
            0x12 => mask.paint(all, 0..height, 128),
            0x13 => mask.paint(all, 0..height, 191),
            0x14 => mask.paint(all, 0..eighths(height, 1).max(1), ALL),
            0x15 => mask.paint(width - eighths(width, 1).max(1)..width, 0..height, ALL),
            _ => {
                let place = usize::try_from(index - 0x16).unwrap_or(0);
                let quarters = QUARTERS.get(place).copied().unwrap_or(0);
                let (x, y) = (eighths(width, 4), eighths(height, 4));
                let areas = [
                    (0..x, 0..y),
                    (x..width, 0..y),
                    (0..x, y..height),
                    (x..width, y..height),
                ];
                for (bit, (columns, rows)) in areas.into_iter().enumerate() {
                    if quarters >> (3 - bit) & 1 == 1 {
                        mask.paint(columns, rows, ALL);
                    }
                }
            }
        }
    }

    /// The pointed and the round ends that the prompts of some shells have.
    fn ends(self, mask: &mut Mask) {
        let [w, h] = [self.width, self.height].map(f32::from);
        let half = h / 2.0;
        let area: Vec<Point> = match self.character {
            '\u{E0B0}' => vec![[0.0, 0.0], [w, half], [0.0, h]],
            '\u{E0B2}' => vec![[w, 0.0], [0.0, half], [w, h]],
            '\u{E0B4}' => ellipse([0.0, half], [w, half]),
            '\u{E0B6}' => ellipse([w, half], [w, half]),
            '\u{E0B8}' => vec![[0.0, 0.0], [w, h], [0.0, h]],
            '\u{E0BA}' => vec![[w, 0.0], [w, h], [0.0, h]],
            '\u{E0BC}' => vec![[0.0, 0.0], [w, 0.0], [0.0, h]],
            '\u{E0BE}' => vec![[0.0, 0.0], [w, 0.0], [w, h]],
            other => {
                let (from, to) = if other == '\u{E0B1}' {
                    (0.0, w)
                } else {
                    (w, 0.0)
                };
                let [across, _] = self.middles();
                #[expect(clippy::cast_precision_loss, reason = "the size of a cell")]
                let thick = across.thin as f32 / 2.0;
                let line = vec![[from, 0.0], [to, half], [from, h]];
                stroke(mask, &[line], thick);
                return;
            }
        };
        cover(mask, &fill(&[area], [mask.width, mask.height]));
    }
}

/// Draws one step of the arms `own`, the first and the last one along an axis
/// of the length `side`: the outside of double lines, their inside, and the
/// other lines. `others` are the arms of the other axis; `lines` are the
/// middles of the own and of the other lines. `is_down` for the arms from top
/// to bottom.
fn arm(
    mask: &mut Mask,
    step: u8,
    own: [u8; 2],
    others: [u8; 2],
    [line, other]: [Middle; 2],
    side: i32,
    is_down: bool,
) {
    let crossing = others[0].max(others[1]);
    for (index, weight) in own.into_iter().enumerate() {
        if weight == 0 || (weight == 3) != (step < 2) {
            continue;
        }
        let (is_last, has_opposite) = (index == 1, own[1 - index] != 0);
        let band = other.band(crossing);
        // How far it goes towards the middle and beyond, as the place where the
        // first arm ends; the last one begins at the same place from the other
        // side.
        let reach = |near: i32, far: i32| if is_last { near..side } else { 0..far };
        let along = if crossing == 0 {
            // Two arms of one line meet in the middle.
            let middle = other.at + other.thin / 2;
            let far = if has_opposite {
                middle
            } else {
                other.at + other.thin
            };
            reach(if has_opposite { middle } else { other.at }, far)
        } else if step == 1 {
            // The inside is open towards another inside, and through a line
            // that crosses it.
            match (crossing, has_opposite) {
                (3, _) => reach(band.start + other.thin, band.end - other.thin),
                (_, true) => 0..side,
                (_, false) => reach(band.end, band.start),
            }
        } else if crossing == 3 && weight < 3 && !has_opposite && others[0] != 0 && others[1] != 0 {
            // It ends at the nearer one of two lines that go on.
            reach(band.end - other.thin, band.start + other.thin)
        } else {
            reach(band.start, band.end)
        };
        let (rows, part) = match step {
            0 => (line.band(3), ALL),
            1 => (line.inside(), 0),
            _ => (line.band(weight), ALL),
        };
        if is_down {
            mask.paint(rows, along, part);
        } else {
            mask.paint(along, rows, part);
        }
    }
}

/// Draws `lines`, each from point to point, that reach `half` pixels to both
/// sides.
fn stroke(mask: &mut Mask, lines: &[Vec<Point>], half: f32) {
    let sides = [mask.width, mask.height];
    let mut covered = vec![0.0; mask.width * mask.height];
    for ends in lines.iter().flat_map(|line| line.windows(2)) {
        draw(ends[0], ends[1], half, sides, &mut covered);
    }
    cover(mask, &covered);
}

/// Covers each pixel with its part of `covered`, from zero to one.
fn cover(mask: &mut Mask, covered: &[f32]) {
    for (pixel, part) in mask.data.iter_mut().zip(covered) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a part of one as a byte"
        )]
        let part = (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        *pixel = part;
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, ARMS, CellSign};

    /// The pixels of `character` in a cell of `width` by `height`, row by row.
    fn pixels(character: char, width: u16, height: u16) -> Vec<Vec<u8>> {
        let sign = CellSign::new(character, f32::from(width), f32::from(height));
        let bitmap = sign.expect("a sign").rasterize().expect("pixels");
        assert_eq!((bitmap.left, bitmap.top), (0, 0));
        assert_eq!((bitmap.width, bitmap.height), (width.into(), height.into()));
        let rows = bitmap.data.chunks(usize::from(width));
        rows.map(<[u8]>::to_vec).collect()
    }

    /// The same as a picture, with a sign for every pixel.
    fn picture(character: char, width: u16, height: u16) -> Vec<String> {
        let sign = |part: &u8| match part {
            0 => '.',
            255 => '#',
            _ => '+',
        };
        let rows = pixels(character, width, height);
        rows.iter()
            .map(|row| row.iter().map(sign).collect())
            .collect()
    }

    fn edges(rows: &[Vec<u8>]) -> [Vec<u8>; 4] {
        let column = |at: usize| rows.iter().map(|row| row[at]).collect();
        let last = rows[0].len() - 1;
        [
            column(0),
            rows[0].clone(),
            column(last),
            rows[rows.len() - 1].clone(),
        ]
    }

    #[test]
    fn what_a_cell_holds_goes_on_in_the_next_one() {
        let lines = ["1010", "2020", "3030", "0101", "0202", "0303"];
        let place = |arms: &str| ARMS.split(' ').position(|own| own == arms).expect("a line");
        let character = |index: usize| {
            let code = 0x2500 + u32::try_from(index).expect("small");
            char::from_u32(code).expect("a character")
        };
        for (width, height) in [(8, 16), (8, 20), (12, 30), (16, 33), (7, 15), (21, 40)] {
            let whole = lines.map(|arms| edges(&pixels(character(place(arms)), width, height)));
            for (index, arms) in ARMS.split(' ').enumerate() {
                if arms == "...." {
                    continue;
                }
                let own = edges(&pixels(character(index), width, height));
                for (side, weight) in arms.bytes().enumerate() {
                    let weight = usize::from(weight - b'0');
                    // The edge that a line of this weight has there.
                    let line = 3 * (side % 2) + weight.max(1) - 1;
                    let blank = vec![0; own[side].len()];
                    let expected = if weight == 0 {
                        &blank
                    } else {
                        &whole[line][side]
                    };
                    // What crosses can reach the edge only in small cells.
                    let is_same = &own[side] == expected;
                    assert!(
                        is_same,
                        "{} {arms} {side} {width}x{height}",
                        character(index)
                    );
                }
            }
            // The round corners join the same lines.
            for (index, sides) in [
                (0x6D, [2, 3]),
                (0x6E, [0, 3]),
                (0x6F, [0, 1]),
                (0x70, [2, 1]),
            ] {
                let own = edges(&pixels(character(index), width, height));
                for side in sides {
                    let line = &whole[3 * (side % 2)][side];
                    assert_eq!(&own[side], line, "{index:x} {side} {width}x{height}");
                }
            }
        }
    }

    #[test]
    fn corners_of_double_lines_have_an_inside() {
        assert_eq!(
            picture('\u{2554}', 9, 9),
            [
                ".........",
                ".........",
                ".........",
                "...######",
                "...#.....",
                "...#.####",
                "...#.#...",
                "...#.#...",
                "...#.#...",
            ]
        );
        assert_eq!(
            picture('\u{2563}', 9, 9),
            [
                "...#.#...",
                "...#.#...",
                "...#.#...",
                "####.#...",
                ".....#...",
                "####.#...",
                "...#.#...",
                "...#.#...",
                "...#.#...",
            ]
        );
        // One light line ends at the nearer double one, goes around a corner to
        // the further one, and goes through where it goes on.
        assert_eq!(picture('\u{2562}', 9, 9)[4], "####.#...");
        assert_eq!(picture('\u{2556}', 9, 9)[4], "######...");
        assert_eq!(picture('\u{2556}', 9, 9)[5], "...#.#...");
        assert_eq!(picture('\u{256B}', 9, 9)[4], "#########");
        assert_eq!(picture('\u{2564}', 9, 9)[4], ".........");
        assert_eq!(picture('\u{2564}', 9, 9)[6], "....#....");
    }

    #[test]
    fn lines_can_be_light_heavy_broken_and_half() {
        let row = |character: char| picture(character, 9, 9)[4].clone();
        assert_eq!(row('\u{2500}'), "#########");
        assert_eq!(
            picture('\u{2501}', 9, 9)[2..7]
                .concat()
                .matches('#')
                .count(),
            27
        );
        assert_eq!(row('\u{2504}').matches('#').count(), 6);
        assert_eq!(row('\u{2508}').matches('.').count(), 4);
        assert_eq!(row('\u{2574}'), "#####....");
        assert_eq!(row('\u{2576}'), "....#####");
        // A line that grows heavier in the middle.
        let half = picture('\u{257C}', 8, 8);
        assert_eq!((&half[3][..], &half[2][..]), ("########", "...#####"));
        // Slanted lines go from corner to corner.
        let slanted = pixels('\u{2571}', 8, 16);
        assert!(slanted[0][7] > 100 && slanted[15][0] > 100);
        assert!(slanted[0][0] == 0 && slanted[15][7] == 0);
    }

    #[test]
    fn blocks_cover_their_part_and_leave_no_gap() {
        let covered = |character: char, width: u16, height: u16| {
            let rows = pixels(character, width, height);
            rows.concat().iter().filter(|part| **part == ALL).count()
        };
        for (width, height) in [(8, 16), (9, 21), (13, 31)] {
            let all = usize::from(width) * usize::from(height);
            assert_eq!(covered('\u{2588}', width, height), all);
            for (one, other) in [
                // Halves and quarters that fill the cell together.
                ('\u{2580}', '\u{2584}'),
                ('\u{258C}', '\u{2590}'),
                ('\u{2596}', '\u{259C}'),
                ('\u{2597}', '\u{259B}'),
                ('\u{2598}', '\u{259F}'),
                ('\u{259D}', '\u{2599}'),
                ('\u{259A}', '\u{259E}'),
            ] {
                let both = covered(one, width, height) + covered(other, width, height);
                assert!(
                    both.abs_diff(all) <= usize::from(width.max(height)),
                    "{one}{other}"
                );
            }
        }
        assert_eq!(covered('\u{2582}', 8, 16), 8 * 4);
        assert_eq!(covered('\u{258F}', 8, 16), 16);
        assert_eq!(pixels('\u{2592}', 8, 16)[3][3], 128);
        // The ends of a prompt reach from the top to the bottom.
        let end = pixels('\u{E0B0}', 8, 16);
        assert!(end[8][0] == ALL && end[8][6] > 200 && end[0][5] == 0);
        assert_eq!(pixels('\u{E0B6}', 8, 16)[8][7], ALL);
        assert!(CellSign::new('a', 8.0, 16.0).is_none());
        assert!(CellSign::new('\u{2500}', 0.2, 16.0).is_none());
    }
}
