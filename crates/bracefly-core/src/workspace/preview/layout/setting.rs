//! The setting of a text in rows: its words one after the other, with their looks, links and
//! pictures, as far as each row has room.

use crate::frame::Rect;
use crate::markdown::{Align, Look, Part, Picture, Target};
use crate::unicode;
use crate::workspace::label;
use crate::workspace::sheet::Style;

use super::{
    CELL_SIDE, Line, PAD, PLAIN, Piece, Place, Run, Shape, Shown, TRIFLE, Tone, Writer, fitting,
    is_boxed, lean, looking,
};
/// The words of a text, each with how many bytes of blanks stand behind it. A row can
/// end behind every one of them: at a blank, behind a hyphen or a slash between two
/// letters, and beside a sign that takes two cells.
pub(super) struct Words<'t>(pub(super) &'t str);

/// Where the first word of `text` ends; at once where a blank is first.
fn end_of_word(text: &str) -> usize {
    let mut before: Option<char> = None;
    let mut signs = text.char_indices().peekable();
    while let Some((at, own)) = signs.next() {
        if own == ' ' {
            return at;
        }
        if !unicode::is_plain(own) && unicode::is_wide(own) {
            if at > 0 {
                return at;
            }
            let cluster = unicode::clusters(text).next();
            return cluster.map_or(text.len(), str::len);
        }
        let next = signs.peek().map(|(_, next)| *next);
        let is_between =
            before.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphabetic);
        if matches!(own, '-' | '/' | '\u{2013}') && is_between {
            return at + own.len_utf8();
        }
        before = Some(own);
    }
    text.len()
}

/// What sets letters and pictures in rows.
pub(super) struct Setter<'w, 'a> {
    writer: &'w mut Writer<'a>,
    style: Style,
    place: Place,
    align: Align,
    /// What stands in the row so far, from its left edge on.
    pieces: Vec<Piece>,
    pictures: Vec<(Shown, bool)>,
    x: f32,
    /// The blanks behind that, which count once something follows them in the row.
    blank: f32,
    /// The word that waits for its place, which can be made of several runs.
    word: Vec<Piece>,
    length: f32,
    /// The link of the last run, and its number among all of them.
    link: Option<(Target, usize)>,
}

impl<'t> Iterator for Words<'t> {
    type Item = (&'t str, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let text = self.0;
        if text.is_empty() {
            return None;
        }
        let end = end_of_word(text);
        let rest = &text[end..];
        let blanks = rest.len() - rest.trim_start_matches(' ').len();
        self.0 = &rest[blanks..];
        Some((&text[..end], blanks))
    }
}

impl<'w, 'a> Setter<'w, 'a> {
    pub(super) const fn new(
        writer: &'w mut Writer<'a>,
        style: Style,
        place: Place,
        align: Align,
    ) -> Self {
        Self {
            writer,
            style,
            place,
            align,
            pieces: Vec::new(),
            pictures: Vec::new(),
            x: 0.0,
            blank: 0.0,
            word: Vec::new(),
            length: 0.0,
            link: None,
        }
    }

    /// The number of the link that leads to `target`, one for all runs that lie beside
    /// each other in it.
    fn number_of(&mut self, target: Option<&Target>) -> Option<usize> {
        let Some(target) = target else {
            self.link = None;
            return None;
        };
        if let Some((last, number)) = &self.link
            && std::sync::Arc::ptr_eq(last, target)
        {
            return Some(*number);
        }
        let links = &mut self.writer.laid.links;
        links.push(Target::clone(target));
        let number = links.len() - 1;
        self.link = Some((Target::clone(target), number));
        Some(number)
    }

    pub(super) fn add(&mut self, part: &Part) {
        match part {
            Part::Break => {
                self.place_word();
                self.end_row();
            }
            Part::Picture(picture) => self.picture(picture),
            Part::Run(run) => {
                let link = self.number_of(run.link.as_ref());
                self.run(&run.text, run.look, link);
            }
        }
    }

    fn run(&mut self, text: &str, look: Look, link: Option<usize>) {
        let style = looking(self.style, look);
        let font = self.writer.fonts.font(style);
        let pad = if is_boxed(look) {
            self.writer.px(PAD)
        } else {
            0.0
        };
        let laid = &mut self.writer.laid;
        let before = self.word.last();
        let before = before.map(|last| (&laid.text[last.text.clone()], laid.runs[last.run].style));
        self.length += lean(before, text, style) * style.size * self.writer.fonts.unit;
        laid.runs.push(Run {
            style,
            look,
            tone: self.writer.tone,
            link,
        });
        let run = laid.runs.len() - 1;
        let mut from = laid.text.len();
        laid.text.push_str(text);
        let blank = font.width_of(' ') * font.cell_width;
        self.length += pad;
        for (word, blanks) in Words(text) {
            if !word.is_empty() {
                let width = label::width(&font, word) * font.cell_width;
                self.word.push(Piece {
                    run,
                    text: from..from + word.len(),
                    x: self.length,
                    width,
                });
                self.length += width;
            }
            from += word.len() + blanks;
            if from < self.writer.laid.text.len() || blanks > 0 {
                self.place_word();
            }
            #[expect(clippy::cast_precision_loss, reason = "a few blanks")]
            let width = blanks as f32 * blank;
            self.blank += width;
        }
        self.length += pad;
    }

    fn picture(&mut self, picture: &Picture) {
        self.place_word();
        let link = self.number_of(picture.link.as_ref());
        let (width, height) = self.writer.size_of(picture, self.place.width);
        let source = Target::clone(self.writer.source_of(picture));
        let shows = matches!(self.writer.sizes.get(&source), Some(Some(_)));
        let blank = if self.x > 0.0 { self.blank } else { 0.0 };
        if self.x > 0.0 && self.x + blank + width > self.place.width + TRIFLE {
            self.end_row();
        }
        let blank = if self.x > 0.0 { self.blank } else { 0.0 };
        self.blank = 0.0;
        let shown = Shown {
            source,
            area: Rect {
                x: self.x + blank,
                y: 0.0,
                width,
                height,
            },
            link,
        };
        self.x += blank + width;
        self.pictures.push((shown, shows));
        if !shows && !picture.name.is_empty() {
            // Its name stands in its room.
            let name = picture.name.replace('\n', " ");
            let side = self.writer.px(CELL_SIDE);
            let font = self.writer.fonts.font(PLAIN);
            let room = (2.0f32.mul_add(-side, width) / font.cell_width).max(0.0);
            let name = label::fitted(&font, &name, room + TRIFLE).into_owned();
            let laid = &mut self.writer.laid;
            laid.runs.push(Run {
                style: PLAIN,
                look: Look::PLAIN,
                tone: Tone::Dim,
                link,
            });
            let from = laid.text.len();
            laid.text.push_str(&name);
            self.pieces.push(Piece {
                run: laid.runs.len() - 1,
                text: from..from + name.len(),
                x: self.x - width + side,
                width: label::width(&font, &name) * font.cell_width,
            });
        }
    }

    /// Puts the word that waits into the row, or into the next one where this has no
    /// room for it.
    fn place_word(&mut self) {
        let length = std::mem::take(&mut self.length);
        let word = std::mem::take(&mut self.word);
        if word.is_empty() {
            // The room at the ends of an empty run.
            self.blank += length;
            return;
        }
        if self.x > 0.0 && self.x + self.blank + length > self.place.width + TRIFLE {
            self.end_row();
        }
        let start = if self.x > 0.0 {
            self.x + self.blank
        } else {
            0.0
        };
        self.blank = 0.0;
        if start == 0.0 && length > self.place.width + TRIFLE {
            self.place_long(word);
            return;
        }
        for piece in word {
            self.put(Piece {
                x: start + piece.x,
                ..piece
            });
        }
        self.x = start + length;
    }

    /// Puts a word that is longer than a row into as many as it takes.
    fn place_long(&mut self, word: Vec<Piece>) {
        for piece in word {
            let style = self.writer.laid.runs[piece.run].style;
            let font = self.writer.fonts.font(style);
            let mut from = piece.text.start;
            while from < piece.text.end {
                let room = (self.place.width - self.x) / font.cell_width;
                let rest = &self.writer.laid.text[from..piece.text.end];
                let mut length = fitting(&font, rest, room);
                if length == 0 {
                    if self.x > 0.0 {
                        self.end_row();
                        continue;
                    }
                    length = unicode::clusters(rest).next().map_or(rest.len(), str::len);
                }
                let width = label::width(&font, &rest[..length]) * font.cell_width;
                self.put(Piece {
                    run: piece.run,
                    text: from..from + length,
                    x: self.x,
                    width,
                });
                self.x += width;
                from += length;
            }
        }
    }

    /// Adds `piece` to the row, to the one before it where both are of one run.
    fn put(&mut self, piece: Piece) {
        if let Some(last) = self.pieces.last_mut()
            && last.run == piece.run
        {
            last.text.end = piece.text.end;
            last.width = piece.x + piece.width - last.x;
        } else {
            self.pieces.push(piece);
        }
    }

    /// Ends the row, which is as high as a line or as the highest picture in it.
    fn end_row(&mut self) {
        let writer = &mut *self.writer;
        let line = writer.px(self.style.line);
        let free = (self.place.width - self.x).max(0.0);
        let before = match self.align {
            Align::Left => 0.0,
            Align::Center => (free / 2.0).round(),
            Align::Right => free.floor(),
        };
        let left = self.place.left + before;
        let has_letters = !self.pieces.is_empty();
        let highest = { self.pictures.iter() }.map(|(own, _)| own.area.height);
        let highest = highest.fold(0.0, f32::max);
        // A picture alone takes no more than its own height.
        let height = if self.pictures.is_empty() || has_letters {
            line.max(highest)
        } else {
            highest
        };
        let top = writer.top;
        for (mut shown, shows) in std::mem::take(&mut self.pictures) {
            shown.area.x += left;
            let below = if shown.area.height < line {
                ((line.min(height) - shown.area.height) / 2.0).round()
            } else {
                0.0
            };
            shown.area.y = top + height - below - shown.area.height;
            if !shows {
                writer.shape(shown.area, Shape::Gap);
            }
            writer.laid.pictures.push(shown);
        }
        if has_letters {
            let font = writer.fonts.font(self.style);
            let mut pieces = std::mem::take(&mut self.pieces);
            for piece in &mut pieces {
                piece.x += left;
            }
            writer.laid.lines.push(Line {
                top: top + height - line,
                height: line,
                baseline: label::baseline_in(&font, top + height - line, line),
                pieces,
            });
        }
        writer.top += height;
        (self.x, self.blank) = (0.0, 0.0);
    }

    /// Ends the text with the row that is open.
    pub(super) fn end(mut self) {
        self.place_word();
        if !(self.pieces.is_empty() && self.pictures.is_empty()) {
            self.end_row();
        }
    }
}
