//! The words that complete what somebody types: those of the open texts, the
//! keywords of the language and the names that the project and the libraries
//! define, and which of them fit what stands before the cursor.
//!
//! What belongs to the value before a dot comes first. Of the words nothing says
//! what they mean: there it counts how near one stands in the text, whether it
//! stands behind a dot like the one that is typed, and whether it is a name that is
//! defined somewhere. The words of a text are gathered on a thread; which of them
//! fit is found with every letter, from what was gathered.

use std::collections::HashMap;
use std::ops::Range;

use crate::names::{Kind, Offer, Offers};
use crate::rope::Rope;

/// The lengths of the words that are kept, in characters and in bytes: what is
/// shorter is typed as fast, and what is longer is data and no name.
pub(crate) const SHORTEST: usize = 3;
const LONGEST: usize = 80;
/// How much is read of the text that is typed in, in bytes, half of it before
/// the cursor, and from the start of every other one.
const READ: usize = 1 << 20;
const READ_BESIDE: usize = 1 << 18;
/// What is as near as that comes before the keywords, in bytes.
const NEAR: usize = 8 << 10;
/// The most words that are offered, and the most members of a value.
const MOST: usize = 50;
const MEMBERS: usize = 300;

/// Whether `character` can stand in a name of a language with these `signs` in
/// its names.
pub(crate) fn is_in_name(character: char, signs: &[u8]) -> bool {
    character.is_alphanumeric()
        || character == '_'
        || u8::try_from(character).is_ok_and(|byte| signs.contains(&byte))
}

/// Whether what comes after `before` stands behind a dot, or behind what leads
/// to a member as the dot does. Two dots make a range.
pub(crate) fn leads_to_member(before: &str) -> bool {
    let is_dot = before.ends_with('.') && !before.ends_with("..");
    is_dot || before.ends_with("->") || before.ends_with("::")
}

/// A word of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Word {
    text: Box<str>,
    /// How far the nearest one stands from the cursor, in bytes.
    far: usize,
    /// Whether one stands behind a dot, and whether one stands elsewhere.
    is_member: bool,
    is_other: bool,
}

/// The words of `text` around byte `at`, each once. That which ends at `at` is
/// just being typed and is none, `signs` can stand in the names of its
/// language.
pub(crate) fn words_around(text: &Rope, at: usize, signs: &[u8]) -> Vec<Word> {
    let start = text.floor_char_boundary(at.saturating_sub(READ / 2));
    words_of(text, start..start + READ, at, signs)
}

/// The words of a `text` that nobody types in, each once.
pub(crate) fn words_beside(text: &Rope, signs: &[u8]) -> Vec<Word> {
    words_of(text, 0..READ_BESIDE, 0, signs)
}

fn words_of(text: &Rope, range: Range<usize>, at: usize, signs: &[u8]) -> Vec<Word> {
    let end = text.floor_char_boundary(range.end.min(text.len_bytes()));
    let read = text.slice_to_string(range.start..end);
    words_in(&read, at - range.start, signs)
}

fn words_in(text: &str, at: usize, signs: &[u8]) -> Vec<Word> {
    /// What is known of a word so far.
    struct Found {
        far: usize,
        is_member: bool,
        is_other: bool,
    }
    let mut found: HashMap<&str, Found> = HashMap::new();
    let mut note = |range: Range<usize>| {
        let word = &text[range.clone()];
        // Numbers, also those with letters in them, are no names.
        let is_name = !word.starts_with(char::is_numeric) && word.contains(char::is_alphabetic);
        let fits = word.len() <= LONGEST && word.chars().nth(SHORTEST - 1).is_some();
        if !is_name || !fits || range.end == at {
            return;
        }
        let far = range.start.abs_diff(at);
        let is_member = leads_to_member(&text[..range.start]);
        let known = found.entry(word).or_insert(Found {
            far,
            is_member: false,
            is_other: false,
        });
        known.far = known.far.min(far);
        known.is_member |= is_member;
        known.is_other |= !is_member;
    };
    let mut open = None;
    for (index, character) in text.char_indices() {
        match (is_in_name(character, signs), open) {
            (true, None) => open = Some(index),
            (false, Some(start)) => {
                note(start..index);
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        note(start..text.len());
    }
    let word = |(text, found): (&str, Found)| Word {
        text: text.into(),
        far: found.far,
        is_member: found.is_member,
        is_other: found.is_other,
    };
    found.into_iter().map(word).collect()
}

/// How well a word fits what was typed, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// It begins so.
    Start,
    /// It does in another case.
    AnyCase,
    /// What was typed are the starts of its parts, as `gebi` is for
    /// `getElementById`.
    Parts,
}

/// Whether a part of a name begins with character `index` of `name`: with a
/// sign or behind one, or with a capital behind a small letter or before one.
fn begins_part(name: &[char], index: usize) -> bool {
    let Some(before) = index.checked_sub(1).map(|before| name[before]) else {
        return true;
    };
    let own = name[index];
    if !before.is_alphanumeric() || !own.is_alphanumeric() {
        return true;
    }
    let is_before_small = name.get(index + 1).is_some_and(|next| next.is_lowercase());
    own.is_uppercase() && (!before.is_uppercase() || is_before_small)
}

/// Whether the `typed` letter stands for `own` of a name: a capital only for
/// itself, because nobody types one for nothing.
fn stands_for(typed: char, own: char) -> bool {
    typed == own || (!typed.is_uppercase() && own.to_lowercase().eq([typed]))
}

/// Whether `typed` are the starts of parts of `name`, which begins with its
/// first letter: each letter goes on in the part of the one before or begins a
/// later one.
fn are_parts(typed: &[char], name: &str) -> bool {
    let name: Vec<char> = name.chars().take(128).collect();
    let bits = |is_it: &dyn Fn(usize) -> bool| {
        let all = (0..name.len()).filter(|index| is_it(*index));
        all.fold(0_u128, |bits, index| bits | 1 << index)
    };
    let parts = bits(&|index| begins_part(&name, index));
    // A bit for each place where the letters so far can end.
    let mut ends = 1_u128;
    for letter in &typed[1..] {
        let first = ends.isolate_lowest_one();
        let later = !(first | first.wrapping_sub(1));
        ends = bits(&|index| stands_for(*letter, name[index])) & ((ends << 1) | (parts & later));
        if ends == 0 {
            return false;
        }
    }
    true
}

impl Fit {
    /// How `word` fits; `None` when it does not, or when it is what was typed, unless
    /// that has other capitals.
    fn of(typed: &[char], word: &str) -> Option<Self> {
        let Some(first) = typed.first() else {
            return Some(Self::Start);
        };
        // Nearly every word ends here.
        let begins = |name: &str| {
            name.chars()
                .next()
                .is_some_and(|own| stands_for(*first, own))
        };
        if !begins(word) {
            // The signs before a name need not be typed.
            let bare = word.trim_start_matches(|own: char| !own.is_alphanumeric());
            let is_bare = bare.len() < word.len() && begins(bare);
            return (is_bare && are_parts(typed, bare)).then_some(Self::Parts);
        }
        let mut letters = word.chars();
        let mut fit = Self::Start;
        for own in typed {
            match letters.next() {
                Some(letter) if letter == *own => {}
                Some(letter) if stands_for(*own, letter) => fit = Self::AnyCase,
                _ => return are_parts(typed, word).then_some(Self::Parts),
            }
        }
        let is_other = letters.next().is_some() || fit == Self::AnyCase;
        is_other.then_some(fit)
    }
}

/// How well `name` answers what is `typed` in a list of names, the best with the
/// lowest number: it is so or begins so, its parts do, or it has that somewhere.
/// `None` when it has not.
pub(crate) fn rank(typed: &str, name: &str) -> Option<u8> {
    let letters: Vec<char> = typed.chars().collect();
    let is_whole = || name.to_lowercase() == typed.to_lowercase();
    let has_it = || name.to_lowercase().contains(&typed.to_lowercase());
    match Fit::of(&letters, name) {
        Some(Fit::Start | Fit::AnyCase) => Some(0),
        None if is_whole() => Some(0),
        Some(Fit::Parts) => Some(1),
        None => has_it().then_some(2),
    }
}

/// What somebody types.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked<'a> {
    /// The letters before the cursor.
    pub(crate) typed: &'a str,
    /// Whether they stand behind a dot.
    pub(crate) is_member: bool,
}

/// A word that is offered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub(crate) text: String,
    /// What it stands for, where a text or a library defines it.
    pub(crate) kind: Option<Kind>,
    /// What a function takes, with its brackets, and the type of what the name gives
    /// or is.
    pub(crate) takes: String,
    pub(crate) gives: String,
}

/// Where a word comes from, the likeliest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum From {
    /// It belongs to what stands before the dot.
    Member,
    /// A name that is defined, which stands near the cursor as it would there.
    NearName,
    /// Another word that does.
    Near,
    Keyword,
    /// A word that stands so, but far away.
    Far,
    /// A name that a text or a library defines.
    Name,
    /// A word of the text that stands only behind dots, or never.
    Unlike,
    /// One of another text that stands as it would here, and one that does not.
    Other,
    OtherUnlike,
}

/// The names among `known` that fit what is `typed`, by their texts.
fn names_of<'a>(
    known: &'a Offers,
    typed: &[char],
) -> (Vec<(Fit, &'a Offer)>, HashMap<&'a str, &'a Offer>) {
    let all = known.members.as_ref().unwrap_or(&known.names);
    let found: Vec<(Fit, &Offer)> = { all.iter() }
        .filter_map(|own| Fit::of(typed, &own.name).map(|fit| (fit, own)))
        .collect();
    let mut by_text: HashMap<&str, &Offer> = HashMap::new();
    for (_, own) in &found {
        by_text.entry(&own.name).or_insert(own);
    }
    // The words of a text have a macro of Rust without its sign.
    for (_, own) in &found {
        if let Some(bare) = own.name.strip_suffix('!') {
            by_text.entry(bare).or_insert(own);
        }
    }
    (found, by_text)
}

/// The words that fit what is `asked`, the likeliest first: of the names that are
/// `known`, of the words in the `own` text, of the keywords, which count in any case
/// where `any_case` says so, and of the words in the `other` texts.
pub(crate) fn fitting(
    asked: Asked<'_>,
    own: &[Word],
    keywords: (impl Iterator<Item = &'static str>, bool),
    other: &[&[Word]],
    known: &Offers,
) -> Vec<Suggestion> {
    let typed: Vec<char> = asked.typed.chars().collect();
    let (names, by_text) = names_of(known, &typed);
    let mut found: Vec<(Fit, From, usize, &str, Option<&Offer>)> = Vec::new();
    let is_member = known.members.is_some();
    let from = if is_member { From::Member } else { From::Name };
    for (index, (fit, own)) in names.into_iter().enumerate() {
        found.push((fit, from, index, &own.name, Some(own)));
    }
    // Behind the dot of something that is known only those words are offered that stand
    // behind another one, and none for nothing.
    let has_words = !is_member || !typed.is_empty();
    let is_like = |word: &Word| {
        if asked.is_member {
            word.is_member
        } else {
            word.is_other
        }
    };
    let is_offered = |word: &&Word| has_words && (!is_member || word.is_member);
    for word in own.iter().filter(is_offered) {
        if let Some(fit) = Fit::of(&typed, &word.text) {
            let offer = by_text.get(&*word.text).copied();
            let from = match (is_like(word), word.far <= NEAR) {
                (true, true) if offer.is_some() => From::NearName,
                (true, true) => From::Near,
                (true, false) => From::Far,
                (false, _) => From::Unlike,
            };
            found.push((fit, from, word.far, &word.text, offer));
        }
    }
    let (keywords, any_case) = keywords;
    if !asked.is_member {
        let small: Vec<char> = asked.typed.to_lowercase().chars().collect();
        let typed = if any_case { &small } else { &typed };
        for (index, word) in keywords.enumerate() {
            if let Some(fit) = Fit::of(typed, word) {
                found.push((fit, From::Keyword, index, word, None));
            }
        }
    }
    for (index, words) in other.iter().enumerate() {
        for word in words.iter().filter(is_offered) {
            if let Some(fit) = Fit::of(&typed, &word.text) {
                let from = if is_like(word) {
                    From::Other
                } else {
                    From::OtherUnlike
                };
                let offer = by_text.get(&*word.text).copied();
                found.push((fit, from, index, &word.text, offer));
            }
        }
    }
    found.sort_unstable_by_key(|(fit, from, index, word, _)| (*fit, *from, *index, *word));
    let is_loud = any_case && is_in_capitals(&typed);
    let most = if is_member { MEMBERS } else { MOST };
    let mut words: Vec<Suggestion> = Vec::new();
    for (_, from, _, word, offer) in found {
        let word = match offer {
            Some(offer) => offer.suggestion(),
            None if from == From::Keyword && is_loud => Suggestion::of(&word.to_uppercase()),
            None => Suggestion::of(word),
        };
        // A field and a function of a value can have the same name.
        let is_function = |own: &Suggestion| own.kind == Some(Kind::Function);
        let is_there = words.iter().any(|other| {
            let is_same = from != From::Member || is_function(other) == is_function(&word);
            other.text == word.text && is_same
        });
        if !is_there {
            words.push(word);
        }
        if words.len() == most {
            break;
        }
    }
    words
}

impl Suggestion {
    /// The word `text`, of which nothing is known.
    pub(crate) fn of(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }
}

impl Offer {
    fn suggestion(&self) -> Suggestion {
        Suggestion {
            text: self.name.to_string(),
            kind: Some(self.kind),
            takes: self.takes.clone(),
            gives: self.gives.clone(),
        }
    }
}

/// Whether `text` is a word of one of these `texts` as it stands.
pub(crate) fn is_known<'a>(text: &str, texts: impl IntoIterator<Item = &'a [Word]>) -> bool {
    { texts.into_iter().flatten() }.any(|word| &*word.text == text)
}

/// Whether `typed` has letters, all of them capitals.
fn is_in_capitals(typed: &[char]) -> bool {
    let mut letters = typed.iter().filter(|letter| letter.is_alphabetic());
    let is_capital = |letter: &&char| letter.is_uppercase();
    letters.next().is_some_and(|first| is_capital(&first)) && letters.all(|own| is_capital(&own))
}

#[cfg(test)]
mod tests;
