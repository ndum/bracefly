//! What the words of the list are gathered from: the words of the open texts, the
//! names that they define, and those that the files of the folder define, which a
//! thread reads when somebody types the first word of a language.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Workspace;
use crate::completing::{Word, is_known, words_around, words_beside};
use crate::lang::Language;
use crate::names::{
    self, Around, Beside, Defined, Index, Offers, Place, Way, go_together, has_names,
};
use crate::rope::Rope;
use crate::ui::{Event, Platform};
use crate::view::Typed;
use crate::workspace::slot::Slot;

/// The most other texts whose words and names are offered.
const TEXTS: usize = 16;
/// How long the files are not read again at least after one of them changed, and how
/// many times as long as that took the last time, so that it never keeps a computer
/// busy.
const REST: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(10)
};
const TIMES: u32 = if cfg!(test) { 0 } else { 50 };

/// What is known of a text that is open, by the version of the text.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    version: u64,
    pub(super) words: Arc<[Word]>,
    /// What it defines, once somebody typed in a language that can use it.
    names: Option<Arc<[Defined]>>,
}

/// What a thread gathered for a word.
#[derive(Debug, Default)]
pub(super) struct Gathered {
    /// The words of the text itself.
    pub(super) own: Vec<Word>,
    /// Those of the others.
    pub(super) others: Vec<Kept>,
    /// The names that can stand there.
    pub(super) offers: Offers,
}

impl Gathered {
    /// Whether what belongs to the value before the dot is known.
    pub(super) const fn has_members(&self) -> bool {
        self.offers.members.is_some()
    }

    /// Whether `text` is a word or a name as it stands.
    pub(super) fn has(&self, text: &str) -> bool {
        let others = self.others.iter().map(|other| &*other.words);
        let offers = &self.offers;
        let mut names = offers.members.as_ref().unwrap_or(&offers.names).iter();
        names.any(|own| *own.name == *text) || is_known(text, others.chain([self.own.as_slice()]))
    }
}

/// What the files of the folder of a window define.
#[derive(Debug, Default)]
pub(super) struct Files {
    /// The folder, and one of the languages that they were read for.
    of: Option<(PathBuf, Language)>,
    index: Option<Arc<Index>>,
    /// What a thread reads, with how long that takes.
    coming: Option<Slot<(Index, Duration)>>,
    /// Whether one of them changed since they were read, when that was, and how long
    /// it took.
    is_stale: bool,
    read: Option<(Instant, Duration)>,
    /// How many times they were read.
    pub(super) readings: u64,
}

impl Files {
    /// One of the files has changed.
    pub(super) const fn changed(&mut self) {
        self.is_stale = true;
    }

    /// Has a thread read the files below `root` for `language`, unless that is known
    /// by now.
    fn want(&mut self, root: &Path, language: Language, platform: &mut dyn Platform) {
        let is_same = { self.of.as_ref() }
            .is_some_and(|(known, own)| known == root && go_together(*own, language));
        if !is_same {
            *self = Self {
                of: Some((root.to_owned(), language)),
                readings: self.readings,
                ..Self::default()
            };
        }
        let is_due = self.read.is_none_or(|(at, took)| {
            self.is_stale && at.elapsed() >= REST.max(took.saturating_mul(TIMES))
        });
        if self.coming.is_some() || !is_due {
            return;
        }
        self.is_stale = false;
        let (root, before) = (root.to_owned(), self.index.clone());
        self.coming = Some(Slot::of(Event::Gathered, platform, move || {
            let begun = Instant::now();
            let index = Index::of(&root, language, before.as_deref());
            (index, begun.elapsed())
        }));
    }

    /// Whether they were read for a language whose files have this `extension`.
    #[cfg(test)]
    pub(super) fn is_for(&self, extension: &str) -> bool {
        let name = format!("a.{extension}");
        let of = Language::detect(Path::new(&name), "");
        self.index.is_some()
            && self
                .of
                .as_ref()
                .is_some_and(|(_, language)| *language == of)
    }

    /// Takes what a thread has read; returns whether something came.
    pub(super) fn arrive(&mut self) -> bool {
        let Some((index, took)) = self.coming.as_ref().and_then(Slot::take) else {
            return false;
        };
        self.coming = None;
        self.index = Some(Arc::new(index));
        self.read = Some((Instant::now(), took));
        self.readings += 1;
        true
    }
}

/// Another text that is open.
struct Other {
    version: u64,
    text: Rope,
    language: Language,
    path: Option<PathBuf>,
}

impl Other {
    /// What is known of it for somebody who types in `language`, as far as `kept`
    /// does not have that yet.
    fn read(&self, language: Language, kept: &[Kept], limits: crate::lex::Limits) -> Kept {
        let known = kept.iter().find(|known| known.version == self.version);
        let signs = self.language.definition().name_signs();
        let words = known.map(|known| Arc::clone(&known.words));
        let names = known.and_then(|known| known.names.clone());
        let is_wanted = names.is_none() && self.goes_with(language);
        let define = || names::defined_in(&self.text, self.language, limits);
        Kept {
            version: self.version,
            words: words.unwrap_or_else(|| words_beside(&self.text, signs).into()),
            names: names.or_else(|| is_wanted.then(define)),
        }
    }

    /// Whether its names can be used in `language`.
    fn goes_with(&self, language: Language) -> bool {
        has_names(language) && go_together(self.language, language)
    }
}

/// What a thread needs to find out what stands in a place of the active text.
struct Known {
    own: Other,
    others: Vec<Other>,
    /// What was known of the others before.
    kept: Vec<Kept>,
    index: Option<Arc<Index>>,
    language: Language,
    limits: crate::lex::Limits,
}

impl Known {
    /// Reads the other texts, and gives what `find` finds with all that is known, for
    /// the place at byte `start` with what is `typed` there.
    fn look<T>(
        self,
        (start, typed, is_member): (usize, String, bool),
        find: impl FnOnce(&Place, &Around<'_>) -> T,
    ) -> (Vec<Kept>, T) {
        let known: Vec<Kept> = { self.others.iter() }
            .map(|other| other.read(self.language, &self.kept, self.limits))
            .collect();
        let beside: Vec<Beside> = { self.others.into_iter().zip(&known) }
            .filter(|(other, _)| other.goes_with(self.language))
            .map(|(other, known)| Beside {
                path: other.path,
                language: other.language,
                names: known.names.clone().unwrap_or_default(),
            })
            .collect();
        let place = Place {
            text: self.own.text,
            outer: self.own.language,
            language: self.language,
            start,
            typed,
            is_member,
            path: self.own.path,
        };
        let around = Around {
            limits: self.limits,
            beside: &beside,
            index: self.index.as_deref(),
        };
        let found = find(&place, &around);
        (known, found)
    }
}

impl Workspace {
    /// What is there for a thread that looks at the text with this `version`, of which
    /// a part is in `language`.
    fn known(
        &mut self,
        version: u64,
        language: Language,
        platform: &mut dyn Platform,
    ) -> Option<Known> {
        let limits = self.settings().for_files().limits;
        let root = self.folder().map(Path::to_path_buf);
        if let Some(root) = root.filter(|_| has_names(language)) {
            self.completing.files.want(&root, language, platform);
        }
        let (mut own, mut others) = (None, Vec::new());
        for document in self.editor.borrow().documents() {
            let document = document.borrow();
            let view = &document.view;
            if !document.is_text() || document.is_made_text() {
                continue;
            }
            let text = Other {
                version: view.text_version(),
                text: view.text.clone(),
                language: view.language(),
                path: view.path.clone(),
            };
            if text.version == version {
                own = Some(text);
            } else {
                others.push(text);
            }
        }
        // The texts in the same language come first.
        others.sort_by_key(|other| other.language != language);
        others.truncate(TEXTS);
        Some(Known {
            own: own?,
            others,
            kept: self.completing.kept.clone(),
            index: self.completing.files.index.clone(),
            language,
            limits,
        })
    }

    /// Has a thread gather what can complete what is `typed` in the text with this
    /// `version`.
    pub(super) fn gather_words(
        &mut self,
        version: u64,
        typed: &Typed,
        platform: &mut dyn Platform,
    ) -> Option<Slot<Gathered>> {
        let known = self.known(version, typed.language, platform)?;
        let typed = typed.clone();
        Some(Slot::of(Event::Gathered, platform, move || {
            let signs = known.own.language.definition().name_signs();
            let at = typed.start + typed.text.len();
            let own = words_around(&known.own.text, at, signs);
            let place = (typed.start, typed.text, typed.is_member);
            let (others, offers) = known.look(place, names::offers);
            Gathered {
                own,
                others,
                offers,
            }
        }))
    }

    /// Has a thread find the ways to call the function whose bracket lies at byte
    /// `bracket` of the text with this `version`, where it is in `language`.
    pub(super) fn gather_ways(
        &mut self,
        (version, language): (u64, Language),
        bracket: usize,
        platform: &mut dyn Platform,
    ) -> Option<Slot<Vec<Way>>> {
        let known = self.known(version, language, platform)?;
        let place = (bracket, String::new(), false);
        Some(Slot::of(Event::Gathered, platform, move || {
            known.look(place, names::ways).1
        }))
    }
}
