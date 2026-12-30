//! The short texts of the interface, such as names, labels and notes. How far
//! they reach is counted in the cells of the font of the interface, whose
//! letters have widths of their own.

use std::borrow::Cow;

use crate::frame::{Color, FontMetrics, Glyph};
use crate::unicode;

/// What a text may reach past its room, in cells: the widths of the letters add
/// up with rounding.
const TRIFLE: f32 = 0.01;

/// The cells that `text` takes in `font`.
pub(super) fn width(font: &FontMetrics, text: &str) -> f32 {
    if unicode::is_all_plain(text) {
        return match font.widths {
            Some(_) => text.chars().map(|own| font.width_of(own)).sum(),
            #[expect(clippy::cast_precision_loss, reason = "a short text")]
            None => text.len() as f32,
        };
    }
    let clusters = unicode::clusters(text);
    clusters.map(|cluster| font.taken(cluster)).sum()
}

/// The cells that the widest of `texts` takes.
pub(super) fn widest<'a>(font: &FontMetrics, texts: impl Iterator<Item = &'a str>) -> f32 {
    texts.map(|text| width(font, text)).fold(0.0, f32::max)
}

/// How many bytes `text` has before the first cluster that ends past `room`
/// cells.
pub(super) fn fitting(font: &FontMetrics, text: &str, room: f32) -> usize {
    let mut room = room + TRIFLE;
    unicode::clusters(text)
        .take_while(|cluster| {
            room -= font.taken(cluster);
            room >= 0.0
        })
        .map(str::len)
        .sum()
}

/// What stands for the rest of a text that was cut.
const ELLIPSIS: &str = "\u{2026}";

/// `text` when it takes at most `room` cells, or else its start with an
/// ellipsis.
pub(super) fn fitted<'a>(font: &FontMetrics, text: &'a str, room: f32) -> Cow<'a, str> {
    if width(font, text) <= room + TRIFLE {
        return Cow::Borrowed(text);
    }
    let start = &text[..fitting(font, text, room - font.taken(ELLIPSIS))];
    Cow::Owned(format!("{}{ELLIPSIS}", start.trim_end()))
}

/// `text` in rows of at most `room` cells, broken at its spaces, and inside
/// a word only when that is longer than a row; the last of at most `most`
/// rows is cut as by [`fitted`].
pub(super) fn in_rows<'a>(
    font: &FontMetrics,
    text: &'a str,
    room: f32,
    most: usize,
) -> Vec<Cow<'a, str>> {
    rows_by(font, text, (room, most), end_of_words)
}

/// Where the last word of `text` ends of which all up to `past` has room.
fn end_of_words(text: &str, past: usize) -> Option<usize> {
    if text[past..].starts_with(' ') {
        Some(past)
    } else {
        text[..past].rfind(' ')
    }
}

/// The same for a path, which breaks behind the name of a folder, and in a name that
/// is longer than a row at a space.
pub(super) fn path_in_rows<'a>(
    font: &FontMetrics,
    path: &'a str,
    room: f32,
    most: usize,
) -> Vec<Cow<'a, str>> {
    rows_by(font, path, (room, most), |path, past| {
        let folder = path[..past].rfind(['/', '\\']).map(|place| place + 1);
        folder.or_else(|| end_of_words(path, past))
    })
}

/// `text` in at most `most` rows of at most `room` cells, each of which ends where
/// `end_of` says for what is left and how much of it has room, or where it is full.
fn rows_by<'a>(
    font: &FontMetrics,
    text: &'a str,
    (room, most): (f32, usize),
    end_of: impl Fn(&str, usize) -> Option<usize>,
) -> Vec<Cow<'a, str>> {
    let mut rows = Vec::new();
    let mut rest = text;
    while rows.len() + 1 < most && width(font, rest) > room + TRIFLE {
        let past = fitting(font, rest, room);
        let end = end_of(rest, past).unwrap_or(past);
        if end == 0 {
            break;
        }
        rows.push(Cow::Borrowed(rest[..end].trim_end()));
        rest = rest[end..].trim_start();
    }
    rows.push(fitted(font, rest, room));
    rows
}

/// Where bytes of a text lie in its cells, asked for from the left to the
/// right.
pub(super) struct Ruler<'a> {
    font: FontMetrics,
    /// What it has not passed yet, from a cluster on.
    rest: &'a str,
    /// The bytes and the cells that it has passed.
    passed: (usize, f32),
    /// The cells before the cluster that it passed last.
    last: f32,
}

impl<'a> Ruler<'a> {
    pub(super) const fn over(font: FontMetrics, text: &'a str) -> Self {
        Self {
            font,
            rest: text,
            passed: (0, 0.0),
            last: 0.0,
        }
    }

    /// Passes the next cluster if it `goes`, which gets the byte where the
    /// cluster ends; returns whether it did.
    fn pass(&mut self, goes: impl Fn(usize) -> bool) -> bool {
        let Some(cluster) = unicode::clusters(self.rest).next() else {
            return false;
        };
        let (bytes, cells) = self.passed;
        if !goes(bytes + cluster.len()) {
            return false;
        }
        self.last = cells;
        self.passed = (bytes + cluster.len(), cells + self.font.taken(cluster));
        self.rest = &self.rest[cluster.len()..];
        true
    }

    /// The cells before the cluster that holds byte `at`.
    pub(super) fn before(&mut self, at: usize) -> f32 {
        while self.pass(|end| end <= at) {}
        // The cluster can be the one that the end before it lay in.
        if at < self.passed.0 {
            self.last
        } else {
            self.passed.1
        }
    }

    /// The cells up to byte `at`, those of the cluster that holds the byte
    /// before it included.
    pub(super) fn up_to(&mut self, at: usize) -> f32 {
        while self.passed.0 < at && self.pass(|_| true) {}
        self.passed.1
    }
}

/// The baseline of a line in the middle of what is `height` pixels high from `top`
/// on.
pub(super) fn baseline_in(font: &FontMetrics, top: f32, height: f32) -> f32 {
    top + ((height - font.line_height) / 2.0).round() + font.ascent
}

/// Draws `text` in `font` into `glyphs` from `x` on `baseline` in `color`, cut where a
/// cluster would reach past `limit`; returns where the next one would go.
/// Spaces and control characters leave their cells empty.
pub(super) fn put(
    glyphs: &mut Vec<Glyph>,
    font: &FontMetrics,
    text: &str,
    x: f32,
    baseline: f32,
    color: Color,
    limit: f32,
) -> f32 {
    let cell = font.cell_width;
    let limit = limit + TRIFLE * cell;
    let mut x = x;
    // Going by clusters takes three times as long, and a frame has a hundred
    // names and labels.
    if unicode::is_all_plain(text) {
        for character in text.chars() {
            let next = x + font.width_of(character) * cell;
            if next > limit {
                break;
            }
            if character != ' ' {
                glyphs.push(Glyph {
                    character,
                    x,
                    baseline,
                    color,
                });
            }
            x = next;
        }
        return x;
    }
    for cluster in unicode::clusters(text) {
        let next = x + font.taken(cluster) * cell;
        if next > limit {
            break;
        }
        for (at, character) in cluster.char_indices() {
            if !character.is_whitespace() && !character.is_control() {
                let glyph = Glyph {
                    character,
                    x,
                    baseline,
                    color,
                };
                glyph.add_to(glyphs, at == 0);
            }
        }
        x = next;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::{Ruler, fitted, in_rows, path_in_rows, put, width};
    use crate::frame::{FontMetrics, Viewport};
    use crate::testing::uneven;
    use crate::workspace::driven::window;

    #[test]
    fn a_text_up_to_its_limit_is_whole_and_one_past_it_is_cut() {
        let mut viewport = window();
        let color = viewport.palette().name;
        let text = "Ctrl+Alt+Shift+Down";
        for cell in [7.8, 8.4, 9.099_999, 11.7, 13.65, 15.6, 17.55] {
            viewport.interface.cell_width = cell;
            // The size of the text says nothing of the rounding here.
            viewport.text.cell_width = 100.0 * cell;
            for right in 400..2600_u16 {
                let right = f32::from(right);
                let drawn = |left: f32| {
                    let mut glyphs = Vec::new();
                    put(
                        &mut glyphs,
                        &viewport.interface,
                        text,
                        left,
                        0.0,
                        color,
                        right,
                    );
                    glyphs.len()
                };
                let left = right - width(&viewport.interface, text) * cell;
                assert_eq!(drawn(left), text.len(), "{cell} at {right}");
                assert_eq!(drawn(left + 0.1 * cell), text.len() - 1);
            }
        }
    }

    #[test]
    fn a_cluster_shows_whole_in_its_one_or_two_cells() {
        let viewport = window();
        let color = viewport.palette().name;
        let drawn = |text: &str, limit: f32| {
            let mut glyphs = Vec::new();
            let end = put(
                &mut glyphs,
                &viewport.interface,
                text,
                0.0,
                9.0,
                color,
                limit,
            );
            let glyphs: Vec<_> = glyphs
                .iter()
                .map(|glyph| (glyph.character, glyph.x))
                .collect();
            (glyphs, end)
        };
        // A letter with an accent, a flag, a heart in colour.
        let text = "e\u{301} \u{1F1E8}\u{1F1ED}\u{2764}\u{FE0F}!";
        assert_eq!(width(&viewport.interface, text), 7.0);
        let (glyphs, end) = drawn(text, f32::MAX);
        assert_eq!(
            glyphs,
            [
                ('e', 0.0),
                ('\u{301}', 0.0),
                ('\u{1F1E8}', 16.0),
                ('\u{1F1ED}', 16.0),
                ('\u{2764}', 32.0),
                ('\u{FE0F}', 32.0),
                ('!', 48.0),
            ]
        );
        assert_eq!(end, 56.0);
        // Nothing of a cluster shows that has no room.
        assert_eq!(drawn(text, 47.0), (glyphs[..4].to_vec(), 32.0));
        // An accent without a letter sits on a space.
        let alone = [(' ', 0.0), ('\u{301}', 0.0)];
        for text in ["\u{301}", " \u{301}"] {
            assert_eq!(drawn(text, f32::MAX), (alone.to_vec(), 8.0));
        }
        // So does a skin tone after a space, whose one cell it gets.
        let tone = vec![(' ', 0.0), ('\u{1F3FD}', 0.0)];
        assert_eq!(drawn(" \u{1F3FD}", f32::MAX), (tone, 8.0));
    }

    #[test]
    fn a_plain_text_shows_as_one_that_goes_by_clusters() {
        let viewport = window();
        let color = viewport.palette().name;
        let drawn = |text: &str, limit: f32| {
            let mut glyphs = Vec::new();
            let end = put(
                &mut glyphs,
                &viewport.interface,
                text,
                4.0,
                9.0,
                color,
                limit,
            );
            (glyphs, end)
        };
        for text in ["", "a", "name.txt", "  two  words ", "{a|b}~"] {
            // The letter at its end is not one of the plain ones.
            let longer = format!("{text}\u{e9}");
            let font = &viewport.interface;
            assert_eq!(width(font, text) + 1.0, width(font, &longer), "{text:?}");
            // As much of it shows for every limit up to its end.
            for limit in 0..=4 + 8 * u8::try_from(text.len()).expect("a short text") {
                let limit = f32::from(limit);
                assert_eq!(
                    drawn(text, limit),
                    drawn(&longer, limit),
                    "{text:?} to {limit}"
                );
            }
            let (mut glyphs, end) = drawn(&longer, f32::MAX);
            glyphs.pop();
            assert_eq!(drawn(text, f32::MAX), (glyphs, end - 8.0), "{text:?}");
        }
    }

    #[test]
    fn a_ruler_finds_the_cells_of_the_bytes() {
        // Bytes 0, 1 to 3, 4 to 6, 7 and 8 to 15; cells 0, 1, 2 and 3, 4, 5
        // and 6.
        let text = "ae\u{301}\u{6F22}b\u{1F1E8}\u{1F1ED}";
        let mut ruler = Ruler::over(window().interface, text);
        assert_eq!((ruler.before(0), ruler.up_to(1)), (0.0, 1.0));
        // From the letter without its accent, and the accent alone.
        assert_eq!((ruler.before(1), ruler.up_to(2)), (1.0, 2.0));
        assert_eq!((ruler.before(2), ruler.up_to(4)), (1.0, 2.0));
        assert_eq!((ruler.before(4), ruler.up_to(8)), (2.0, 5.0));
        assert_eq!((ruler.before(12), ruler.up_to(16)), (5.0, 7.0));
        assert_eq!((ruler.before(16), ruler.up_to(16)), (7.0, 7.0));
        // An empty range, and one that skips a few.
        let mut ruler = Ruler::over(window().interface, text);
        assert_eq!((ruler.before(7), ruler.up_to(7)), (4.0, 4.0));
        assert_eq!((ruler.before(8), ruler.up_to(9)), (5.0, 7.0));
    }

    #[test]
    fn a_text_without_room_ends_with_an_ellipsis() {
        for (text, room, shown) in [
            ("one two", 7.0, "one two"),
            ("one two", 6.9, "one t\u{2026}"),
            // No space stands before it.
            ("one two", 5.0, "one\u{2026}"),
            // A wide character takes two cells.
            ("\u{6F22}\u{5B57}", 4.0, "\u{6F22}\u{5B57}"),
            ("\u{6F22}\u{5B57}", 3.0, "\u{6F22}\u{2026}"),
            ("\u{6F22}\u{5B57}", 2.0, "\u{2026}"),
            // An accent goes with its letter.
            ("ne\u{301}e\u{301}", 3.0, "ne\u{301}e\u{301}"),
            ("ne\u{301}e\u{301}", 2.9, "n\u{2026}"),
            ("one", 0.0, "\u{2026}"),
            ("", 0.0, ""),
        ] {
            let font = &window().interface;
            assert_eq!(fitted(font, text, room), shown, "{text:?} in {room}");
        }
    }

    #[test]
    fn a_text_breaks_into_rows_between_its_words() {
        for (text, room, most, rows) in [
            ("one two three", 13.0, 3, &["one two three"][..]),
            ("one two three", 12.0, 3, &["one two", "three"]),
            // The space at the end of a row needs no room.
            ("one two three", 7.0, 3, &["one two", "three"]),
            ("one two three", 6.0, 3, &["one", "two", "three"]),
            ("one two three", 6.0, 2, &["one", "two t\u{2026}"]),
            ("one two three", 12.0, 1, &["one two thr\u{2026}"]),
            // A word that is longer than a row.
            ("a longest b", 4.0, 5, &["a", "long", "est", "b"]),
            (
                "\u{6F22}\u{5B57}\u{6F22}",
                5.0,
                3,
                &["\u{6F22}\u{5B57}", "\u{6F22}"],
            ),
            // Without room for one character.
            ("one two", 0.0, 3, &["\u{2026}"]),
            ("", 0.0, 3, &[""]),
        ] {
            assert_eq!(
                in_rows(&window().interface, text, room, most),
                rows,
                "{text:?} in {room}"
            );
        }
    }

    #[test]
    fn a_path_in_rows_ends_them_behind_folders() {
        let long = r"C:\tides\harbour\a.txt";
        let spaced = r"C:\Program Files\Bracefly";
        for (path, room, rows) in [
            (long, 22.0, &[long][..]),
            (long, 17.0, &[r"C:\tides\harbour\", "a.txt"]),
            (long, 16.0, &[r"C:\tides\", r"harbour\a.txt"]),
            ("/srv/tides/a.txt", 11.0, &["/srv/tides/", "a.txt"]),
            // A space ends a row only in a name that has no room in one.
            (spaced, 18.0, &[r"C:\Program Files\", "Bracefly"]),
            (spaced, 10.0, &[r"C:\", "Program", r"Files\", "Bracefly"]),
            ("harbourmaster", 8.0, &["harbourm", "aster"]),
        ] {
            assert_eq!(
                path_in_rows(&window().interface, path, room, 9),
                rows,
                "{path} in {room}"
            );
        }
    }

    #[test]
    fn letters_with_widths_of_their_own_follow_each_other_closely() {
        let mut viewport = window();
        viewport.interface.widths = Some(uneven());
        let font = &viewport.interface;
        // Half a cell for i, l and the space, one and a half for m; a wide
        // sign keeps its two, and Greek, which the font lacks, its one.
        for (text, cells) in [
            ("il m", 3.0),
            ("mimi", 4.0),
            ("mi\u{301}", 2.0),
            ("\u{6F22}i", 2.5),
            ("\u{3BB}i", 1.5),
        ] {
            assert!((width(font, text) - cells).abs() < 1e-3, "{text:?}");
        }
        let color = viewport.palette().name;
        let places = |text: &str, limit: f32| -> (Vec<f32>, f32) {
            let mut glyphs = Vec::new();
            let end = put(
                &mut glyphs,
                &viewport.interface,
                text,
                10.0,
                9.0,
                color,
                limit,
            );
            (glyphs.iter().map(|glyph| glyph.x).collect(), end)
        };
        assert_eq!(places("il m", f32::MAX), (vec![10.0, 14.0, 22.0], 34.0));
        // The same by clusters, and up to a limit.
        let accent = places("il m\u{301}", f32::MAX);
        assert_eq!(accent, (vec![10.0, 14.0, 22.0, 22.0], 34.0));
        assert_eq!(places("il m", 33.0), (vec![10.0, 14.0], 22.0));
        let mut ruler = Ruler::over(viewport.interface, "mil");
        assert!((ruler.before(1) - 1.5).abs() < 1e-3 && (ruler.up_to(2) - 2.0).abs() < 1e-3);
        // As many letters as have room, whatever their number.
        assert_eq!(fitted(font, "ililililil", 5.0), "ililililil");
        assert_eq!(fitted(font, "ilililililm", 4.0), "ililil\u{2026}");
        assert_eq!(in_rows(font, "il il mm", 2.5, 3), ["il il", "m", "m"]);
    }

    #[test]
    fn the_measures_of_a_window_are_those_of_its_interface() {
        // The font of the text has no say, even where its cells are the same.
        let viewport = Viewport {
            interface: FontMetrics {
                widths: Some(uneven()),
                ..window().interface
            },
            ..window()
        };
        assert_eq!(width(&viewport.text, "ill"), 3.0);
        assert_eq!(width(&viewport.interface, "ill"), 1.5);
    }
}
