//! How the drawing of an icon becomes pixels.
//!
//! An icon lies in a square with sides of 16 units. Its paths are written as
//! those of SVG, with the commands M, L, H, V, C and Z for places counted from
//! the corner of that square, and with two more: `O x y r` is a circle, and
//! `B x y width height r` a box with round corners.

use crate::render::{GlyphBitmap, Pixels};

/// The units along a side of an icon.
const UNITS: f32 = 16.0;

/// The parts that a curve is taken in, and the corners of a circle.
const CURVE: usize = 8;
const CIRCLE: usize = 32;

/// How many samples a row of pixels takes of an area.
const SAMPLES: usize = 8;

/// What of a path shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Paint {
    /// All that lies inside of it.
    Area,
    /// A line of this thickness along it, with round ends.
    Line(f32),
}

/// A path and how it shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) paint: Paint,
    pub(crate) path: String,
    /// How far right and down it stands from where it is written, and how large
    /// it is drawn.
    pub(crate) place: [f32; 3],
}

pub(super) type Point = [f32; 2];

/// Reads the numbers of a path one by one.
struct Numbers<'a>(&'a str);

impl Numbers<'_> {
    fn next(&mut self) -> Option<f32> {
        self.0 = self.0.trim_start_matches([' ', ',']);
        let mut has_dot = false;
        let is_part = |(at, character): (usize, char)| match character {
            '-' => at == 0,
            '.' => !std::mem::replace(&mut has_dot, true),
            other => other.is_ascii_digit(),
        };
        let length = self.0.char_indices().map(is_part);
        let length = length.take_while(|is_part| *is_part).count();
        let (number, rest) = self.0.split_at(length);
        let number = number.parse().ok()?;
        self.0 = rest;
        Some(number)
    }

    /// The next `N` numbers.
    fn several<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut all = [0.0; N];
        for one in &mut all {
            *one = self.next()?;
        }
        Some(all)
    }
}

/// The lines of `path`, each from point to point, a curve in so many `parts`; a
/// closed one ends where it began. What cannot be read ends the path.
pub(super) fn outlines(path: &str, parts: usize) -> Vec<Vec<Point>> {
    let mut lines: Vec<Vec<Point>> = Vec::new();
    let mut numbers = Numbers(path);
    let mut command = ' ';
    loop {
        numbers.0 = numbers.0.trim_start();
        let Some(next) = numbers.0.chars().next() else {
            return lines;
        };
        if next.is_ascii_alphabetic() {
            command = next;
            numbers.0 = &numbers.0[1..];
        }
        let done = match command {
            'Z' => lines
                .last_mut()
                .map(|line| line.extend(line.first().copied())),
            'O' => numbers.several().map(|[x, y, radius]| {
                lines.push(arc([x, y], radius, 0, CIRCLE, CIRCLE));
            }),
            'B' => numbers.several().map(|numbers| lines.push(boxed(numbers))),
            'M' => numbers.several().map(|point| {
                lines.push(vec![point]);
                // More pairs after the first one are lines, as in SVG.
                command = 'L';
            }),
            _ => lines
                .last_mut()
                .and_then(|line| go_on(line, command, &mut numbers, parts)),
        };
        if done.is_none() {
            return lines;
        }
    }
}

/// Goes on with `line` by the command L, H, V or C, the last one in so many
/// `parts`.
fn go_on(
    line: &mut Vec<Point>,
    command: char,
    numbers: &mut Numbers<'_>,
    parts: usize,
) -> Option<()> {
    let [x, y] = *line.last()?;
    match command {
        'L' => line.push(numbers.several()?),
        'H' => line.push([numbers.next()?, y]),
        'V' => line.push([x, numbers.next()?]),
        'C' => {
            let [ax, ay, bx, by, cx, cy] = numbers.several()?;
            #[expect(clippy::cast_precision_loss, reason = "a few parts")]
            let parts = (1..=parts).map(|part| part as f32 / parts as f32);
            line.extend(parts.map(|t| {
                let u = 1.0 - t;
                let along = |p: f32, a: f32, b: f32, c: f32| {
                    u * u * u * p + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * c
                };
                [along(x, ax, bx, cx), along(y, ay, by, cy)]
            }));
        }
        _ => return None,
    }
    Some(())
}

/// The points of a circle around `[x, y]` that has `all` corners, from corner
/// `first` to the one `count` further, clockwise from the right.
fn arc([x, y]: Point, radius: f32, first: usize, count: usize, all: usize) -> Vec<Point> {
    #[expect(clippy::cast_precision_loss, reason = "the corners of a circle")]
    let angle = |corner: usize| corner as f32 / all as f32 * std::f32::consts::TAU;
    let corners = (first..=first + count).map(angle);
    corners
        .map(|angle| [x + radius * angle.cos(), y + radius * angle.sin()])
        .collect()
}

/// The edge of a box with round corners.
pub(super) fn boxed([x, y, width, height, radius]: [f32; 5]) -> Vec<Point> {
    let (left, top) = (x + radius, y + radius);
    let (right, bottom) = (x + width - radius, y + height - radius);
    let centers = [[right, bottom], [left, bottom], [left, top], [right, top]];
    let quarter = CIRCLE / 4;
    let corners = centers.into_iter().enumerate();
    let mut points: Vec<Point> = corners
        .flat_map(|(corner, center)| arc(center, radius, corner * quarter, quarter, CIRCLE))
        .collect();
    points.extend(points.first().copied());
    points
}

/// How much each pixel of a square with sides of `side` pixels is covered by
/// `shapes`, from zero to one.
#[expect(clippy::cast_precision_loss, reason = "an icon is small")]
fn cover(shapes: &[Shape], side: usize) -> Vec<f32> {
    let scale = side as f32 / UNITS;
    let mut covered = vec![0.0_f32; side * side];
    for shape in shapes {
        let [left, top, size] = shape.place;
        let mut lines = outlines(&shape.path, CURVE);
        for [x, y] in lines.iter_mut().flatten() {
            *x = (*x * size + left) * scale;
            *y = (*y * size + top) * scale;
        }
        match shape.paint {
            Paint::Area => {
                for (all, one) in covered.iter_mut().zip(fill(&lines, [side; 2])) {
                    *all = all.max(one);
                }
            }
            Paint::Line(thick) => {
                for ends in lines.iter().flat_map(|line| line.windows(2)) {
                    let half = thick * scale / 2.0;
                    draw(ends[0], ends[1], half, [side; 2], &mut covered);
                }
            }
        }
    }
    covered
}

/// The edge of an ellipse around `center` with the two radii `radii`.
pub(super) fn ellipse([x, y]: Point, [across, down]: Point) -> Vec<Point> {
    let circle = arc([0.0; 2], 1.0, 0, CIRCLE, CIRCLE).into_iter();
    circle
        .map(|[a, b]| [x + a * across, y + b * down])
        .collect()
}

/// How much of each pixel of a picture with `sides` lies inside of `lines`,
/// each of which counts as closed. What two lines go around in opposite
/// directions lies outside.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixels of a small square, not below zero"
)]
pub(super) fn fill(lines: &[Vec<Point>], [width, height]: [usize; 2]) -> Vec<f32> {
    let mut covered = vec![0.0; width * height];
    // From where to where each line reaches, since a row crosses few of many.
    let reaches: Vec<[f32; 2]> = lines
        .iter()
        .map(|line| {
            let mut reach = [f32::MAX, f32::MIN];
            for [_, y] in line {
                reach = [reach[0].min(*y), reach[1].max(*y)];
            }
            reach
        })
        .collect();
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    for (row, pixels) in covered.chunks_exact_mut(width.max(1)).enumerate() {
        for sample in 0..SAMPLES {
            let y = row as f32 + (sample as f32 + 0.5) / SAMPLES as f32;
            crossings.clear();
            for (line, [top, foot]) in lines.iter().zip(&reaches) {
                if *top > y || *foot <= y {
                    continue;
                }
                let next = line.iter().cycle().skip(1);
                for ([ax, ay], [bx, by]) in line.iter().zip(next) {
                    if (*ay <= y) != (*by <= y) {
                        let x = ax + (y - ay) / (by - ay) * (bx - ax);
                        crossings.push((x, if by > ay { 1 } else { -1 }));
                    }
                }
            }
            crossings.sort_unstable_by(|one, other| one.0.total_cmp(&other.0));
            let mut turns = 0;
            for ends in crossings.windows(2) {
                turns += ends[0].1;
                if turns == 0 {
                    continue;
                }
                let (from, to) = (ends[0].0.max(0.0), ends[1].0.min(width as f32));
                let last = (to.ceil().max(0.0) as usize).min(width);
                let columns = (from as usize).min(last)..last;
                for (column, pixel) in columns.clone().zip(&mut pixels[columns]) {
                    let inside = to.min(column as f32 + 1.0) - from.max(column as f32);
                    *pixel += inside.max(0.0) / SAMPLES as f32;
                }
            }
        }
    }
    covered
}

/// Draws a line with round ends from `a` to `b` that reaches `half` pixels to
/// both sides into a picture with `sides`.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixels of a small square, not below zero"
)]
pub(super) fn draw(a: Point, b: Point, half: f32, sides: [usize; 2], covered: &mut [f32]) {
    let reach = half + 0.5;
    let range = |axis: usize| {
        let first = (a[axis].min(b[axis]) - reach).floor().max(0.0) as usize;
        let last = (a[axis].max(b[axis]) + reach).ceil().max(0.0) as usize;
        first..last.min(sides[axis])
    };
    let along = [b[0] - a[0], b[1] - a[1]];
    let length = along[0] * along[0] + along[1] * along[1];
    for row in range(1) {
        for column in range(0) {
            let from = [column as f32 + 0.5 - a[0], row as f32 + 0.5 - a[1]];
            let part = if length > 0.0 {
                ((from[0] * along[0] + from[1] * along[1]) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let away = (from[0] - part * along[0]).hypot(from[1] - part * along[1]);
            let pixel = &mut covered[row * sides[0] + column];
            *pixel = pixel.max((reach - away).clamp(0.0, (2.0 * half).min(1.0)));
        }
    }
}

/// The pixels that `shapes` cover in an icon with sides of `side` pixels, or
/// `None` without one.
pub(crate) fn rasterize(shapes: &[Shape], side: u32) -> Option<GlyphBitmap> {
    let covered = cover(shapes, side as usize);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a part of one as a byte"
    )]
    let data: Vec<u8> = covered
        .iter()
        .map(|part| (part.min(1.0) * 255.0).round() as u8)
        .collect();
    data.iter().any(|byte| *byte > 0).then_some(GlyphBitmap {
        left: 0,
        top: 0,
        width: side,
        height: side,
        pixels: Pixels::Coverage,
        data,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::{CURVE, Paint, Point, SAMPLES, Shape, cover, outlines};

    fn shape(paint: Paint, path: &str) -> Shape {
        Shape {
            paint,
            path: path.to_owned(),
            place: [0.0, 0.0, 1.0],
        }
    }

    /// The covered area in units.
    fn area(shapes: &[Shape], side: usize) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a small side")]
        let unit = side as f32 / 16.0;
        cover(shapes, side).iter().sum::<f32>() / (unit * unit)
    }

    /// Whether `path` was read to its end, for the tests of the drawings.
    pub(in crate::icons) fn is_read(path: &str) -> bool {
        let commands = path.chars().filter(char::is_ascii_alphabetic).count();
        // One more line shows only when all before it was read.
        let marked = format!("{path}M1 2");
        let lines = outlines(&marked, CURVE);
        commands > 0 && lines.last() == Some(&vec![[1.0, 2.0]])
    }

    #[test]
    fn a_path_is_read_as_in_svg() {
        let points = |path: &str| -> Vec<Vec<Point>> { outlines(path, CURVE) };
        assert_eq!(
            points("M1 2L3 4H5V-6Z"),
            [vec![
                [1.0, 2.0],
                [3.0, 4.0],
                [5.0, 4.0],
                [5.0, -6.0],
                [1.0, 2.0]
            ]]
        );
        // Without spaces, with commas, and with the command left out.
        assert_eq!(
            points("M.5-1.5 2,3 4 5M0 0"),
            [vec![[0.5, -1.5], [2.0, 3.0], [4.0, 5.0]], vec![[0.0, 0.0]]]
        );
        let curve = &points("M0 0C0 4 4 8 8 8")[0];
        assert_eq!((curve.len(), curve[8]), (9, [8.0, 8.0]));
        assert_eq!(curve[4], [2.5, 5.5]);
        // What makes no sense ends the path.
        for broken in ["", "L1 1", "M1", "M1 1Q2 2 3 3", "M1 1L2"] {
            assert!(!is_read(broken), "{broken}");
        }
        for whole in ["M1 1", "O8 8 3", "B1 1 4 4 1", "M1 1L2 2ZM4 4H2"] {
            assert!(is_read(whole), "{whole}");
        }
    }

    #[test]
    fn an_area_covers_what_lies_inside() {
        // On whole pixels, between them, and across the edge of the icon.
        for (path, expected) in [
            ("M2 2H6V5H2Z", 12.0),
            ("M2.25 2.25H6.5V5.5H2.25Z", 4.25 * 3.25),
            ("M-4 -4H4V4H-4Z", 16.0),
            ("M0 0L16 0L0 16Z", 128.0),
            ("O8 8 5", 25.0 * std::f32::consts::PI),
            ("B2 2 10 8 2", 80.0 - (4.0 - std::f32::consts::PI) * 4.0),
            // A hole goes around the other way.
            ("M2 2H12V12H2ZM4 4V10H10V4Z", 64.0),
            ("M2 2H12V12H2ZM4 4H10V10H4Z", 100.0),
        ] {
            for side in [16, 24, 32] {
                let found = area(&[shape(Paint::Area, path)], side);
                assert!(
                    (found - expected).abs() < 0.02 * expected + 1.0 / 8.0,
                    "{path} at {side}: {found} for {expected}"
                );
            }
        }
        assert_eq!(SAMPLES, 8);
    }

    #[test]
    fn a_line_is_as_thick_as_it_says_and_ends_round() {
        let line = |thick: f32| [shape(Paint::Line(thick), "M4 8H12")];
        for thick in [1.0, 1.5, 3.0] {
            let expected = 8.0 * thick + std::f32::consts::PI * thick * thick / 4.0;
            for side in [16, 24, 64] {
                let found = area(&line(thick), side);
                assert!(
                    (found - expected).abs() < 0.12 * expected,
                    "{thick} at {side}: {found} for {expected}"
                );
            }
        }
        // A thin line is faint instead of thick.
        let faint = cover(&[shape(Paint::Line(0.5), "M4 8.5H12")], 16);
        assert!(faint.iter().all(|part| *part <= 0.5) && faint.contains(&0.5));
        // Two shapes in one place are no darker than one.
        let twice = [line(1.5), line(1.5)].concat();
        assert_eq!(cover(&twice, 24), cover(&line(1.5), 24));
        // A dot is a line without a length.
        let dot = area(&[shape(Paint::Line(4.0), "M8 8L8 8")], 32);
        assert!((dot - 4.0 * std::f32::consts::PI).abs() < 0.3, "{dot}");
    }

    #[test]
    fn a_shape_stands_where_it_is_put() {
        let whole = shape(Paint::Area, "M0 0H4V4H0Z");
        let moved = Shape {
            place: [6.0, 2.0, 0.5],
            ..whole.clone()
        };
        let pixels = cover(&[moved], 16);
        let covered: Vec<usize> = (0..256).filter(|at| pixels[*at] > 0.0).collect();
        assert_eq!(covered, [38, 39, 54, 55]);
        assert!((area(&[whole], 16) - 16.0).abs() < 1e-3);
    }
}
