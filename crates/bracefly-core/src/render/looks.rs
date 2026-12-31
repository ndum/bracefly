//! Which glyphs of which font show a character, a cluster or a word.
//!
//! A character or a cluster takes its glyphs from the font it is set in. When
//! that lacks a part of it, or has it for another number of cells, the system
//! names a font for it, and for an emoji always the one with its colours. A
//! sign that means what a font wants, such as those of a prompt, comes from an
//! installed font that is made for them. A look that is wider than its cells is
//! made smaller, and one that is narrower stands in their middle. What no font
//! has shows as the box of the font itself. In the font of the interface, whose
//! letters have widths of their own, those take the place of the cells.
//!
//! Each look is found once and kept, with its places in the atlases, until a
//! font or its size changes.

use std::collections::HashMap;

use super::{Entry, Face, Fonts, Part, PlacedGlyph, ShapedText};
use crate::frame::{Color, FontMetrics, FontUse, Glyph, Viewport};
use crate::unicode::{self, GraphemeBreak};

/// How many looks and about how many bytes of words are kept before they are
/// all found anew: more than a window shows at once, and fewer in the tests.
pub(super) const MOST_LOOKS: usize = if cfg!(test) { 50 } else { 10_000 };
const MOST_WORDS: usize = if cfg!(test) { 300 } else { 1024 * 1024 };

/// What a word takes in its map beside its characters, about.
const WORD_ENTRY: usize = 64;

/// How many characters of a cluster show. Text that means something has far
/// fewer than 30 marks in a row (UAX #15, section 13), and the time in which a
/// system sets a longer cluster grows with the square of its length, to about a
/// second for 20,000 marks.
const MOST_OF_CLUSTER: usize = unicode::LONGEST as usize;

/// Half the height of the capital letters, in em, about the same in every font
/// for text: a look that is made smaller keeps its middle there.
const MIDDLE: f32 = 0.365;

/// How a character, a cluster or a part of a word looks: glyphs that are drawn
/// as one bitmap.
#[derive(Debug)]
pub(super) struct Look {
    pub(super) face: Face,
    /// The size of its glyphs, in pixels.
    pub(super) size: f32,
    /// Its glyphs, in pixels from the left edge of its first cell.
    pub(super) glyphs: Vec<PlacedGlyph>,
    /// Whether they show in the colours that the font has for them.
    pub(super) in_color: bool,
    /// Where its bitmap lies at each of four positions between two pixels, once
    /// it was drawn there; `None` inside for one without ink.
    pub(super) places: [Option<Option<Entry>>; 4],
}

/// A look where a frame shows it, by its number.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shown {
    pub(super) look: usize,
    pub(super) x: f32,
    pub(super) baseline: f32,
    pub(super) color: Color,
}

impl Shown {
    /// Look `look` in the place and the colour of `glyph`.
    const fn at(glyph: &Glyph, look: usize) -> Self {
        Self {
            look,
            x: glyph.x,
            baseline: glyph.baseline,
            color: glyph.color,
        }
    }
}

/// How many fonts at how many sizes are kept before all are found anew: more than
/// a page shows.
const MOST_FONTS: usize = if cfg!(test) { 6 } else { 48 };

/// A font of the window at a size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Setting {
    face: Face,
    size: f32,
    cell: f32,
    /// The measures of the font, for how many cells a cluster takes.
    font: FontMetrics,
}

impl Setting {
    /// The font `font` of a window with `viewport` at `size` pixels, or at its usual
    /// size there.
    fn of(font: FontUse, size: Option<f32>, viewport: &Viewport, fonts: &mut impl Fonts) -> Self {
        let own = viewport.metrics(font);
        let own = size.map_or(own, |size| own.at(size));
        Self {
            face: fonts.face(font),
            size: own.size,
            cell: own.cell_width,
            // How high a line is says nothing of a letter, and a terminal and a text
            // in the same font have other lines.
            font: FontMetrics {
                line_height: 0.0,
                ascent: 0.0,
                ..own
            },
        }
    }

    /// The pixels from the place of the cluster `text` to that of the next one.
    fn room(&self, text: &str) -> f32 {
        self.font.taken(text) * self.cell
    }
}

/// The looks of a word that differs from its characters one by one, each with
/// the character in whose cell it stands.
type Word = Box<[(usize, usize)]>;

/// The looks that were found in a font of the window, by what they show.
#[derive(Debug)]
struct Found {
    ascii: [Option<usize>; 128],
    characters: HashMap<char, usize>,
    clusters: HashMap<Box<str>, usize>,
    /// The words with ligatures; none for one that looks as its characters do.
    words: HashMap<Box<str>, Option<Word>>,
    /// The glyphs that only words have, by their number and their place.
    parts: HashMap<(u16, [u32; 2]), usize>,
}

impl Default for Found {
    fn default() -> Self {
        Self {
            ascii: [None; 128],
            characters: HashMap::new(),
            clusters: HashMap::new(),
            words: HashMap::new(),
            parts: HashMap::new(),
        }
    }
}

/// Every look that was found, for the fonts of a window.
#[derive(Debug, Default)]
pub(super) struct Looks {
    looks: Vec<Look>,
    /// The fonts of the window at their usual sizes. Everything else hangs off
    /// them, so all of it is found anew when one of them is another one.
    usual: Option<[Setting; 3]>,
    /// The fonts as far as a frame has asked for them, with what was found in each.
    /// Two uses of the same font at the same size are one.
    fonts: Vec<(Setting, Found)>,
    /// How many looks are kept: more than usual where a window shows more at once, which would
    /// otherwise be found anew for every frame.
    most: usize,
    /// Whether every look was forgotten right before the last frame.
    is_fresh: bool,
    /// About how many bytes the words take.
    word_bytes: usize,
    /// The word or the cluster that is looked for, kept for its memory.
    text: String,
}

impl Looks {
    /// Gets ready for a frame in `viewport`; returns whether every look was
    /// forgotten, because a font or its size is another one or there are too
    /// many.
    pub(super) fn prepare(&mut self, viewport: &Viewport, fonts: &mut impl Fonts) -> bool {
        let usual = [FontUse::INTERFACE, FontUse::TEXT, FontUse::TERMINAL];
        let usual = usual.map(|font| Setting::of(font, None, viewport, fonts));
        if std::mem::take(&mut self.is_fresh) {
            // All that is known was in one frame.
            self.most = self.looks.len() + MOST_LOOKS / 2;
        }
        if self.usual != Some(usual)
            || self.looks.len() > self.most.max(MOST_LOOKS)
            || self.fonts.len() > MOST_FONTS
        {
            *self = Self {
                usual: Some(usual),
                is_fresh: true,
                ..Self::default()
            };
            return true;
        }
        if self.word_bytes > MOST_WORDS {
            self.word_bytes = 0;
            for (_, found) in &mut self.fonts {
                found.words.clear();
            }
        }
        false
    }

    /// The number of the font `font` at `size` pixels, or at its usual size.
    pub(super) fn font(
        &mut self,
        font: FontUse,
        size: Option<f32>,
        viewport: &Viewport,
        fonts: &mut impl Fonts,
    ) -> usize {
        let wanted = Setting::of(font, size, viewport, fonts);
        let known = self.fonts.iter().position(|(known, _)| *known == wanted);
        known.unwrap_or_else(|| {
            self.fonts.push((wanted, Found::default()));
            self.fonts.len() - 1
        })
    }

    /// How many fonts it knows.
    #[cfg(test)]
    pub(super) const fn fonts(&self) -> usize {
        self.fonts.len()
    }

    /// The font with the number `font`.
    fn setting(&self, font: usize) -> Setting {
        self.fonts[font].0
    }

    /// Look `number`.
    pub(super) fn get(&self, number: usize) -> &Look {
        &self.looks[number]
    }

    /// Notes where look `number` lies at position `quarter`.
    pub(super) fn keep(&mut self, number: usize, quarter: usize, entry: Option<Entry>) {
        self.looks[number].places[quarter] = Some(entry);
    }

    /// Forgets where every look lies.
    pub(super) fn forget_places(&mut self) {
        for look in &mut self.looks {
            look.places = [None; 4];
        }
    }

    /// Fills `shown` with the looks of the first cluster or, where characters
    /// may join, the first word of `glyphs`, which belong to `part` and are at
    /// least one; returns how many of them that was.
    pub(super) fn show<F: Fonts>(
        &mut self,
        part: &Part<'_>,
        glyphs: &[Glyph],
        fonts: &mut F,
        shown: &mut Vec<Shown>,
    ) -> usize {
        shown.clear();
        let font = part.font;
        if part.has_ligatures {
            let length = word_length(glyphs, self.setting(font).cell);
            if length > 1 {
                self.show_word(font, &glyphs[..length], fonts, shown);
                return length;
            }
        }
        let others = glyphs[1..].iter();
        let others = others.take_while(|glyph| glyph.is_with(&glyphs[0]));
        let length = 1 + others.count();
        let look = self.cluster(font, &glyphs[..length], fonts);
        shown.push(Shown::at(&glyphs[0], look));
        length
    }

    /// Adds to `shown` the looks of `glyphs`, a word, with the ligatures of its
    /// font.
    fn show_word<F: Fonts>(
        &mut self,
        font: usize,
        glyphs: &[Glyph],
        fonts: &mut F,
        shown: &mut Vec<Shown>,
    ) {
        let mut text = std::mem::take(&mut self.text);
        text.clear();
        text.extend(glyphs.iter().map(|glyph| glyph.character));
        if !self.fonts[font].1.words.contains_key(text.as_str()) {
            let word = self.find_word(font, &text, fonts);
            self.word_bytes += WORD_ENTRY + text.len() + word.as_deref().map_or(0, size_of_val);
            self.fonts[font].1.words.insert(text.as_str().into(), word);
        }
        if let Some(Some(word)) = self.fonts[font].1.words.get(text.as_str()) {
            shown.extend(word.iter().map(|&(at, look)| Shown::at(&glyphs[at], look)));
        } else {
            for glyph in glyphs {
                let look = self.character(font, glyph.character, fonts);
                shown.push(Shown::at(glyph, look));
            }
        }
        self.text = text;
    }

    /// The looks of the word `text`, a character in each cell; none when they
    /// are those of its characters, or when the word does not keep to the
    /// cells.
    fn find_word<F: Fonts>(&mut self, font: usize, text: &str, fonts: &mut F) -> Option<Word> {
        let Setting {
            face, size, cell, ..
        } = self.setting(font);
        let shaped = fonts.shape(face, text)?;
        #[expect(clippy::cast_precision_loss, reason = "the characters of a word")]
        let width = text.len() as f32 * cell;
        if (shaped.advance * size - width).abs() > cell / 4.0 {
            return None;
        }
        // The places of the glyphs are multiples of a cell but for rounding,
        // unless the font means something else. The sum makes 0 of -0, which
        // would be another place.
        let steps = |pixels: f32| (pixels * 16.0).round() / 16.0 + 0.0;
        let mut is_plain = true;
        let mut word = Vec::with_capacity(shaped.glyphs.len());
        for PlacedGlyph { index, x, y } in shaped.glyphs {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a cell of the word, not negative"
            )]
            let at = ((x * size / cell).round().max(0.0) as usize).min(text.len() - 1);
            #[expect(clippy::cast_precision_loss, reason = "the characters of a word")]
            let (x, y) = (steps(x * size - at as f32 * cell), steps(y * size));
            let glyph = PlacedGlyph { index, x, y };
            let own = self.character(font, char::from(text.as_bytes()[at]), fonts);
            let look = if self.looks[own].glyphs == [glyph] {
                own
            } else {
                is_plain = false;
                self.part(font, glyph)
            };
            word.push((at, look));
        }
        (!is_plain).then(|| word.into_boxed_slice())
    }

    /// The look of `glyph`, which only words have.
    fn part(&mut self, font: usize, glyph: PlacedGlyph) -> usize {
        let key = (glyph.index, [glyph.x, glyph.y].map(f32::to_bits));
        if let Some(look) = self.fonts[font].1.parts.get(&key) {
            return *look;
        }
        let Setting { face, size, .. } = self.setting(font);
        let look = self.add(Look {
            face,
            size,
            glyphs: vec![glyph],
            in_color: false,
            places: [None; 4],
        });
        self.fonts[font].1.parts.insert(key, look);
        look
    }

    /// The look of the cluster `glyphs`.
    fn cluster<F: Fonts>(&mut self, font: usize, glyphs: &[Glyph], fonts: &mut F) -> usize {
        if let [glyph] = glyphs {
            return self.character(font, glyph.character, fonts);
        }
        let mut text = std::mem::take(&mut self.text);
        text.clear();
        let characters = glyphs.iter().map(|glyph| glyph.character);
        text.extend(characters.take(MOST_OF_CLUSTER));
        let known = self.fonts[font].1.clusters.get(text.as_str()).copied();
        let look = known.unwrap_or_else(|| {
            let look = self.add(find(&self.setting(font), &text, fonts));
            self.fonts[font]
                .1
                .clusters
                .insert(text.as_str().into(), look);
            look
        });
        self.text = text;
        look
    }

    /// The look of `character`, a cluster of its own.
    fn character<F: Fonts>(&mut self, font: usize, character: char, fonts: &mut F) -> usize {
        let found = &self.fonts[font].1;
        let known = match found.ascii.get(character as usize) {
            Some(known) => *known,
            None => found.characters.get(&character).copied(),
        };
        if let Some(look) = known {
            return look;
        }
        let text = character.encode_utf8(&mut [0; 4]).to_owned();
        let look = self.add(find(&self.setting(font), &text, fonts));
        let found = &mut self.fonts[font].1;
        if let Some(known) = found.ascii.get_mut(character as usize) {
            *known = Some(look);
        } else {
            found.characters.insert(character, look);
        }
        look
    }

    /// Keeps `look`; returns its number.
    fn add(&mut self, look: Look) -> usize {
        self.looks.push(look);
        self.looks.len() - 1
    }
}

/// How many of `glyphs`, from the first one on, form a word whose characters
/// can join: signs, letters and digits of ASCII in one colour, each in the
/// cell after the one before it.
fn word_length(glyphs: &[Glyph], cell: f32) -> usize {
    let first = &glyphs[0];
    let mut x = first.x;
    let is_next = |glyph: &&Glyph| {
        let is_beside = (glyph.x - x).abs() < cell / 4.0;
        x = glyph.x + cell;
        glyph.character.is_ascii_graphic()
            && is_beside
            && (glyph.baseline, glyph.color) == (first.baseline, first.color)
    };
    let count = glyphs.iter().take_while(is_next).count();
    // One that a mark follows is a cluster with it.
    let (word, rest) = glyphs.split_at(count);
    let is_marked = word
        .last()
        .zip(rest.first())
        .is_some_and(|(last, next)| next.is_with(last));
    count - usize::from(is_marked)
}

/// How the cluster `text` looks in the font of `setting`, or else in the one
/// that the system has for it.
fn find<F: Fonts>(setting: &Setting, text: &str, fonts: &mut F) -> Look {
    let is_wide = unicode::cells(text) == 2;
    let room = setting.room(text);
    // An emoji shows in its colours, whatever the font has for it.
    if is_wide
        && unicode::is_emoji(text)
        && let Some((face, shaped)) = substitute(text, true, fonts)
    {
        return fitted(setting, face, &shaped, room, true);
    }
    // A font for code can have a narrow glyph for a wide character, and one
    // for Chinese or Japanese has wide ones for Greek letters and many signs.
    // Some set a mark beside its letter. All of that gives way to a font for
    // reading.
    let own = shape(setting.face, text, true, fonts);
    if let Some(shaped) = &own {
        let width = shaped.advance * setting.size;
        let fits = if is_wide {
            width >= 0.75 * room
        } else {
            width <= 1.5 * room
        };
        if fits {
            return fitted(setting, setting.face, shaped, room, false);
        }
    }
    // A character that only steers the text around it, such as one that turns
    // its direction, would vanish in a font that knows it, and one for private
    // use would mean something else in most of them.
    let first = text.chars().next().unwrap_or(' ');
    let is_control = |character: char| unicode::grapheme_break(character) == GraphemeBreak::Control;
    let other = if unicode::is_private(first) {
        let face = fonts.sign(first);
        face.and_then(|face| Some((face, shape(face, text, false, fonts)?)))
    } else if text.chars().any(is_control) {
        None
    } else {
        substitute(text, false, fonts)
    };
    if let Some((face, shaped)) = other {
        return fitted(setting, face, &shaped, room, false);
    }
    // No other font has it, so what this one has must do: glyphs of another
    // width, a letter without its mark, or the box.
    let shaped = own.unwrap_or_else(|| one(fonts.glyph(setting.face, first)));
    fitted(setting, setting.face, &shaped, room, false)
}

/// The font of the system for the cluster `text`, and the cluster in it.
fn substitute<F: Fonts>(text: &str, in_color: bool, fonts: &mut F) -> Option<(Face, ShapedText)> {
    let face = fonts.substitute(text, in_color)?;
    let shaped = shape(face, text, false, fonts)?;
    Some((face, shaped))
}

/// The cluster `text` in the font `face`: with all of its characters where
/// `is_whole` asks for that, and otherwise at least with the first one.
fn shape<F: Fonts>(face: Face, text: &str, is_whole: bool, fonts: &mut F) -> Option<ShapedText> {
    let mut others = text.chars();
    let first = fonts.glyph(face, others.next()?);
    if first.0 == 0 {
        return None;
    }
    if others.as_str().is_empty() {
        return Some(one(first));
    }
    let has = |character: char| {
        unicode::is_invisible_joiner(character) || fonts.glyph(face, character).0 != 0
    };
    if is_whole && !others.all(has) {
        return None;
    }
    fonts.shape(face, text)
}

/// A glyph by its number and its advance, set alone.
fn one((index, advance): (u16, f32)) -> ShapedText {
    let (x, y) = (0.0, 0.0);
    ShapedText {
        glyphs: vec![PlacedGlyph { index, x, y }],
        advance,
    }
}

/// The look of `shaped`, set in the font `face`, in `room` pixels beside the
/// text of `setting`.
fn fitted(setting: &Setting, face: Face, shaped: &ShapedText, room: f32, in_color: bool) -> Look {
    let size = setting.size;
    let width = shaped.advance * size;
    let (mut scale, mut left) = (1.0, 0.0);
    // The advance of a font for code is its cell but for rounding. A mark can
    // stand without one.
    if width > 0.0 && (width - room).abs() > 0.01 * room {
        scale = (room / width).min(1.0);
        left = (room - width * scale) / 2.0;
    }
    let up = (1.0 - scale) * MIDDLE * size;
    let glyphs = shaped.glyphs.iter().map(|glyph| PlacedGlyph {
        index: glyph.index,
        x: left + glyph.x * size * scale,
        y: up + glyph.y * size * scale,
    });
    Look {
        face,
        size: size * scale,
        glyphs: glyphs.collect(),
        in_color,
        places: [None; 4],
    }
}
