//! How far a text or a list is scrolled. A touchpad and a fine wheel scroll by
//! parts of a line; a text shows them, its first line cut off, and a list,
//! which moves by whole rows, keeps them until they make up a row. The scroll
//! bars show from the same numbers where each of them stands.

use std::ops::Range;

/// How close to a whole a place counts as that whole: steps such as twelfths
/// of a notch add up to a line only nearly.
const NEAR: f64 = 0.001;

/// A distance scrolled along one axis: the lines or cells that are out of
/// sight whole, and the part of the next one that is.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub(crate) struct Offset {
    /// The first line or cell that shows, counted from zero.
    pub(crate) whole: usize,
    /// The part of it that is out of sight, at least zero and less than one.
    pub(crate) part: f32,
}

impl Offset {
    /// The offset with all of `whole` in sight.
    pub(crate) const fn at(whole: usize) -> Self {
        Self { whole, part: 0.0 }
    }

    /// How many lines or cells are out of sight, with the part of the next
    /// one.
    pub(crate) fn place(self) -> f64 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "lines and cells are far below 2^52"
        )]
        let whole = self.whole as f64;
        whole + f64::from(self.part)
    }

    /// The offset `by` lines or cells further, or back when `by` is
    /// negative, from the start up to `last`.
    pub(crate) fn moved(self, by: f32, last: usize) -> Self {
        Self::to(self.place() + f64::from(by), last)
    }

    /// The offset with `place` lines or cells out of sight, from the start
    /// up to `last`.
    pub(crate) fn to(place: f64, last: usize) -> Self {
        #[expect(
            clippy::cast_precision_loss,
            reason = "lines and cells are far below 2^52"
        )]
        let last = last as f64;
        let (whole, part) = split(place.clamp(0.0, last));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "from zero to `last`"
        )]
        let whole = whole as usize;
        Self { whole, part }
    }

    /// The lines or cells that show whole in a window with room for `size`
    /// of them, at least one.
    pub(crate) fn whole_in(self, size: f32) -> Range<usize> {
        let first = self.whole + usize::from(self.part > 0.0);
        let end = self.whole + count(self.part + size);
        first..end.max(first + 1)
    }

    /// The lines or cells that show at least in part in a window with room
    /// for `size` of them.
    pub(crate) fn shown_in(self, size: f32) -> Range<usize> {
        self.whole..self.whole + count((self.part + size).ceil())
    }
}

/// The whole number below `place` and the part of one from there to it.
pub(crate) fn split(place: f64) -> (f64, f32) {
    let nearest = place.round();
    if (place - nearest).abs() < NEAR {
        return (nearest, 0.0);
    }
    let whole = place.floor();
    #[expect(clippy::cast_possible_truncation, reason = "a part of one")]
    let part = (place - whole) as f32;
    (whole, part)
}

/// The whole number in `size`, a number of lines or cells of a window.
pub(crate) const fn count(size: f32) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small number, not negative"
    )]
    let count = size.max(0.0) as usize;
    count
}

/// What a list was scrolled beyond its first row, or short of it when
/// negative: at most half a row, which counts with the next move.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rest(f32);

impl Rest {
    /// Moves `first`, the first row that a list shows, by `rows`, to the row
    /// nearest to where it stands then, at most `last`. Returns whether the
    /// list moved.
    pub(crate) fn scroll(&mut self, first: &mut usize, rows: f32, last: usize) -> bool {
        let place = Offset::at(*first).moved(self.0 + rows, last);
        let next = place.part >= 0.5;
        self.0 = if next { place.part - 1.0 } else { place.part };
        let row = place.whole + usize::from(next);
        let changed = row != *first;
        *first = row;
        changed
    }

    /// Moves `first` to the row nearest to `place`, at most `last`; returns
    /// whether the list moved.
    pub(crate) fn go(&mut self, first: &mut usize, place: f64, last: usize) -> bool {
        *self = Self::default();
        let row = Offset::to(place.round(), last).whole;
        let changed = row != *first;
        *first = row;
        changed
    }
}

/// How far a text or a list is scrolled along one axis and how far it goes, in
/// lines, rows or cells: what its scroll bar shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extent {
    /// How many of them show at once.
    pub(crate) shown: f64,
    /// How many are out of sight before the first that shows.
    pub(crate) place: f64,
    /// How many of them can be.
    pub(crate) last: f64,
}

impl Extent {
    /// Of a list of `count` rows that shows `shown` of them from the row
    /// `first` on; `None` when it shows all of them.
    pub(crate) fn of_rows(first: usize, shown: usize, count: usize) -> Option<Self> {
        let last = count.saturating_sub(shown);
        if last == 0 {
            return None;
        }
        #[expect(clippy::cast_precision_loss, reason = "rows are far below 2^52")]
        let [shown, place, last] = [shown, first.min(last), last].map(|rows| rows as f64);
        Some(Self { shown, place, last })
    }

    /// The thumb of a bar `length` pixels long: where it starts and how long
    /// it is, in whole pixels. It takes as much of the bar as shows of the
    /// whole, but at least `least` pixels.
    pub(crate) fn thumb(&self, length: f32, least: f32) -> (f32, f32) {
        let bar = f64::from(length);
        let size = (bar * self.shown / (self.shown + self.last))
            .round()
            .clamp(f64::from(least).min(bar), bar);
        let start = ((bar - size) * self.place / self.last).round();
        #[expect(clippy::cast_possible_truncation, reason = "pixels of a window")]
        let thumb = (start as f32, size as f32);
        thumb
    }

    /// How many lines, rows or cells a pixel of the way stands for that the
    /// thumb of a bar `length` pixels long has; zero when it has none.
    pub(crate) fn per_pixel(&self, length: f32, least: f32) -> f64 {
        let (_, size) = self.thumb(length, least);
        let way = f64::from(length - size);
        if way > 0.0 { self.last / way } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::{Extent, Offset, Rest};

    #[test]
    fn small_steps_add_up_to_whole_lines() {
        for parts in [2, 3, 7, 12, 40, 120] {
            #[expect(clippy::cast_precision_loss, reason = "a small number")]
            let step = 3.0 / parts as f32;
            let mut offset = Offset::at(5);
            for _ in 0..parts {
                offset = offset.moved(step, 100);
            }
            assert_eq!(offset, Offset::at(8), "{parts} steps down");
            for _ in 0..2 * parts {
                offset = offset.moved(-step, 100);
            }
            assert_eq!(offset, Offset::at(2), "{parts} steps up");
        }
    }

    #[test]
    fn an_offset_stays_between_the_start_and_the_last() {
        let offset = Offset::at(1).moved(0.25, 3);
        assert_eq!((offset.whole, offset.part), (1, 0.25));
        assert!(offset > Offset::at(1) && offset < Offset::at(2));
        assert_eq!(offset.moved(-9.0, 3), Offset::at(0));
        assert_eq!(offset.moved(9.0, 3), Offset::at(3));
        assert_eq!(offset.moved(f32::INFINITY, 3), Offset::at(3));
        assert_eq!(Offset::at(7).moved(0.0, 3), Offset::at(3));
        // A step back from a whole shows the part of the one before.
        let offset = Offset::at(2).moved(-0.25, 3);
        assert_eq!((offset.whole, offset.part), (1, 0.75));
    }

    #[test]
    fn a_window_shows_some_lines_whole_and_some_in_part() {
        let offset = Offset::at(4);
        assert_eq!(
            (offset.whole_in(10.0), offset.shown_in(10.0)),
            (4..14, 4..14)
        );
        assert_eq!((offset.whole_in(9.5), offset.shown_in(9.5)), (4..13, 4..14));
        let offset = Offset {
            whole: 4,
            part: 0.5,
        };
        assert_eq!(
            (offset.whole_in(10.0), offset.shown_in(10.0)),
            (5..14, 4..15)
        );
        assert_eq!((offset.whole_in(9.5), offset.shown_in(9.5)), (5..14, 4..14));
        // A window lower than a line still counts as one of a line.
        assert_eq!((offset.whole_in(0.2), offset.shown_in(0.2)), (5..6, 4..5));
    }

    #[test]
    fn a_list_keeps_the_parts_of_a_row() {
        let (mut first, mut rest) = (0, Rest::default());
        let firsts = [0; 8].map(|_| {
            let before = first;
            assert_eq!(rest.scroll(&mut first, 0.25, 2), first != before);
            first
        });
        assert_eq!(firsts, [0, 1, 1, 1, 1, 2, 2, 2]);
        // The end keeps nothing beyond it: the way back begins at once.
        assert!(!rest.scroll(&mut first, 5.0, 2));
        assert!(!rest.scroll(&mut first, -0.25, 2));
        assert!(rest.scroll(&mut first, -0.5, 2));
        assert_eq!(first, 1);
        assert!(rest.scroll(&mut first, -3.0, 2));
        assert_eq!(first, 0);
        // A bar brings it to a whole row, and what was left over is gone.
        for (place, expected) in [(3.4, 3), (3.5, 4), (-1.0, 0), (99.0, 9), (4.0, 4)] {
            assert!(rest.go(&mut first, place, 9), "{place}");
            assert_eq!(first, expected);
            assert!(!rest.go(&mut first, place, 9), "{place}");
        }
        assert!(!rest.scroll(&mut first, 0.25, 9));
        assert!(rest.go(&mut first, 5.0, 9));
        assert!(!rest.scroll(&mut first, 0.25, 9));
        assert_eq!(first, 5);
    }

    #[test]
    fn a_place_is_an_offset_and_back() {
        let offset = Offset::to(7.25, 9);
        assert_eq!((offset.whole, offset.part), (7, 0.25));
        assert_eq!(offset.place(), 7.25);
        assert_eq!(Offset::to(9.5, 9), Offset::at(9));
        assert_eq!(Offset::to(-0.5, 9), Offset::at(0));
        assert_eq!(Offset::to(2.9999, 9), Offset::at(3));
    }

    #[test]
    fn the_thumb_shows_how_much_is_in_sight_and_where() {
        // Ten of 40 lines, of which the last can be at the top: 10 of 49.
        let extent = |place: f64| Extent {
            shown: 10.0,
            place,
            last: 39.0,
        };
        assert_eq!(extent(0.0).thumb(490.0, 24.0), (0.0, 100.0));
        assert_eq!(extent(39.0).thumb(490.0, 24.0), (390.0, 100.0));
        assert_eq!(extent(19.5).thumb(490.0, 24.0), (195.0, 100.0));
        assert_eq!(extent(0.0).per_pixel(490.0, 24.0), 0.1);
        // A long text keeps a thumb that one can take, and so does a low
        // window, whose thumb then has nowhere to go.
        let long = Extent {
            shown: 10.0,
            place: 5e6,
            last: 1e7,
        };
        assert_eq!(long.thumb(490.0, 24.0), (233.0, 24.0));
        assert_eq!(long.thumb(20.0, 24.0), (0.0, 20.0));
        assert_eq!(long.per_pixel(20.0, 24.0), 0.0);
    }

    #[test]
    fn a_list_has_an_extent_when_rows_are_out_of_sight() {
        assert_eq!(Extent::of_rows(0, 12, 12), None);
        assert_eq!(Extent::of_rows(0, 12, 3), None);
        let extent = Extent::of_rows(4, 12, 20).expect("eight rows are out of sight");
        assert_eq!((extent.shown, extent.place, extent.last), (12.0, 4.0, 8.0));
        // A list that became shorter stands at its end.
        let extent = Extent::of_rows(9, 12, 13).expect("a row is out of sight");
        assert_eq!((extent.place, extent.last), (1.0, 1.0));
    }
}
