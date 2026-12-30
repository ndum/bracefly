//! The icon of the editor, as its title bar shows it: a butterfly of two curly
//! braces back to back with the cursor of a text between them, `}|{`, white on
//! night blue, with a yellow and a coral pair of wings.
//!
//! It is drawn anew for every size. The straight lines of the braces, the edges
//! of the cursor and the ends of the feelers lie on whole pixels, which a drawing
//! that is only made larger or smaller cannot have. The files for the systems are
//! drawn by the same rules, and a test holds them against this.

use super::Tint;
use super::paths::{Point, boxed, ellipse, fill, outlines};
use crate::frame::Color;
use crate::render::{GlyphBitmap, Pixels};

/// The units along a side of the drawing, and its middle.
const UNITS: f32 = 256.0;
const MIDDLE: f32 = 128.0;
/// How round the corners of the plate are.
const RADIUS: f32 = 58.0;
/// The colours of the plate at the top and at the foot, between which it runs.
const PLATE: [[f32; 3]; 2] = [[47.0, 67.0, 144.0], [22.0, 31.0, 73.0]];
const WHITE: Color = Color::rgb(0xFF, 0xFF, 0xFF);
const YELLOW: Color = Color::rgb(0xFF, 0xC9, 0x3D);
const CORAL: Color = Color::rgb(0xFF, 0x7F, 0x50);
/// How many rows of the plate have one colour.
const BAND: usize = 2;
/// The parts that a curve is taken in. The eight of the smaller icons show here.
const CURVE: usize = 24;

/// The right half; the left one is its mirror image. The brace in two lines that
/// meet at its point, the wings behind it, and a feeler.
const BRACE: &str = "M217 56H212C197 56 191 64 188 79L183 103C179 120 168 129 150.5 129\
    M150.5 129C166 129 176 138 176 154V174C176 191 183 201 198 201H203";
const FORE: &str = "M150.5 129C176 126 183 102 189 77C193 58 204 45 222 47\
    C242 50 243 82 230 103C215 126 183 134 150.5 129Z";
const HIND: &str = "M150.5 129C172 130 176 146 176 168C176 191 183 210 202 210\
    C222 210 228 188 218 165C207 141 180 129 150.5 129Z";
const FEELER: &str = "M128 94C128 66 138 53 154 53";
/// How thick the lines are, and from where to where the cursor reaches.
const THICK: f32 = 21.0;
const THIN: f32 = 8.5;
const CURSOR: f32 = 16.0;
const CURSOR_ENDS: [f32; 2] = [88.0, 200.0];
/// Below this side the ends of the cursor are straight.
const STRAIGHT: f32 = 40.0;
/// The places of the drawing that a size moves to whole pixels: how far the point
/// of the brace, its upright line and the wings are from the middle, and how far
/// down its arms and its point are and the ends of the feelers.
const POINT: f32 = 22.5;
const UPRIGHT: f32 = 48.0;
const WINGS: f32 = 112.0;
const ARM: f32 = 56.0;
const WAIST: f32 = 129.0;
const LEG: f32 = 201.0;
const TIPS: f32 = 53.0;
/// Where the feelers begin.
const ROOT: f32 = 94.0;

/// The nearest whole number; a half goes up.
fn whole(value: f32) -> f32 {
    (value + 0.5).floor()
}

/// Where `value` goes when each first number of `places` goes to its second.
fn between(places: &[[f32; 2]; 5], value: f32) -> f32 {
    let ends = places
        .windows(2)
        .find(|ends| value <= ends[1][0])
        .unwrap_or(&places[3..]);
    let ([a, to_a], [b, to_b]) = (ends[0], ends[1]);
    ((value - a) / (b - a)).mul_add(to_b - to_a, to_a)
}

/// The drawing in an icon of one size, its lines on whole pixels.
struct Fit {
    /// The side of the icon in pixels, and how many of them a unit has.
    side: f32,
    unit: f32,
    /// How thick the lines of the braces and of the feelers are, and the cursor.
    thick: f32,
    thin: f32,
    cursor: f32,
    /// Where the cursor begins and ends.
    ends: [f32; 2],
    /// Where the places of the drawing go: those to the right, counted from the
    /// middle, those further down, and the ends of the feelers.
    across: [[f32; 2]; 5],
    down: [[f32; 2]; 5],
    tips: f32,
}

impl Fit {
    fn new(side: f32) -> Self {
        let unit = side / UNITS;
        let middle = side / 2.0;
        let thick = whole(THICK * unit).max(1.0);
        let thin = (THIN * unit).max(1.0);
        // A whole number of pixels that leaves as many on its left as on its right.
        let beside = CURSOR.mul_add(-unit, side) / 2.0;
        let cursor = 2.0_f32.mul_add(-(beside - 0.5).ceil(), side);
        let half = thick / 2.0;
        // To the right of the middle: a whole pixel at least lies between the cursor
        // and the brace, and another one between its point and its upright line.
        let right = |place: f32| whole(place.mul_add(unit, middle)) - middle;
        let point = right(POINT - THICK / 2.0).max(cursor / 2.0 + 1.0);
        let upright = right(UPRIGHT - THICK / 2.0).max(point + 1.0);
        let arm = whole((ARM - THICK / 2.0) * unit);
        let leg = whole((LEG + THICK / 2.0) * unit);
        let waist = whole(WAIST.mul_add(unit, -half));
        Self {
            side,
            unit,
            thick,
            thin,
            cursor,
            ends: CURSOR_ENDS.map(|end| whole(end * unit)),
            across: [
                [0.0, 0.0],
                [POINT, point + half],
                [UPRIGHT, upright + half],
                [WINGS, right(WINGS)],
                [MIDDLE, middle],
            ],
            down: [
                [0.0, 0.0],
                [ARM, arm + half],
                [WAIST, waist + half],
                [LEG, leg - half],
                [UNITS, side],
            ],
            tips: whole((TIPS - THIN / 2.0) * unit) + thin / 2.0,
        }
    }

    /// The lines of `path` in this size: those of the right half and those of the
    /// left one.
    fn both(&self, path: &str) -> Vec<Vec<Point>> {
        let place = |[x, y]: Point| {
            let away = between(&self.across, x - MIDDLE);
            [away, between(&self.down, y)]
        };
        self.mirrored(path, place)
    }

    /// The same for the feelers, which stand on the cursor.
    fn feelers(&self) -> Vec<Vec<Point>> {
        let low = self.ends[0] + self.thin / 2.0;
        let place = |[x, y]: Point| {
            let part = (y - TIPS) / (ROOT - TIPS);
            let down = part.mul_add(low - self.tips, self.tips);
            [(x - MIDDLE) * self.unit, down]
        };
        self.mirrored(FEELER, place)
    }

    /// The lines of `path`, whose points `place` puts beside the middle, and their
    /// mirror images.
    fn mirrored(&self, path: &str, place: impl Fn(Point) -> Point) -> Vec<Vec<Point>> {
        let mut lines = outlines(path, CURVE);
        for point in lines.iter_mut().flatten() {
            *point = place(*point);
        }
        let on = |way: f32| {
            let line = move |line: &Vec<Point>| -> Vec<Point> {
                let points = line.iter();
                let middle = self.side / 2.0;
                points.map(|[x, y]| [way.mul_add(*x, middle), *y]).collect()
            };
            lines.iter().map(line)
        };
        on(1.0).chain(on(-1.0)).collect()
    }

    /// The areas of the braces, of the cursor and of its feelers. All of them go
    /// round the same way, so that what two have in common counts once.
    fn white(&self) -> Vec<Vec<Point>> {
        let lines = |lines: Vec<Vec<Point>>, thick: f32| {
            let lines = lines.into_iter();
            lines.flat_map(move |line| thick_line(&line, thick / 2.0))
        };
        let [head, foot] = self.ends;
        let round = if self.side < STRAIGHT {
            0.0
        } else {
            self.cursor / 2.0
        };
        let left = (self.side - self.cursor) / 2.0;
        let mut cursor = boxed([left, head, self.cursor, foot - head, round]);
        cursor.reverse();
        lines(self.both(BRACE), self.thick)
            .chain(lines(self.feelers(), self.thin))
            .chain([cursor])
            .collect()
    }
}

/// The areas of a line along `points` that reaches `far` to both sides and has
/// round ends, all of them against the clock.
fn thick_line(points: &[Point], far: f32) -> Vec<Vec<Point>> {
    let away = |from: Point, to: Point| {
        let [across, down] = [to[0] - from[0], to[1] - from[1]];
        let length = across.hypot(down).max(f32::MIN_POSITIVE);
        [-down / length * far, across / length * far]
    };
    let last = points.len() - 1;
    let sides: Vec<[Point; 2]> = (0..=last)
        .map(|at| {
            let [x, y] = points[at];
            let [across, down] = away(points[at.saturating_sub(1)], points[(at + 1).min(last)]);
            [[x + across, y + down], [x - across, y - down]]
        })
        .collect();
    let parts = sides
        .windows(2)
        .map(|ends| vec![ends[0][0], ends[1][0], ends[1][1], ends[0][1]]);
    let ends = [points[0], points[last]].map(|end| {
        let mut round = ellipse(end, [far; 2]);
        round.reverse();
        round
    });
    parts.chain(ends).collect()
}

/// The parts of the icon with a side of `side` pixels, from the lowest one on:
/// the plate in bands, because its colour runs from the top to the foot, the
/// wings, and what is white.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "an icon is small, and a part of one is a byte"
)]
pub(crate) fn parts(side: u32) -> Vec<(Tint, Option<GlyphBitmap>)> {
    let (size, side) = (side as usize, side as f32);
    // A picture of the rows from `top` on.
    let picture = |covered: &[f32], top: usize| {
        let data = covered
            .iter()
            .map(|part| whole(part.min(1.0) * 255.0) as u8);
        GlyphBitmap {
            left: 0,
            top: top as i32,
            width: size as u32,
            height: (covered.len() / size) as u32,
            pixels: Pixels::Coverage,
            data: data.collect(),
        }
    };
    let corner = RADIUS * side / UNITS;
    let plate = fill(&[boxed([0.0, 0.0, side, side, corner])], [size; 2]);
    let bands = plate.chunks((BAND * size).max(1)).enumerate();
    let mut all: Vec<_> = bands
        .map(|(band, covered)| {
            let rows = covered.len() / size;
            let part = ((band * BAND) as f32 + rows as f32 / 2.0) / side;
            let [red, green, blue] = [0, 1, 2].map(|channel| {
                let [top, foot] = PLATE.map(|color| color[channel]);
                whole(part.mul_add(foot - top, top)) as u8
            });
            let picture = picture(covered, band * BAND);
            (Color::rgb(red, green, blue), picture)
        })
        .collect();
    if size > 0 {
        let fit = Fit::new(side);
        for (color, areas) in [
            (YELLOW, fit.both(FORE)),
            (CORAL, fit.both(HIND)),
            (WHITE, fit.white()),
        ] {
            all.push((color, picture(&fill(&areas, [size; 2]), 0)));
        }
    }
    let own = |(color, picture)| (Tint::Own(color, color), Some(picture));
    all.into_iter().map(own).collect()
}

#[cfg(test)]
mod tests {
    use super::{BAND, BRACE, CURVE, FEELER, FORE, Fit, HIND, UNITS, outlines, parts};
    use crate::frame::Color;
    use crate::icons::Tint;

    /// The file for Windows.
    const FILE: &[u8] = include_bytes!("../../../../assets/icon/bracefly.ico");

    /// The number at `at` of the file, of `N` bytes, the lowest first.
    fn number<const N: usize>(at: usize) -> usize {
        let bytes = FILE[at..at + N].iter().rev();
        bytes.fold(0, |sum, byte| sum << 8 | usize::from(*byte))
    }

    /// The pixels of the picture with a side of `side` in the file: red, green,
    /// blue and straight alpha, from the top.
    fn in_file(side: usize) -> Vec<[f32; 4]> {
        let entries = (0..number::<2>(4)).map(|index| 6 + 16 * index);
        let entry = entries
            .into_iter()
            .find(|entry| number::<1>(*entry) == side);
        let start = number::<4>(entry.expect("a picture of this size") + 12) + 40;
        let rows = (0..side).rev().map(|row| start + 4 * side * row);
        rows.flat_map(|row| (0..side).map(move |column| row + 4 * column))
            .map(|at| [2, 1, 0, 3].map(|channel| f32::from(FILE[at + channel])))
            .collect()
    }

    /// The same for what the editor draws.
    fn drawn(side: usize) -> Vec<[f32; 4]> {
        let mut pixels = vec![[0.0_f32; 4]; side * side];
        for (tint, picture) in parts(u32::try_from(side).expect("a small one")) {
            let Tint::Own(color, _) = tint else {
                panic!("a colour of its own");
            };
            let Color { r, g, b, .. } = color;
            let picture = picture.expect("something shows");
            let first = usize::try_from(picture.top).expect("inside") * side;
            for (pixel, covered) in pixels[first..].iter_mut().zip(&picture.data) {
                let over = f32::from(*covered) / 255.0;
                let alpha = over + pixel[3] / 255.0 * (1.0 - over);
                for (below, above) in pixel.iter_mut().zip([r, g, b]) {
                    let under = *below * (1.0 - over / alpha.max(1e-6));
                    *below = f32::from(above) * over / alpha.max(1e-6) + under;
                }
                pixel[3] = alpha * 255.0;
            }
        }
        pixels
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_long() {
        for side in [24, 36, 48, 108, 180] {
            let once = || {
                let begun = std::time::Instant::now();
                std::hint::black_box(parts(side));
                begun.elapsed()
            };
            println!("LOGO {side}: {:?}", (0..400).map(|_| once()).min());
        }
    }

    /// The title bar and the bar of tasks show one icon. The script takes
    /// samples and counts those that an edge touches, so it is a little fuller.
    #[test]
    fn the_title_bar_has_the_icon_of_the_file() {
        for side in [16, 20, 24, 28, 32, 40, 48, 56, 64] {
            let (own, file) = (drawn(side), in_file(side));
            assert_eq!(own.len(), file.len());
            // What a pixel adds to the picture counts, also for its colour.
            let seen = |pixel: &[f32; 4]| {
                let [red, green, blue, alpha] = *pixel;
                [red, green, blue, 255.0].map(|channel| channel * alpha / 255.0)
            };
            let pairs = own.iter().zip(&file);
            let away = pairs.flat_map(|(own, file)| {
                let (own, file) = (seen(own), seen(file));
                [0, 1, 2, 3].map(|channel| (own[channel] - file[channel]).abs())
            });
            let away: Vec<f32> = away.collect();
            let most = away.iter().copied().fold(0.0, f32::max);
            let mean = away.iter().sum::<f32>() / away.len() as f32;
            assert!(most <= 24.0 && mean <= 2.0, "{side}: {most} and {mean}");
        }
    }

    /// On the page About the icon has up to 288 pixels, 72 points at 400 percent.
    /// Its curves show no corners there, since they stay within a twentieth of a
    /// pixel. Eight parts, enough for the other icons, would be off by nearly half.
    #[test]
    fn a_curve_shows_no_corners() {
        for path in [BRACE, FORE, HIND, FEELER] {
            let lines = outlines(path, CURVE);
            for (line, finer) in lines.iter().zip(outlines(path, 10 * CURVE)) {
                for [x, y] in finer {
                    let away = line.windows(2).map(|ends| {
                        let [from, to] = [ends[0], ends[1]];
                        let [across, down] = [to[0] - from[0], to[1] - from[1]];
                        let length = across.mul_add(across, down * down);
                        let along = (x - from[0]).mul_add(across, (y - from[1]) * down);
                        let part = (along / length.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
                        let beside = x - part.mul_add(across, from[0]);
                        beside.hypot(y - part.mul_add(down, from[1]))
                    });
                    let away = away.fold(f32::MAX, f32::min) * 288.0 / UNITS;
                    assert!(away < 0.05, "{path}: {away} at {x}, {y}");
                }
            }
        }
    }

    /// At every scale of a screen the cursor stands sharp between the braces, no
    /// line reaches into the next pixel, and left and right are alike.
    #[test]
    fn it_is_whole_at_every_size() {
        for side in (16_u8..=80).chain([96, 100]) {
            let fit = Fit::new(f32::from(side));
            let side = usize::from(side);
            let pixels = drawn(side);
            let at = |x: usize, y: usize| pixels[y * side + x];
            for y in 0..side {
                for x in 0..side / 2 {
                    let (left, right) = (at(x, y), at(side - 1 - x, y));
                    for (one, other) in left.iter().zip(right) {
                        assert!((one - other).abs() <= 2.0, "{side}: {x}, {y}");
                    }
                }
            }
            let is_ground = |[red, _, blue, _]: [f32; 4]| red < 60.0 && blue < 150.0;
            let row = |units: usize| units * side / 256;
            let is_cursor = |x: usize, y: usize| {
                let away = (x as f32 + 0.5 - f32::midpoint(0.0, fit.side)).abs();
                away < fit.cursor / 2.0 && (fit.ends[0]..fit.ends[1]).contains(&(y as f32))
            };
            // At the points of the braces, and further down.
            for y in [row(129), row(150), row(180)] {
                let first = (0..side).find(|x| is_cursor(*x, y)).expect("a cursor");
                for x in first..=side / 2 {
                    assert_eq!(at(x, y)[..3], [255.0; 3], "{side}: {x}, {y}");
                }
                assert!(is_ground(at(first - 1, y)), "{side}: beside it at {y}");
            }
            // Nothing stands above the arms of the braces or below their legs.
            let whites = |y: usize| (0..side).filter(|x| at(*x, y)[0] > 200.0).count();
            let rows: Vec<usize> = (0..side).filter(|y| whites(*y) > 0).collect();
            let (first, last) = (rows[0], rows[rows.len() - 1]);
            assert!(
                (first..=last).contains(&row(100)),
                "{side}: {first} to {last}"
            );
            for y in [first - 1, last + 1] {
                let inside = side / 8..side - side / 8;
                assert!(inside.clone().all(|x| is_ground(at(x, y))), "{side}: {y}");
            }
            // The wings show in their colours.
            for color in [[255.0, 201.0, 61.0], [255.0, 127.0, 80.0]] {
                let shown = pixels.iter().filter(|pixel| pixel[..3] == color).count();
                assert!(shown >= 2, "{side}: {shown} of {color:?}");
            }
            assert!(at(0, 0)[3] < 128.0, "{side}: a round corner");
        }
        // The plate has no gap between its bands.
        let bands = parts(30);
        assert_eq!(bands.len(), 30_usize.div_ceil(BAND) + 3);
        assert!(parts(0).is_empty());
    }
}
