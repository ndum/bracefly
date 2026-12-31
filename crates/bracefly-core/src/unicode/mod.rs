//! Grapheme clusters and cell widths after Unicode 18.0.0.
//!
//! The cursor passes a whole grapheme cluster, a user-perceived character
//! such as a letter with its combining accents, an emoji sequence or a flag,
//! in one step. The boundaries follow the rules of the extended grapheme
//! clusters of UAX #29, revision 49; the properties come from tables that
//! `examples/gen_unicode_tables.rs` generated from the Unicode Character
//! Database. Characters of East Asian width W and F take two cells.

mod tables;

/// The `Grapheme_Cluster_Break` property of UAX #29.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GraphemeBreak {
    /// None of the others.
    Other,
    /// Carriage return.
    Cr,
    /// Line feed.
    Lf,
    /// Other control and separator characters.
    Control,
    /// Combining marks and others that extend the character before.
    Extend,
    /// The zero width joiner.
    Zwj,
    /// The regional indicators that form flags in pairs.
    RegionalIndicator,
    /// Characters that join the character after them.
    Prepend,
    /// Spacing marks that join the character before.
    SpacingMark,
    /// Hangul leading jamo.
    L,
    /// Hangul vowel jamo.
    V,
    /// Hangul trailing jamo.
    T,
    /// Hangul syllables of two jamo.
    Lv,
    /// Hangul syllables of three jamo.
    Lvt,
}

/// The `Indic_Conjunct_Break` property of rule `GB9c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConjunctBreak {
    /// None of the others.
    None,
    /// A virama or another linker.
    Linker,
    /// A consonant that a linker joins.
    Consonant,
    /// A character that may stand between a linker and a consonant.
    Extend,
}

/// The value of `character` in a table of ranges with values.
fn lookup<T: Copy>(table: &[(u32, u32, T)], character: char, default: T) -> T {
    let code = u32::from(character);
    let index = table.partition_point(|&(_, last, _)| last < code);
    match table.get(index) {
        Some(&(first, _, value)) if first <= code => value,
        _ => default,
    }
}

/// Whether `character` lies in a table of ranges.
fn contains(table: &[(u32, u32)], character: char) -> bool {
    let code = u32::from(character);
    let index = table.partition_point(|&(_, last)| last < code);
    table.get(index).is_some_and(|&(first, _)| first <= code)
}

/// The `Grapheme_Cluster_Break` property of `character`.
pub(crate) fn grapheme_break(character: char) -> GraphemeBreak {
    lookup(tables::GRAPHEME_BREAK, character, GraphemeBreak::Other)
}

fn is_extended_pictographic(character: char) -> bool {
    contains(tables::EXTENDED_PICTOGRAPHIC, character)
}

fn conjunct_break(character: char) -> ConjunctBreak {
    lookup(tables::CONJUNCT_BREAK, character, ConjunctBreak::None)
}

/// Whether `character` is of East Asian width W or F and takes two cells.
#[must_use]
pub(crate) fn is_wide(character: char) -> bool {
    !is_plain_narrow(character)
        && !character.is_ascii()
        && (is_plain_wide(character) || contains(tables::WIDE, character))
}

/// Whether `character` is an ASCII character with a cell of its own: a
/// letter, a digit, a sign or a space. After another one of them it always
/// starts a grapheme cluster, and it takes one cell.
#[must_use]
pub(crate) const fn is_plain(character: char) -> bool {
    matches!(character, ' '..='~')
}

/// Whether `character` is one of the usual letters and signs beside the plain
/// ones: Latin letters with accents, Greek and Cyrillic ones, the dashes, the
/// quotation marks and the signs of currencies. Like the plain ones each
/// starts a grapheme cluster after another one of them and takes one cell.
const fn is_plain_narrow(character: char) -> bool {
    matches!(
        character,
        '\u{A0}'..='\u{A8}'
            | '\u{AA}'..='\u{AC}'
            | '\u{AF}'..='\u{2FF}'
            | '\u{370}'..='\u{482}'
            | '\u{48A}'..='\u{590}'
            | '\u{1E00}'..='\u{200A}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{203B}'
            | '\u{2070}'..='\u{20CF}'
    )
}

/// Whether `character` is one of the usual Chinese characters or Japanese
/// syllables. Like the plain ones each starts a grapheme cluster after another
/// one of them, but it takes two cells.
const fn is_plain_wide(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{9FFF}' | '\u{3041}'..='\u{3096}' | '\u{30A0}'..='\u{30FF}'
    )
}

/// Whether `character` belongs to the most of all text, which needs none of
/// the tables: it starts a grapheme cluster, but for one that joins the
/// character after it, and leaves no trace for those that follow.
const fn is_common(character: char) -> bool {
    is_plain(character) || is_plain_narrow(character) || is_plain_wide(character)
}

/// Whether `character` starts a grapheme cluster after another such one, and
/// takes one cell: the plain ones and most letters and signs of all alphabets.
pub(crate) fn is_simple(character: char) -> bool {
    is_plain(character)
        || is_plain_narrow(character)
        || grapheme_break(character) == GraphemeBreak::Other
            && conjunct_break(character) == ConjunctBreak::None
            && !is_extended_pictographic(character)
            && !is_wide(character)
}

/// Whether `text` has only plain characters, as most names and labels do, so
/// that each byte is a cluster in a cell of its own.
pub(crate) fn is_all_plain(text: &str) -> bool {
    text.bytes().all(|byte| is_plain(char::from(byte)))
}

/// Whether `character` shows on the character before it, as a combining
/// accent does, or only changes how that one looks. The wide ones among such
/// characters, the skin tones for one, have a look of their own.
pub(crate) fn is_mark(character: char) -> bool {
    use GraphemeBreak::{Extend, SpacingMark, Zwj};
    !is_common(character)
        && matches!(grapheme_break(character), Extend | SpacingMark | Zwj)
        && !is_wide(character)
}

/// Whether `character` only joins or selects the look of the characters
/// around it and has no glyph of its own: the zero width joiner and
/// non-joiner and the variation selectors.
pub(crate) const fn is_invisible_joiner(character: char) -> bool {
    matches!(character, '\u{200C}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Whether `character` is one for private use, to which every font can give
/// a meaning of its own.
pub(crate) const fn is_private(character: char) -> bool {
    matches!(character, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{10FFFF}')
}

/// Whether `character` gives the cluster that it continues two cells: the
/// emoji variation selector and the second half of a flag.
pub(crate) fn is_widening(character: char) -> bool {
    character == '\u{FE0F}' || grapheme_break(character) == GraphemeBreak::RegionalIndicator
}

/// The cells that the grapheme cluster `cluster` takes: two when it starts with
/// a wide character, holds the emoji variation selector or is a flag of two
/// regional indicators, and otherwise one.
pub(crate) fn cells(cluster: &str) -> usize {
    let mut characters = cluster.chars();
    if characters.next().is_some_and(is_wide) || characters.any(is_widening) {
        2
    } else {
        1
    }
}

/// Whether the grapheme cluster `cluster` is an emoji: one that starts with a
/// character that is shown as an emoji by itself, or with one before the emoji
/// variation selector. The text variation selector says no.
pub(crate) fn is_emoji(cluster: &str) -> bool {
    let mut characters = cluster.chars();
    let first = characters.next();
    match characters.next() {
        Some('\u{FE0E}') => false,
        Some('\u{FE0F}') => true,
        _ => first.is_some_and(is_emoji_by_itself),
    }
}

/// Whether `character` has the property `Emoji_Presentation`: the regional
/// indicators, the skin tones, and the wide ones among the pictographic
/// characters, but for some signs of Chinese and Japanese text.
fn is_emoji_by_itself(character: char) -> bool {
    match character {
        '\u{1F1E6}'..='\u{1F1FF}' | '\u{1F3FB}'..='\u{1F3FF}' => true,
        '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}' => false,
        '\u{1F202}' | '\u{1F237}' | '\u{1F260}'..='\u{1F265}' => false,
        _ => is_wide(character) && contains(tables::EXTENDED_PICTOGRAPHIC, character),
    }
}

/// The grapheme clusters of `text`.
pub(crate) fn clusters(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut segmenter = Segmenter::new();
        let end = rest
            .char_indices()
            .find(|&(at, character)| segmenter.next(character) && at > 0)
            .map_or(rest.len(), |(at, _)| at);
        let (cluster, after) = rest.split_at(end);
        rest = after;
        (!cluster.is_empty()).then_some(cluster)
    })
}

/// Where the grapheme clusters of `text` start, counted in characters.
pub(crate) fn starts(text: &[char]) -> impl Iterator<Item = usize> {
    let mut segmenter = Segmenter::new();
    let characters = text.iter().enumerate();
    characters.filter_map(move |(at, &character)| segmenter.next(character).then_some(at))
}

/// What the segmenter remembers of an emoji sequence for rule GB11.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pictographic {
    /// No sequence.
    #[default]
    None,
    /// An `Extended_Pictographic` character and Extend characters after it.
    Started,
    /// Such a start and a zero width joiner after it.
    Joined,
}

/// The most characters of a cluster. The rules know no end: any number of accents can stand
/// behind a letter, and all of them would lie in its cell. What people write has a dozen.
pub(crate) const LONGEST: u8 = 32;

/// Finds the boundaries of extended grapheme clusters in a run of
/// characters, one character at a time, from the start of a text or from a
/// boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Segmenter {
    previous: Option<GraphemeBreak>,
    /// The regional indicators just before, for rules GB12 and GB13.
    indicators: usize,
    pictographic: Pictographic,
    /// Whether a linker with Extend characters after it came just before,
    /// for rule `GB9c`.
    linker: bool,
    /// How many characters the cluster has so far.
    length: u8,
}

impl Segmenter {
    /// A segmenter at the start of a text.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Takes the next character; returns whether a cluster boundary lies
    /// before it.
    pub(crate) fn next(&mut self, character: char) -> bool {
        let length = self.length;
        let mut boundary = self.has_boundary(character);
        if !boundary && length >= LONGEST {
            // The next cluster begins here, as if nothing came before it.
            *self = Self::default();
            boundary = self.has_boundary(character);
        }
        self.length = if boundary { 1 } else { length + 1 };
        boundary
    }

    /// The same by the rules alone, which know no longest cluster.
    fn has_boundary(&mut self, character: char) -> bool {
        use GraphemeBreak::{
            Control, Cr, Extend, L, Lf, Lv, Lvt, Other, Prepend, RegionalIndicator, SpacingMark, T,
            V, Zwj,
        };
        if is_common(character) {
            let boundary = self.previous != Some(Prepend);
            *self = Self {
                previous: Some(Other),
                ..Self::default()
            };
            return boundary;
        }
        let current = grapheme_break(character);
        let conjunct = conjunct_break(character);
        let boundary = match (self.previous, current) {
            // GB1: at the start of the text.
            (None, _) => true,
            // GB3, GB4, GB5.
            (Some(Cr), Lf) => false,
            (Some(Control | Cr | Lf), _) | (_, Control | Cr | Lf) => true,
            // GB6, GB7, GB8: Hangul syllables.
            (Some(L), L | V | Lv | Lvt) | (Some(Lv | V), V | T) | (Some(Lvt | T), T) => false,
            // GB9, GB9a, GB9b.
            (_, Extend | Zwj | SpacingMark) | (Some(Prepend), _) => false,
            // GB9c: a linker, Extend characters and a consonant.
            _ if self.linker && conjunct == ConjunctBreak::Consonant => false,
            // GB11: an emoji, Extend characters, a joiner and an emoji.
            _ if self.pictographic == Pictographic::Joined
                && is_extended_pictographic(character) =>
            {
                false
            }
            // GB12, GB13: regional indicators in pairs.
            (Some(RegionalIndicator), RegionalIndicator) => self.indicators.is_multiple_of(2),
            // GB999.
            _ => true,
        };
        self.indicators = if current == RegionalIndicator {
            self.indicators + 1
        } else {
            0
        };
        self.pictographic = if is_extended_pictographic(character) {
            Pictographic::Started
        } else {
            match (self.pictographic, current) {
                (Pictographic::Started, Extend) => Pictographic::Started,
                (Pictographic::Started, Zwj) => Pictographic::Joined,
                _ => Pictographic::None,
            }
        };
        self.linker = match conjunct {
            ConjunctBreak::Linker => true,
            ConjunctBreak::Extend => self.linker,
            _ => false,
        };
        self.previous = Some(current);
        boundary
    }
}

/// The byte offsets of the cluster boundaries of `text`, its start and end
/// included.
#[must_use]
pub(crate) fn boundaries(text: &str) -> Vec<usize> {
    let mut segmenter = Segmenter::new();
    let mut result: Vec<usize> = text
        .char_indices()
        .filter(|&(_, character)| segmenter.next(character))
        .map(|(index, _)| index)
        .collect();
    if !text.is_empty() {
        result.push(text.len());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        ConjunctBreak, GraphemeBreak, Segmenter, boundaries, cells, clusters, conjunct_break,
        contains, grapheme_break, is_common, is_emoji, is_extended_pictographic, is_mark, is_plain,
        is_plain_narrow, is_plain_wide, is_private, is_simple, is_wide, is_widening, tables,
    };

    #[test]
    fn the_test_cases_of_unicode_pass() {
        let cases = include_str!("grapheme_break_test.txt");
        let mut count = 0;
        for line in cases.lines().filter(|line| !line.starts_with('#')) {
            let mut text = String::new();
            let mut expected = Vec::new();
            for token in line.split_whitespace() {
                match token {
                    "÷" => expected.push(text.len()),
                    "×" => {}
                    hex => text.push(
                        char::from_u32(u32::from_str_radix(hex, 16).expect("a hex code point"))
                            .expect("a scalar value"),
                    ),
                }
            }
            assert_eq!(boundaries(&text), expected, "case {line}");
            // Going from cluster to cluster finds the same boundaries.
            let mut ends = vec![0];
            ends.extend(clusters(&text).scan(0, |end, cluster| {
                *end += cluster.len();
                Some(*end)
            }));
            assert_eq!(ends, expected, "case {line}");
            count += 1;
        }
        assert!(count > 800, "only {count} cases");
    }

    /// Any number of characters can join another one, and a line of nothing else would lie in
    /// a single cell.
    #[test]
    fn a_cluster_has_an_end() {
        for (first, joins) in [
            ("a", "\u{301}"),
            ("", "\u{200D}"),
            ("", "\u{600}"),
            ("\u{1F469}", "\u{200D}\u{1F469}"),
            ("\u{1100}", "\u{1100}"),
            ("\u{915}", "\u{94D}\u{915}"),
        ] {
            let text = first.to_owned() + &joins.repeat(1_000);
            let bounds = boundaries(&text);
            let mut ends = vec![0];
            for cluster in clusters(&text) {
                let count = cluster.chars().count();
                ends.push(ends[ends.len() - 1] + cluster.len());
                let is_last = ends[ends.len() - 1] == text.len();
                assert!(
                    count == 32 || is_last && count < 32,
                    "{first:?} {joins:?} {count}"
                );
            }
            assert_eq!(ends, bounds, "{first:?} {joins:?}");
        }
    }

    #[test]
    fn clusters_and_widths_of_common_text() {
        // A letter with a combining accent, a flag, a family emoji and a
        // CRLF are one cluster each.
        assert_eq!(boundaries("e\u{301}x"), vec![0, 3, 4]);
        assert_eq!(boundaries("🇨🇭🇩🇪"), vec![0, 8, 16]);
        assert_eq!(boundaries("👨\u{200D}👩\u{200D}👧!"), vec![0, 18, 19]);
        assert_eq!(boundaries("a\r\nb"), vec![0, 1, 3, 4]);
        // An accent joins a Chinese character, and that one the sign for a
        // number before it.
        assert_eq!(boundaries("中\u{301}中あ"), vec![0, 5, 8, 11]);
        assert_eq!(boundaries("\u{600}中"), vec![0, 5]);
        // East Asian characters take two cells, Latin letters one.
        assert!(is_wide('中') && is_wide('あ') && is_wide('😀'));
        assert!(!is_wide('a') && !is_wide('é') && !is_wide('→'));
        assert_eq!(clusters("").count(), 0);
        for (cluster, count) in [
            ("a", 1),
            ("e\u{301}", 1),
            ("中", 2),
            ("👨\u{200D}👩\u{200D}👧", 2),
            // The selector asks for the coloured look, which has two cells.
            ("❤", 1),
            ("❤\u{FE0F}", 2),
            ("1\u{FE0F}\u{20E3}", 2),
            // Half a flag shows as a letter.
            ("🇨🇭", 2),
            ("🇨", 1),
            ("", 1),
        ] {
            assert_eq!(cells(cluster), count, "{cluster:?}");
        }
        // An accent, a vowel sign, the joiner and a selector show on another
        // character; a skin tone has a look of its own.
        assert_eq!(
            ['\u{301}', '\u{93E}', '\u{200D}', '\u{FE0F}'].map(is_mark),
            [true; 4]
        );
        assert_eq!(
            ['a', 'é', '中', '\u{1F3FD}', '\u{202E}'].map(is_mark),
            [false; 5]
        );
    }

    #[test]
    fn emoji_are_told_from_signs() {
        // By themselves, in sequences, as a keycap and with the selector that
        // asks for colours.
        for emoji in [
            "👍",
            "👍\u{1F3FD}",
            "\u{1F3FB}",
            "\u{1F3FF}",
            "👩\u{200D}💻",
            "🇨🇭",
            "\u{1F1E6}",
            "\u{1F1FF}",
            "⚡",
            "🈁",
            "1\u{FE0F}\u{20E3}",
            "❤\u{FE0F}",
            "©\u{FE0F}",
        ] {
            assert!(is_emoji(emoji), "{emoji:?}");
        }
        // Signs that only the selector turns into emoji, those of Chinese and
        // Japanese text among them, an emoji that is to look like text, and
        // other wide characters.
        for sign in [
            "❤",
            "©",
            "1",
            "a",
            "",
            "⚡\u{FE0E}",
            "中",
            "ａ",
            "〰",
            "〽",
            "㊗",
            "㊙",
            "🈂",
            "🈷",
            "\u{1F260}",
            "\u{1F265}",
            "e\u{301}",
        ] {
            assert!(!is_emoji(sign), "{sign:?}");
        }
    }

    #[test]
    fn the_areas_for_private_use_are_known() {
        let ends = ['\u{E000}', '\u{F8FF}', '\u{F0000}', '\u{10FFFF}'];
        assert_eq!(ends.map(is_private), [true; 4]);
        let around = ['\u{D7FF}', '\u{F900}', '\u{EFFFF}', 'a'];
        assert_eq!(around.map(is_private), [false; 4]);
    }

    #[test]
    fn common_characters_have_the_properties_the_segmenter_takes_for_granted() {
        assert_eq!([' ', '~'].map(is_plain), [true; 2]);
        assert_eq!(
            ['é', 'ß', 'λ', 'Ж', '«', '’', '…', '€'].map(is_plain_narrow),
            [true; 8]
        );
        assert_eq!(['中', 'あ', 'カ'].map(is_plain_wide), [true; 3]);
        for character in ('\0'..=char::MAX).filter(|character| is_common(*character)) {
            assert_eq!(grapheme_break(character), GraphemeBreak::Other);
            assert_eq!(conjunct_break(character), ConjunctBreak::None);
            assert!(!is_extended_pictographic(character));
            let is_wide = contains(tables::WIDE, character);
            assert_eq!(is_wide, is_plain_wide(character), "{character:?}");
        }
    }

    /// Whole chunks of simple characters are passed over by their number, so
    /// each has to lie like a plain one whatever stands around it.
    #[test]
    fn a_simple_character_lies_like_a_plain_one() {
        let around = [
            'a',
            '\u{301}',
            '\u{200D}',
            '\u{FE0F}',
            '\u{600}',
            '\u{1F1E8}',
            '\u{1F469}',
            '\u{1100}',
            '\u{915}',
            '\u{94D}',
            '\r',
            '\t',
            '中',
        ];
        assert!(!around[1..].iter().any(|character| is_simple(*character)));
        // All of the alphabets, and some of what comes after them.
        let is_tried = |character: &char| {
            let code = u32::from(*character);
            is_simple(*character) && (code < 0x3100 || code.is_multiple_of(101))
        };
        let mut count = 0;
        for character in ('\0'..=char::MAX).filter(is_tried) {
            assert!(!is_wide(character) && !is_widening(character));
            for before in around {
                // The same boundary before it, and none of it is remembered.
                let [mut simple, mut plain] = [Segmenter::new(), Segmenter::new()];
                assert_eq!(simple.next(before), plain.next(before));
                assert_eq!(simple.next(character), plain.next('a'), "{character:?}");
                assert_eq!(simple, plain, "{character:?}");
            }
            count += 1;
        }
        assert!(count > 15_000, "only {count}");
    }
}
