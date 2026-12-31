//! The grid of the text area: how the characters of a row lie in cells, a
//! grapheme cluster at a time, and which rows and cells the window shows. What
//! lies in a row is laid out from the first cluster that shows in it, so that
//! only finding that cluster goes over the row before it. Runs of plain
//! characters are passed over in blocks, and in a very long line whole nodes of
//! the rope whose characters take a cell each.

use std::ops::Range;

use super::TextView;
use super::rows::Row;
use crate::frame::Viewport;
use crate::rope::{Chunks, Evenness};
use crate::unicode::{self, Segmenter, is_plain};

/// How many bytes are looked at together for plain characters.
#[cfg(not(test))]
const BLOCK: usize = 64;
/// The chunks of a rope are short under test, and so are the blocks.
#[cfg(test)]
const BLOCK: usize = 8;
/// How many where a block of that size has another character among them.
const SMALL_BLOCK: usize = BLOCK / 4;

/// The length of the blocks of `SIZE` bytes that `bytes` starts with and that
/// have only plain characters. There is no way out in the middle of a block,
/// so that the compiler can look at many bytes at once.
fn plain_blocks<const SIZE: usize>(bytes: &[u8]) -> usize {
    let (blocks, _) = bytes.as_chunks::<SIZE>();
    let has_only_plain = |block: &&[u8; SIZE]| {
        let each = block.iter().map(|&byte| is_plain(char::from(byte)));
        each.fold(true, |all, plain| all & plain)
    };
    blocks.iter().take_while(has_only_plain).count() * SIZE
}

/// Lays out the characters of a line in cells, a grapheme cluster at a time: a
/// tab reaches the next tab stop, and any other cluster takes one or two, by
/// the rule of [`unicode::cells`]. None takes no cell at all, so what shows of
/// a line has an end.
struct Layout {
    segmenter: Segmenter,
    /// The cells from one tab stop to the next.
    tab_width: usize,
    /// The cell where the current cluster starts.
    column: usize,
    /// The cells the current cluster takes.
    width: usize,
}

impl Layout {
    /// A layout from the start of a cluster in cell `column`.
    fn at(column: usize, tab_width: usize) -> Self {
        Self {
            segmenter: Segmenter::new(),
            tab_width,
            column,
            width: 0,
        }
    }

    /// Takes the next character of the line; returns the cell where its
    /// cluster starts and whether the character starts that cluster.
    fn next(&mut self, character: char) -> (usize, bool) {
        if self.segmenter.next(character) {
            self.column += self.width;
            self.width = match character {
                '\t' => self.tab_width - self.column % self.tab_width,
                _ if unicode::is_wide(character) => 2,
                _ => 1,
            };
            (self.column, true)
        } else {
            if unicode::is_widening(character) {
                self.width = self.width.max(2);
            }
            (self.column, false)
        }
    }

    /// The cell after the clusters so far.
    const fn end(&self) -> usize {
        self.column + self.width
    }

    /// Takes the plain characters that `text` starts with, at most `most`;
    /// returns how many. Each is a byte and a cluster with one cell, except
    /// that the first one may join the cluster before it. A single one is
    /// left to [`Self::next`], so that the last one taken starts a cluster.
    fn pass_plain(&mut self, text: &str, most: usize) -> usize {
        let plain = |byte: &u8| is_plain(char::from(*byte));
        let bytes = &text.as_bytes()[..text.len().min(most)];
        if !bytes.first().is_some_and(plain) {
            return 0;
        }
        // In blocks, then in small ones, and then byte by byte up to the first
        // one that is not plain.
        let mut length = plain_blocks::<BLOCK>(bytes);
        length += plain_blocks::<SMALL_BLOCK>(&bytes[length..]);
        length += bytes[length..]
            .iter()
            .take_while(|byte| plain(byte))
            .count();
        if length < 2 {
            return 0;
        }
        self.pass(length);
        length
    }

    /// Takes `count` characters, at least one, of which each takes a cell of
    /// its own, but that the first one may join the cluster before it.
    fn pass(&mut self, count: usize) {
        self.next(' ');
        if count > 1 {
            self.column = self.end() + count - 2;
            self.width = 1;
        }
    }
}

/// Goes over a piece of a line from a cluster boundary on, with the cells of
/// what it went over.
pub(super) struct Walk<'a> {
    /// The chunks of a rope that the walk goes on in.
    chunks: Option<Chunks<'a>>,
    /// What is left of the chunk that the walk is in.
    rest: &'a str,
    /// The byte after what the walk went over.
    index: usize,
    layout: Layout,
}

impl<'a> Walk<'a> {
    /// A walk over `text`, which starts at byte `index`, a cluster boundary,
    /// in cell `cell`.
    pub(super) fn over(text: &'a str, index: usize, cell: usize, tab_width: usize) -> Self {
        Self {
            chunks: None,
            rest: text,
            index,
            layout: Layout::at(cell, tab_width),
        }
    }

    /// Passes over whole nodes of the rope that come next, if their
    /// characters take a cell each and are fewer than `most`, so that there is
    /// at least one more before what lies `most` cells ahead.
    fn pass_nodes(&mut self, most: usize) -> bool {
        let Some(chunks) = self.chunks.as_mut().filter(|_| self.rest.is_empty()) else {
            return false;
        };
        let (bytes, count) = chunks.pass(Evenness::InCells, most);
        if count == 0 {
            return false;
        }
        self.layout.pass(count);
        self.index += bytes;
        true
    }

    /// Passes over at most `most` plain characters that come next, if there
    /// are two or more; returns whether it did.
    fn pass_plain(&mut self, most: usize) -> bool {
        self.fill();
        let passed = self.layout.pass_plain(self.rest, most);
        self.rest = &self.rest[passed..];
        self.index += passed;
        passed > 0
    }

    /// Goes on to the cluster that takes `cell`, at least to the one that
    /// comes next, and to the first character after it. Returns the byte and
    /// the cell where it starts and those where the next cluster does. At the
    /// end of the piece both are its end when nothing in it takes the cell.
    /// For a walk that stands inside a cluster, as after another `find`, the
    /// first byte is only right when it goes on to another one.
    pub(super) fn find(&mut self, cell: usize) -> [(usize, usize); 2] {
        // Where the cluster starts that the walk is in.
        let mut cluster = (self.index, self.layout.column);
        loop {
            // The cell lies after the characters passed over, and that by more
            // than one after those of whole nodes: one of the next characters
            // starts the cluster that takes it.
            self.pass_nodes(cell.saturating_sub(self.layout.end()));
            if self.pass_plain(cell.saturating_sub(self.layout.end())) {
                cluster = (self.index - 1, self.layout.column);
            }
            let Some((index, _, column, starts)) = self.next() else {
                break;
            };
            if starts {
                if column > cell {
                    return [cluster, (index, column)];
                }
                cluster = (index, column);
            }
        }
        let end = (self.index, self.layout.end());
        [if end.1 > cell { cluster } else { end }, end]
    }

    /// The cluster boundary nearest to `cell`, at most the end of the piece.
    /// Past the middle of a wide cluster such as a tab, it is the boundary
    /// after it.
    pub(super) fn nearest(mut self, cell: usize) -> usize {
        let Piece { bytes, cells } = Piece::between(self.find(cell));
        if cell.saturating_sub(cells.start) > cells.len() / 2 {
            bytes.end
        } else {
            bytes.start
        }
    }

    /// The start of the cluster that `cell` is in, or the end of the piece.
    pub(super) fn under(mut self, cell: usize) -> usize {
        Piece::between(self.find(cell)).bytes.start
    }

    /// The cell after the end of the piece.
    pub(super) fn last_cell(mut self) -> usize {
        while self.pass_nodes(usize::MAX) || self.pass_plain(usize::MAX) || self.next().is_some() {}
        self.layout.end()
    }

    /// Goes to the next chunk at the end of one.
    fn fill(&mut self) {
        while self.rest.is_empty()
            && let Some(chunk) = self.chunks.as_mut().and_then(Iterator::next)
        {
            self.rest = chunk;
        }
    }
}

/// The characters, each with its byte offset, the cell where its cluster
/// starts and whether it starts that cluster.
impl Iterator for Walk<'_> {
    type Item = (usize, char, usize, bool);

    fn next(&mut self) -> Option<Self::Item> {
        self.fill();
        let mut characters = self.rest.chars();
        let character = characters.next()?;
        self.rest = characters.as_str();
        let (cell, starts) = self.layout.next(character);
        let index = self.index;
        self.index += character.len_utf8();
        Some((index, character, cell, starts))
    }
}

/// A piece of a line from one cluster boundary to another, with the cells it
/// takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) bytes: Range<usize>,
    pub(super) cells: Range<usize>,
}

impl Piece {
    /// The piece between two cluster boundaries, each a byte and a cell.
    const fn between([start, end]: [(usize, usize); 2]) -> Self {
        Self {
            bytes: start.0..end.0,
            cells: start.1..end.1,
        }
    }
}

/// A row in the window and the piece of it that shows.
#[derive(Clone, Debug)]
pub(super) struct Shown {
    pub(super) row: Row,
    /// The top edge, in physical pixels from the top of the text area;
    /// negative when the row is cut off there.
    pub(super) top: f32,
    /// The clusters of which at least a part shows.
    pub(super) piece: Piece,
}

impl Shown {
    /// The bytes that show, with the line ending when the end of the row
    /// does.
    pub(super) const fn bytes(&self) -> Range<usize> {
        let end = if self.piece.bytes.end == self.row.bytes.end {
            self.row.end
        } else {
            self.piece.bytes.end
        };
        self.piece.bytes.start..end
    }
}

/// The rows and the cells that a window shows.
#[derive(Clone, Debug)]
pub(super) struct Grid {
    pub(super) rows: Vec<Shown>,
    /// The left edge of the first cell of the rows, in physical pixels;
    /// left of the text area when the window is scrolled sideways.
    left: f64,
    cell_width: f64,
}

impl Grid {
    /// The left edge of `cell`, in physical pixels.
    pub(super) fn x(&self, cell: usize) -> f32 {
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            reason = "cells are far below 2^52, and those of the window near it"
        )]
        let x = (self.left + cell as f64 * self.cell_width) as f32;
        x
    }

    /// The rows with a part of `range`, each with its line ending.
    pub(super) fn rows_with(&self, range: &Range<usize>) -> impl Iterator<Item = &Shown> {
        let first = self
            .rows
            .partition_point(|shown| shown.row.end <= range.start);
        self.rows[first..]
            .iter()
            .take_while(|shown| shown.row.bytes.start < range.end)
    }
}

impl TextView {
    /// The rows and cells of the window `viewport`.
    pub(super) fn grid(&self, viewport: &Viewport) -> Grid {
        let cells = self.shown_cells(viewport);
        let left = f64::from(self.text_left(viewport)) - self.shift(viewport);
        self.grid_of(self.shown_rows(viewport), &cells, left, viewport)
    }

    /// The grid of `rows`, each with its top edge, of which `cells` show; the
    /// first cell begins at `left`.
    pub(super) fn grid_of(
        &self,
        rows: impl Iterator<Item = (Row, f32)>,
        cells: &Range<usize>,
        left: f64,
        viewport: &Viewport,
    ) -> Grid {
        let rows = rows.map(|(row, top)| Shown {
            piece: self.piece_in(&row, cells),
            row,
            top,
        });
        Grid {
            rows: rows.collect(),
            left,
            cell_width: f64::from(viewport.text.cell_width),
        }
    }

    /// A walk over `bytes`, a piece of a line that starts at a cluster
    /// boundary, in cell `cell`.
    pub(super) fn walk(&self, bytes: Range<usize>, cell: usize) -> Walk<'_> {
        Walk {
            index: bytes.start,
            chunks: Some(self.text.chunks_to_pass(bytes)),
            rest: "",
            layout: Layout::at(cell, self.tab_width()),
        }
    }

    /// The cell that byte `index`, a cluster boundary, starts in, on its
    /// line.
    pub(super) fn column_of(&self, index: usize) -> usize {
        let start = self.text.line_to_byte(self.text.byte_to_line(index));
        self.walk(start..index, 0).last_cell()
    }

    /// The cluster boundary on `line` nearest to cell `column`, at most the
    /// end of the line's content.
    pub(super) fn byte_at_column(&self, line: usize, column: usize) -> usize {
        self.walk(self.content(line), 0).nearest(column)
    }

    /// The cluster of `row` that takes `cell`; when the row ends before that,
    /// an empty piece at its end.
    pub(super) fn cluster_in(&self, row: &Row, cell: usize) -> Piece {
        Piece::between(self.walk(row.bytes.clone(), row.cell).find(cell))
    }

    /// The clusters of `row` that take one of `cells`; when it ends before
    /// them, an empty piece at its end.
    fn piece_in(&self, row: &Row, cells: &Range<usize>) -> Piece {
        let mut walk = self.walk(row.bytes.clone(), row.cell);
        let [first, mut after] = walk.find(cells.start);
        if after.1 < cells.end {
            [_, after] = walk.find(cells.end - 1);
        }
        Piece::between([first, after])
    }

    /// The cells at which the bytes `offsets` of a row start, in their
    /// order, found in one pass over `piece`, the part of the row that
    /// shows; the offsets do not go down, and none lies after the end of the
    /// row's content. For a byte before the piece it is a cell before it,
    /// and for one after the piece a cell after it: out of sight, and so is
    /// an edge drawn there.
    pub(super) fn columns_in(&self, piece: &Piece, offsets: &[usize]) -> Vec<usize> {
        let mut walk = self.walk(piece.bytes.clone(), piece.cells.start);
        offsets
            .iter()
            .map(|&offset| {
                if offset < piece.bytes.start {
                    return piece.cells.start.saturating_sub(1);
                }
                if offset > piece.bytes.end {
                    return piece.cells.end + 1;
                }
                while walk.index < offset {
                    if !walk.pass_plain(offset - walk.index) {
                        walk.next();
                    }
                }
                walk.layout.end()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{BLOCK, Layout, Piece, TextView};
    use crate::indentation::Level;
    use crate::testing::{Random, unwrapped, viewport};

    /// Texts that lie in cells in every way: plain runs shorter and longer
    /// than a block, tabs, wide characters, clusters of several characters
    /// (an accent, a flag, an emoji by its variation selector, a sequence
    /// with a joiner, a sign that goes before a character, a syllable of
    /// three parts), characters that join whatever stands before them, a
    /// digit that the variation selector widens among them, and characters
    /// without a cell.
    const PARTS: [&str; 20] = [
        "a",
        " ",
        "if x {}",
        "0123456789012345678901234567890123456789012345678901234567890123",
        "a line of code that is longer than a block of plain characters, and not a little",
        "Gr\u{FC}sse f\u{FC}r \u{AB}alle\u{BB}, die nicht l\u{E4}nger warten m\u{F6}chten \u{2013} \
         mehr als ein Kn\u{E4}uel aus Buchstaben, so viel f\u{FC}r heute \u{2026}",
        "\t",
        "\t\t",
        "\u{4E2D}\u{6587}",
        "\u{E4}\u{F6}\u{FC}",
        "e\u{301}",
        "\u{1F1E8}\u{1F1ED}",
        "\u{2764}\u{FE0F}",
        "\u{1F469}\u{200D}\u{1F4BB}",
        "\u{600}",
        "\u{1100}\u{1161}\u{11A8}",
        "\u{FE0F}",
        "\u{301}",
        "\u{200D}",
        "\r",
    ];

    /// The clusters of `line` with their bytes and cells, found character by
    /// character from its start.
    fn clusters(line: &str, tab_width: usize) -> Vec<Piece> {
        let mut clusters: Vec<Piece> = Vec::new();
        let mut layout = Layout::at(0, tab_width);
        for (index, character) in line.char_indices() {
            let (cell, starts) = layout.next(character);
            let bytes = index..index + character.len_utf8();
            if starts {
                clusters.push(Piece {
                    bytes,
                    cells: cell..layout.end(),
                });
            } else if let Some(cluster) = clusters.last_mut() {
                cluster.bytes.end = bytes.end;
                cluster.cells.end = layout.end();
            }
        }
        clusters
    }

    /// The piece of a line of `clusters` that shows in `cells`: from the
    /// first to the last cluster that takes one of them.
    fn piece(clusters: &[Piece], cells: &Range<usize>) -> Piece {
        let end = clusters
            .last()
            .map_or((0, 0), |last| (last.bytes.end, last.cells.end));
        let first = clusters
            .iter()
            .position(|cluster| cluster.cells.end > cells.start);
        let Some(first) = first else {
            return Piece {
                bytes: end.0..end.0,
                cells: end.1..end.1,
            };
        };
        let after = clusters[first..]
            .iter()
            .find(|cluster| cluster.cells.start >= cells.end);
        let end = after.map_or(end, |after| (after.bytes.start, after.cells.start));
        let start = &clusters[first];
        Piece {
            bytes: start.bytes.start..end.0,
            cells: start.cells.start..end.1,
        }
    }

    fn moved(piece: &Piece, start: usize) -> Piece {
        Piece {
            bytes: piece.bytes.start + start..piece.bytes.end + start,
            cells: piece.cells.clone(),
        }
    }

    /// Compares everything that is found in a line with what the clusters
    /// say that were found one after the other.
    fn check(view: &TextView, line: usize, text: &str, random: &mut Random) {
        let start = view.text.line_to_byte(line);
        // Unwrapped the row is the line.
        let row = view.rows(&viewport(160)).on_line(line, start);
        let clusters = clusters(text, view.tab_width());
        let columns = clusters.last().map_or(0, |last| last.cells.end);
        for cluster in &clusters {
            let at = start + cluster.bytes.start;
            assert_eq!(view.column_of(at), cluster.cells.start, "{text:?} at {at}");
        }
        assert_eq!(view.column_of(start + text.len()), columns, "{text:?}");
        for _ in 0..12 {
            let cell = random.below(columns + 6);
            let found = view.cluster_in(&row, cell);
            let expected = moved(&piece(&clusters, &(cell..cell + 1)), start);
            // A cluster without a cell at the place belongs to neither.
            assert_eq!(found.cells, expected.cells, "{text:?}, cell {cell}");
            let holds = clusters
                .iter()
                .find(|cluster| cluster.cells.contains(&cell));
            assert_eq!(
                found,
                holds.map_or_else(|| expected.clone(), |cluster| moved(cluster, start)),
                "{text:?}, cell {cell}"
            );
            let nearest = match holds {
                Some(cluster) if cell - cluster.cells.start > cluster.cells.len() / 2 => {
                    cluster.bytes.end
                }
                Some(cluster) => cluster.bytes.start,
                None => text.len(),
            };
            assert_eq!(
                view.byte_at_column(line, cell),
                start + nearest,
                "{text:?}, cell {cell}"
            );
            let cells = cell..cell + 1 + random.below(50);
            let shown = view.piece_in(&row, &cells);
            let expected = piece(&clusters, &cells);
            assert_eq!(shown, moved(&expected, start), "{text:?}, cells {cells:?}");
            // The places of clusters and of a byte inside of one or two.
            let mut places: Vec<usize> = (0..6)
                .map(|_| match clusters.get(random.below(clusters.len() + 1)) {
                    Some(cluster) => cluster.bytes.start,
                    None => text.len(),
                })
                .collect();
            places.sort_unstable();
            let offsets: Vec<usize> = places.iter().map(|place| start + place).collect();
            let expected: Vec<usize> = places
                .iter()
                .map(|&place| {
                    if place < expected.bytes.start {
                        expected.cells.start.saturating_sub(1)
                    } else if place > expected.bytes.end {
                        expected.cells.end + 1
                    } else {
                        let cluster = clusters.iter().find(|cluster| cluster.bytes.start == place);
                        cluster.map_or(columns, |cluster| cluster.cells.start)
                    }
                })
                .collect();
            assert_eq!(
                view.columns_in(&shown, &offsets),
                expected,
                "{text:?}: {places:?}"
            );
        }
    }

    /// Passing fewer would find the same places, only slower.
    #[test]
    fn plain_characters_are_passed_all_at_once() {
        for length in 0..=3 * BLOCK {
            let text = format!("{}\u{4E2D}\u{6587} and more", "x".repeat(length));
            for most in 0..=length + 3 {
                let passed = Layout::at(0, 4).pass_plain(&text, most);
                let count = length.min(most);
                let expected = if count < 2 { 0 } else { count };
                assert_eq!(passed, expected, "{length} characters, at most {most}");
            }
        }
    }

    #[test]
    fn what_shows_of_a_line_is_found_as_by_going_over_it() {
        let mut random = Random(0x8A_2141);
        // Some lines have enough text for whole nodes above the chunks.
        for most in [9; 400].into_iter().chain([60; 8]) {
            let lines: Vec<String> = (0..3)
                .map(|_| {
                    let parts = random.below(most);
                    (0..parts).map(|_| random.pick(&PARTS)).collect()
                })
                .collect();
            // A carriage return at the end of a line would belong to its
            // ending.
            let lines: Vec<&str> = lines
                .iter()
                .map(|line| line.trim_end_matches('\r'))
                .collect();
            let mut view = unwrapped(&lines.join("\n"));
            view.choose_level(Level::Tab(random.pick(&[1, 2, 3, 4, 8])));
            for (line, text) in lines.iter().enumerate() {
                check(&view, line, text, &mut random);
            }
        }
    }
}
