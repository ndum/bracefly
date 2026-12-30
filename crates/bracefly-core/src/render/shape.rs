//! Rectangles with round corners, their edges and their shadows, as numbers for
//! the shaders.
//!
//! An instance draws a part of such a rectangle, or more than it, for a shadow:
//! what lies in the instance's own rectangle. So the shaders have to know where
//! the edges of the shape lie, how round its corners are and what of it shows.
//! All of that fits into the four numbers that say of a glyph where it lies in
//! its atlas, because a shape has none there:
//!
//! 1. how far the left and the right edge of the shape lie inside of the
//!    instance, each with [`BIAS`] added, the second one times [`STEP`];
//! 2. the same of the top and the bottom edge;
//! 3. one, the radius of the corners, and the width of the shadow times
//!    [`STEP`], all below zero, which tells a shape from a glyph;
//! 4. zero for all of the shape, the thickness of the line along its edge, or
//!    minus one for what lies outside of its corners.
//!
//! An edge that lies further away than [`BIAS`] has no say in what the instance
//! shows, so its distance stops there. The first three hold whole numbers below
//! 2^20, which a float holds exactly.

use super::Instance;
use crate::frame::{Fill, Quad};

/// What is added to a distance, so that it is not below zero.
const BIAS: f32 = 512.0;
/// The step from the first number to the second one in one float.
const STEP: f32 = 1024.0;

/// A rectangle with round corners as an instance shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    /// How far inside of the instance the edges lie: the left, the top, the
    /// right and the bottom one; below zero for one outside of it.
    inside: [f32; 4],
    radius: f32,
    fill: Fill,
}

impl Shape {
    /// What is left of it when the instance with the rectangle `old` becomes
    /// one with `new`.
    pub(super) fn cut(self, old: [f32; 4], new: [f32; 4]) -> Self {
        let [left, top, right, bottom] = self.inside;
        let ends = |[x, y, width, height]: [f32; 4]| [x, y, x + width, y + height];
        let (old, new) = (ends(old), ends(new));
        let limited = |inside: f32| inside.clamp(-BIAS, BIAS - 1.0);
        let inside = [
            left - (new[0] - old[0]),
            top - (new[1] - old[1]),
            right - (old[2] - new[2]),
            bottom - (old[3] - new[3]),
        ];
        Self {
            inside: inside.map(limited),
            ..self
        }
    }
}

impl From<Shape> for [f32; 4] {
    fn from(shape: Shape) -> Self {
        let [left, top, right, bottom] = shape.inside.map(|inside| inside + BIAS);
        let (width, shows) = match shape.fill {
            Fill::Whole => (0.0, 0.0),
            Fill::Edge(thick) => (0.0, thick),
            Fill::Corners => (0.0, -1.0),
            Fill::Shadow(width) => (width, 0.0),
        };
        [
            left + STEP * right,
            top + STEP * bottom,
            -(1.0 + shape.radius + STEP * width),
            shows,
        ]
    }
}

impl From<[f32; 4]> for Shape {
    fn from([across, down, corners, shows]: [f32; 4]) -> Self {
        let apart = |both: f32| {
            let second = (both / STEP).floor();
            [both - STEP * second, second]
        };
        let [[left, right], [top, bottom]] = [across, down].map(apart);
        let [radius, width] = apart(-corners - 1.0);
        Self {
            inside: [left, top, right, bottom].map(|inside| inside - BIAS),
            radius,
            fill: if width > 0.0 {
                Fill::Shadow(width)
            } else if shows > 0.0 {
                Fill::Edge(shows)
            } else if shows < 0.0 {
                Fill::Corners
            } else {
                Fill::Whole
            },
        }
    }
}

/// Hands the instances that draw `quad` to `add`: one, or none for one that
/// shows nothing, or one for each of the corners that are taken off.
pub(super) fn instances(quad: &Quad, mut add: impl FnMut(Instance)) {
    let rect = quad.rect;
    let color = quad.color.to_f32();
    if quad.radius <= 0.0 && quad.fill == Fill::Whole {
        add(Instance {
            rect: [rect.x, rect.y, rect.width, rect.height],
            color,
            atlas: [0.0; 4],
        });
        return;
    }
    // Its edges lie on whole pixels, so that they are sharp.
    let (left, top) = (rect.x.round(), rect.y.round());
    let width = (rect.x + rect.width).round() - left;
    let height = (rect.y + rect.height).round() - top;
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let radius = quad
        .radius
        .round()
        .clamp(0.0, (width.min(height) / 2.0).floor());
    let (fill, around) = match quad.fill {
        Fill::Shadow(width) => {
            let width = width.round().clamp(1.0, BIAS / 2.0);
            (Fill::Shadow(width), width)
        }
        other => (other, 0.0),
    };
    let shape = Shape {
        inside: [around; 4],
        radius: radius.min(BIAS / 2.0),
        fill,
    };
    let whole = Instance {
        rect: [
            left - around,
            top - around,
            width + 2.0 * around,
            height + 2.0 * around,
        ],
        color,
        atlas: shape.into(),
    };
    if fill != Fill::Corners {
        add(whole);
        return;
    }
    let (right, bottom) = (left + width - radius, top + height - radius);
    for [x, y] in [[left, top], [right, top], [left, bottom], [right, bottom]] {
        let corner = [x, y, radius, radius];
        if radius > 0.0 {
            add(Instance {
                rect: corner,
                atlas: shape.cut(whole.rect, corner).into(),
                ..whole
            });
        }
    }
}

/// How much of the pixel around the point `at` the rectangle of `instance`
/// covers. This is what both shaders work out, written out for their tests.
#[must_use]
pub fn covered(instance: &Instance, at: [f32; 2]) -> f32 {
    if instance.atlas[2] >= 0.0 {
        return 1.0;
    }
    let shape = Shape::from(instance.atlas);
    let [x, y, width, height] = instance.rect;
    let [left, top, right, bottom] = shape.inside;
    let low = [x + left, y + top];
    let high = [x + width - right, y + height - bottom];
    let corner = |axis: usize| {
        let (middle, half) = (
            f32::midpoint(low[axis], high[axis]),
            (high[axis] - low[axis]) / 2.0,
        );
        (at[axis] - middle).abs() - half + shape.radius
    };
    let [across, down] = [corner(0), corner(1)];
    let away = across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - shape.radius;
    let within = |away: f32| (0.5 - away).clamp(0.0, 1.0);
    match shape.fill {
        Fill::Whole => within(away),
        Fill::Edge(thick) => within(away) - within(away + thick),
        Fill::Corners => 1.0 - within(away),
        Fill::Shadow(width) => {
            let part = (0.5 - away / (2.0 * width)).clamp(0.0, 1.0);
            part * part * (3.0 - 2.0 * part)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BIAS, Shape, covered, instances};
    use crate::frame::{Color, Fill, Quad, Rect};
    use crate::render::{Edges, Instance};

    const RECT: Rect = Rect {
        x: 20.0,
        y: 10.0,
        width: 60.0,
        height: 40.0,
    };

    fn quad(radius: f32, fill: Fill) -> Quad {
        Quad::round(RECT, Color::rgb(1, 2, 3), radius).filled(fill)
    }

    fn all(quad: &Quad) -> Vec<Instance> {
        let mut all = Vec::new();
        instances(quad, |instance| all.push(instance));
        all
    }

    /// How much of the pixel in `column` and `row` of a window `instances`
    /// cover; each pixel lies in one of them at most.
    fn at(instances: &[Instance], column: u16, row: u16) -> f32 {
        let at = [f32::from(column) + 0.5, f32::from(row) + 0.5];
        let lies = |instance: &&Instance| {
            let [x, y, width, height] = instance.rect;
            (x..x + width).contains(&at[0]) && (y..y + height).contains(&at[1])
        };
        let mut found = instances.iter().filter(lies);
        let part = found.next().map_or(0.0, |instance| covered(instance, at));
        assert!(found.next().is_none(), "twice at {at:?}");
        part
    }

    #[test]
    fn a_shape_survives_its_four_numbers() {
        for fill in [
            Fill::Whole,
            Fill::Edge(1.5),
            Fill::Corners,
            Fill::Shadow(37.0),
        ] {
            for inside in [
                [0.0; 4],
                [37.0; 4],
                [-BIAS, BIAS - 1.0, 5.0, -3.0],
                [BIAS - 1.0, -BIAS, -BIAS, BIAS - 1.0],
            ] {
                for radius in [0.0, 1.0, 15.0, 256.0] {
                    let shape = Shape {
                        inside,
                        radius,
                        fill,
                    };
                    let numbers: [f32; 4] = shape.into();
                    assert!(numbers[2] < 0.0);
                    assert_eq!(Shape::from(numbers), shape);
                }
            }
        }
    }

    #[test]
    fn a_plain_rectangle_stays_as_it_was() {
        let plain = Quad::new(Rect { x: 1.25, ..RECT }, Color::rgb(255, 0, 51));
        let [instance] = all(&plain)[..] else {
            panic!("one instance");
        };
        assert_eq!(instance.rect, [1.25, 10.0, 60.0, 40.0]);
        assert_eq!(instance.color, [1.0, 0.0, 0.2, 1.0]);
        assert_eq!(instance.atlas, [0.0; 4]);
    }

    #[test]
    fn round_corners_leave_a_quarter_of_a_circle() {
        let whole = all(&quad(10.0, Fill::Whole));
        // The very corner is free, the middle of each side is not.
        for (column, row) in [(20, 10), (79, 10), (20, 49), (79, 49), (22, 11)] {
            assert!(at(&whole, column, row) < 0.01, "{column} {row}");
        }
        for (column, row) in [(50, 10), (20, 30), (79, 30), (50, 49), (50, 30), (24, 14)] {
            assert!(at(&whole, column, row) > 0.99, "{column} {row}");
        }
        let covered: f32 = (0..100)
            .flat_map(|row| (0..100).map(move |column| (column, row)))
            .map(|(column, row)| at(&whole, column, row))
            .sum();
        let expected = 2400.0 - (4.0 - std::f32::consts::PI) * 100.0;
        assert!((covered - expected).abs() < 1.0, "{covered}");
        // The corners alone are what is missing there, and nothing else.
        let corners = all(&quad(10.0, Fill::Corners));
        assert_eq!(corners.len(), 4);
        for row in 10..50 {
            for column in 20..80 {
                let sum = at(&whole, column, row) + at(&corners, column, row);
                assert!((sum - 1.0).abs() < 1e-4, "{column} {row}: {sum}");
            }
        }
        assert!(all(&quad(0.0, Fill::Corners)).is_empty());
    }

    #[test]
    fn a_line_runs_along_the_edge_and_a_shadow_fades_across_it() {
        let edge = all(&quad(10.0, Fill::Edge(2.0)));
        let across: Vec<f32> = (18..26).map(|column| at(&edge, column, 30)).collect();
        assert_eq!(across, [0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        // As thick in the corner.
        let diagonal: f32 = (0..12).map(|step| at(&edge, 20 + step, 10 + step)).sum();
        assert!((diagonal * std::f32::consts::SQRT_2 - 2.0).abs() < 0.3);

        let shadow = all(&quad(10.0, Fill::Shadow(8.0)));
        let across: Vec<f32> = (8..40).map(|column| at(&shadow, column, 30)).collect();
        assert_eq!((across[..4].to_vec(), across[31]), (vec![0.0; 4], 1.0));
        assert!(across.is_sorted() && (across[11] + across[12] - 1.0).abs() < 1e-4);
        assert!((0.3..0.5).contains(&across[11]));
    }

    #[test]
    fn a_part_of_a_shape_shows_what_the_whole_one_does_there() {
        let edges = Edges {
            left: 23.0,
            top: 12.0,
            right: 74.0,
            bottom: 45.0,
        };
        for fill in [
            Fill::Whole,
            Fill::Edge(1.5),
            Fill::Corners,
            Fill::Shadow(12.0),
        ] {
            let whole = all(&quad(10.0, fill));
            let parts = whole.iter().filter_map(|one| one.cut(Some(&edges)));
            let parts: Vec<Instance> = parts.collect();
            // Twice cut is as good as once.
            let again = parts.iter().filter_map(|one| one.cut(Some(&edges)));
            assert_eq!(again.collect::<Vec<_>>(), parts);
            for row in 0..64 {
                for column in 0..96 {
                    let inside = (23..74).contains(&column) && (12..45).contains(&row);
                    let expected = if inside { at(&whole, column, row) } else { 0.0 };
                    assert_eq!(at(&parts, column, row), expected, "{fill:?} {column} {row}");
                }
            }
        }
        // Far more is cut off than the numbers have room for.
        let long = Quad::round(
            Rect {
                width: 5000.0,
                height: 3000.0,
                ..RECT
            },
            Color::default(),
            12.0,
        );
        let [whole] = all(&long)[..] else {
            panic!("one instance");
        };
        let edges = Edges {
            left: 4000.0,
            top: 2900.0,
            right: 6000.0,
            bottom: 6000.0,
        };
        let part = whole.cut(Some(&edges)).expect("a part");
        for (column, row) in [
            (4000, 2900),
            (4500, 3009),
            (5019, 2950),
            (5019, 3009),
            (5016, 3006),
        ] {
            assert_eq!(at(&[part], column, row), at(&[whole], column, row));
        }
    }

    #[test]
    fn a_shape_lies_on_whole_pixels_and_no_corner_is_rounder_than_it_can_be() {
        let odd = Quad::round(
            Rect {
                x: 3.4,
                y: 5.6,
                width: 10.2,
                height: 7.0,
            },
            Color::default(),
            90.0,
        );
        let [instance] = all(&odd)[..] else {
            panic!("one instance");
        };
        assert_eq!(instance.rect, [3.0, 6.0, 11.0, 7.0]);
        assert_eq!(Shape::from(instance.atlas).radius, 3.0);
        for (width, height) in [(0.2, 9.0), (9.0, 0.0), (-4.0, 9.0)] {
            let none = Quad {
                rect: Rect {
                    width,
                    height,
                    ..RECT
                },
                ..odd
            };
            assert!(all(&none).is_empty());
        }
    }
}
