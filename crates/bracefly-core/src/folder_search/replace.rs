//! Replacing in the files of a folder, below the panel and the tabs: what a
//! step makes of a text, and how it changes a file on disk.
//!
//! No step trusts what it was told about a text. Replacing searches the text
//! again and goes on only when the listed matches are where they were;
//! taking a replacing back goes on only when the text is still the one that
//! it left, and bringing it back when the text is the one that it found. A
//! file that somebody else changed meanwhile stays as it is, and so does one
//! that cannot be written or whose encoding cannot hold the new text; the
//! outcome says why.

use std::borrow::Cow;
use std::fs;
use std::hash::{DefaultHasher, Hasher as _};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use super::{FileMatches, Run, matches};
use crate::chronicle::{self, Chronicle, Former};
use crate::editorconfig::Conventions;
use crate::encoding::{self, Encoding, Lacking};
use crate::file::{Endings, Guarded, LineEnding, Lock, ReplaceFile, Torn};
use crate::near::Followed;
use crate::regex::{Cache, Haystack, Replacement, ReplacementError};
use crate::replacements::Replacements;
use crate::rope::{Rope, TextSummary};
use crate::save::{FileStamp, Writer};
use crate::system_error::SystemError;
use crate::ui::Language;

/// Tells texts apart: the length and a hash of the bytes, however the text is
/// cut into pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fingerprint {
    length: usize,
    hash: u64,
}

impl Fingerprint {
    fn of<'a>(pieces: impl IntoIterator<Item = &'a str>) -> Self {
        let mut length = 0;
        let mut hasher = DefaultHasher::new();
        for piece in pieces {
            length += piece.len();
            hasher.write(piece.as_bytes());
        }
        let hash = hasher.finish();
        Self { length, hash }
    }
}

/// What a replacing did to a text, for taking it back and bringing it back.
#[derive(Debug)]
pub(crate) struct TextChange {
    forth: Replacements,
    back: Replacements,
    before: Fingerprint,
    after: Fingerprint,
    /// How the file encoded the text that the replacing found.
    encoding: Encoding,
    /// See [`TextChange::next`].
    next: Option<usize>,
}

/// Where a change leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// From the text that the replacing found to the one that it left.
    Forth,
    /// The other way.
    Back,
}

impl Way {
    /// The other way.
    pub(crate) const fn turned(self) -> Self {
        match self {
            Self::Forth => Self::Back,
            Self::Back => Self::Forth,
        }
    }
}

impl TextChange {
    /// The new texts that lead `way`, each with its place.
    pub(crate) const fn places(&self, way: Way) -> &Replacements {
        match way {
            Way::Forth => &self.forth,
            Way::Back => &self.back,
        }
    }

    /// Where the first of the listed matches after those that the replacing
    /// took starts in the text that it left; `None` when it took the last
    /// one.
    pub(crate) const fn next(&self) -> Option<usize> {
        self.next
    }

    /// How the file that the change is for encoded its text before the
    /// replacing, which can have taken the last character out of it that
    /// shows this.
    pub(crate) const fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Whether the text in `pieces` is one from which the change leads
    /// `way`.
    pub(crate) fn starts_at<'a>(
        &self,
        way: Way,
        pieces: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        Fingerprint::of(pieces) == self.ends(way).0
    }

    /// The texts where the change starts and ends when it leads `way`.
    const fn ends(&self, way: Way) -> (Fingerprint, Fingerprint) {
        match way {
            Way::Forth => (self.before, self.after),
            Way::Back => (self.after, self.before),
        }
    }
}

/// What to put into the places of the matches of a search.
#[derive(Debug)]
pub(crate) struct Order {
    run: Arc<Run>,
    /// The replacement for a text whose new lines end with a line feed.
    lf: Replacement,
    /// The one for a text whose new lines end with CRLF.
    crlf: Replacement,
}

impl Order {
    /// `text`, as typed in the field, for the matches of `run`: with
    /// `expression` it may hold groups and escapes.
    ///
    /// # Errors
    ///
    /// What is wrong with the text.
    pub(crate) fn new(
        run: Arc<Run>,
        text: &str,
        expression: bool,
        preserve_case: bool,
    ) -> Result<Self, ReplacementError> {
        let read = |ending: LineEnding| -> Result<Replacement, ReplacementError> {
            let replacement = if expression {
                Replacement::parse(text, &run.query().regex, ending.as_str())?
            } else {
                Replacement::literal(text, ending.as_str())
            };
            Ok(replacement.preserving_case(preserve_case))
        };
        let (lf, crlf) = (read(LineEnding::Lf)?, read(LineEnding::CrLf)?);
        Ok(Self { run, lf, crlf })
    }
}

/// What to do with the text of a file.
#[derive(Clone, Debug)]
pub(crate) enum Step {
    /// Replace the listed matches but those of some lines.
    Replace {
        order: Arc<Order>,
        listed: Arc<FileMatches>,
        /// The lines of `listed` to leave as they are, by index, in order.
        excluded: Vec<usize>,
        /// The matches before this byte of the text stay as they are too.
        from: usize,
    },
    /// Take a change back or bring it back.
    Put(Arc<TextChange>, Way),
}

/// Why a step left a file as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// Its text is not the one that the step is for.
    Changed,
    /// It is no longer there.
    Gone,
    /// It cannot be written, or not without a loss.
    ReadOnly,
    /// Its encoding cannot hold a character of the new text.
    Lacking(Lacking),
    /// The system did not let it be read or written.
    System(SystemError),
    /// The same, in the middle of it: its new text is whole in this other file alone.
    Torn(PathBuf),
    /// The editor failed.
    Broken,
}

impl Failure {
    /// Why the file at `path` cannot be read.
    fn reading(error: &io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound {
            Self::Gone
        } else {
            Self::System(error.into())
        }
    }

    /// The reason for the interface in `language`.
    pub(crate) fn message(&self, language: Language) -> Cow<'_, str> {
        let (english, german) = match self {
            Self::Changed => ("changed since the search", "seit der Suche geändert"),
            Self::Gone => ("no longer exists", "nicht mehr vorhanden"),
            Self::ReadOnly => ("read-only", "schreibgeschützt"),
            Self::Broken => ("internal error", "interner Fehler"),
            Self::Lacking(lacking) => return Cow::Owned(lacking.message(language)),
            Self::System(error) => return error.message(language),
            Self::Torn(whole) => {
                let whole = whole.display();
                let english = format!("written only in part, the whole text is in {whole}");
                let german =
                    format!("nur teilweise geschrieben, der vollständige Text liegt in {whole}");
                return Cow::Owned(language.pick(&english, &german).into_owned());
            }
        };
        language.pick(english, german)
    }
}

impl Step {
    /// How many places of the text it is for.
    pub(crate) fn places(&self) -> usize {
        match self {
            Self::Replace {
                listed,
                excluded,
                from,
                ..
            } => listed
                .lines
                .iter()
                .enumerate()
                .filter(|(index, _)| excluded.binary_search(index).is_err())
                .flat_map(|(_, line)| &line.matches)
                .filter(|found| found.start >= *from)
                .count(),
            Self::Put(change, way) => change.places(*way).len(),
        }
    }

    /// Where the change of this step leads.
    pub(crate) const fn way(&self) -> Way {
        match self {
            Self::Replace { .. } => Way::Forth,
            Self::Put(_, way) => *way,
        }
    }

    /// The change that this step makes of `text`, which its file has in
    /// `encoding` and whose new lines end with `ending`; `None` when the text
    /// is already as the step would leave it.
    ///
    /// # Errors
    ///
    /// [`Failure::Changed`] when the text is not the one that the step is
    /// for.
    pub(crate) fn plan(
        &self,
        text: &str,
        encoding: Encoding,
        ending: LineEnding,
        cache: &mut Option<Cache>,
    ) -> Result<Option<Arc<TextChange>>, Failure> {
        match self {
            Self::Replace {
                order,
                listed,
                excluded,
                from,
            } => {
                let regex = &order.run.query().regex;
                let cache = cache.get_or_insert_with(|| regex.cache());
                let now =
                    matches::lines(text, regex, cache, listed.count(), &AtomicBool::new(false));
                if now != listed.lines {
                    return Err(Failure::Changed);
                }
                let replacement = match ending {
                    LineEnding::Lf => &order.lf,
                    LineEnding::CrLf => &order.crlf,
                };
                let haystack = Haystack::new(text);
                let mut forth = Replacements::default();
                let mut next = None;
                for (index, line) in now.iter().enumerate() {
                    let stays = excluded.binary_search(&index).is_ok();
                    for found in &line.matches {
                        if stays || found.start < *from {
                            next = next.or(Some(found.start));
                            continue;
                        }
                        next = None;
                        forth.push(found.clone(), |out| {
                            replacement.write(regex, cache, &haystack, found, out);
                        });
                    }
                }
                let change = TextChange {
                    next: next.map(|at| forth.moved(at)),
                    back: forth.reversed(text),
                    before: Fingerprint::of([text]),
                    after: Fingerprint::of(forth.pieces(text)),
                    encoding,
                    forth,
                };
                Ok((change.before != change.after).then(|| Arc::new(change)))
            }
            Self::Put(change, way) => {
                let now = Fingerprint::of([text]);
                let (from, to) = change.ends(*way);
                if now == from {
                    Ok(Some(Arc::clone(change)))
                } else if now == to {
                    Ok(None)
                } else {
                    Err(Failure::Changed)
                }
            }
        }
    }
}

/// What came of a file: the change made to it, if any, or why it stays as
/// it is.
pub(crate) type Outcome = Result<Option<Arc<TextChange>>, Failure>;

/// A file on disk and what to do with it.
#[derive(Debug)]
pub(crate) struct Task {
    pub(crate) path: PathBuf,
    pub(crate) step: Step,
    /// The links to other computers that the user has agreed to.
    pub(crate) followed: Followed,
}

/// A file's new content, not written yet.
struct Prepared {
    /// The file as it was when it was read, and its text.
    stamp: FileStamp,
    before: String,
    change: Arc<TextChange>,
    content: Vec<u8>,
}

impl Task {
    /// The file as the system describes it. The search follows no links, so one that lies
    /// there now took the place of the file, and one to another computer on the way there
    /// is asked for nothing.
    fn look_at(&self) -> Result<FileStamp, Failure> {
        if !self.followed.reaches(&self.path) {
            return Err(Failure::Changed);
        }
        let metadata =
            fs::symlink_metadata(&self.path).map_err(|error| Failure::reading(&error))?;
        if !metadata.is_file() {
            return Err(Failure::Changed);
        }
        FileStamp::from_metadata(&metadata).map_err(|error| Failure::reading(&error))
    }

    /// Reads the file and makes its new content; `None` when it is already
    /// as it is to be.
    fn prepare(&self, cache: &mut Option<Cache>) -> Result<Option<Prepared>, Failure> {
        let stamp = self.look_at()?;
        let bytes = fs::read(&self.path).map_err(|error| Failure::reading(&error))?;
        let single_byte = || Conventions::default().of(&self.path).single_byte();
        let file = encoding::decode(&bytes, single_byte).ok_or(Failure::Changed)?;
        let text = &*file.text;
        let ending = Endings::from(TextSummary::of(text)).most();
        let Some(change) = self.step.plan(text, file.encoding, ending, cache)? else {
            return Ok(None);
        };
        if file.lossy || Lock::of(&self.path).is_some() {
            return Err(Failure::ReadOnly);
        }
        let places = change.places(self.step.way());
        let encoding = file.encoding.unless_still(change.encoding(), [text].iter());
        let content = encoding
            .encode(places.pieces(text), places.new_length(text))
            .map_err(Failure::Lacking)?;
        Ok(Some(Prepared {
            stamp,
            before: file.text.into_owned(),
            change,
            content,
        }))
    }

    /// What the step would make of the file as it is now, without a write.
    pub(crate) fn look(&self, cache: &mut Option<Cache>) -> Outcome {
        let prepared = self.prepare(cache)?;
        Ok(prepared.map(|prepared| prepared.change))
    }

    /// Changes the file as write `number` of `writer`, its encoding and its line
    /// endings kept. Its text before and after that goes to `keeper`.
    pub(super) fn run(
        &self,
        writer: &Writer,
        number: u64,
        keeper: &Chronicle,
        cache: &mut Option<Cache>,
    ) -> Outcome {
        writer
            .alone(&self.path, number, |replace| match self.prepare(cache)? {
                Some(mut prepared) => {
                    let (before, since) = (
                        std::mem::take(&mut prepared.before),
                        prepared.stamp.modified,
                    );
                    let keeps = keeper.keeps() && chronicle::fits(before.len());
                    let change = self.write(prepared, replace).inspect_err(|failure| {
                        // Its old text is nowhere else any more.
                        if keeps && matches!(failure, Failure::Torn(_)) {
                            let former = Former {
                                text: Rope::from(&*before),
                                since,
                                is_own: false,
                            };
                            keeper.keep(&self.path, &[former]);
                        }
                    })?;
                    if keeps {
                        let places = change.places(self.step.way());
                        let after: String = places.pieces(&before).collect();
                        let texts = [(before, since, false), (after, SystemTime::now(), true)];
                        let texts = texts.map(|(text, since, is_own)| Former {
                            text: Rope::from(&*text),
                            since,
                            is_own,
                        });
                        keeper.keep(&self.path, &texts);
                    }
                    Ok(Some(change))
                }
                None => Ok(None),
            })?
            .ok_or(Failure::Changed)
    }

    /// Writes what was `prepared` for the file, unless another program has
    /// written it meanwhile.
    fn write(
        &self,
        prepared: Prepared,
        replace: &dyn ReplaceFile,
    ) -> Result<Arc<TextChange>, Failure> {
        let fits = || self.look_at().is_ok_and(|stamp| stamp == prepared.stamp);
        if !fits() {
            return Err(Failure::Changed);
        }
        let guarded = Guarded::new(&prepared.content, &fits);
        let written = replace.replace_file(&self.path, &guarded);
        if guarded.was_refused() {
            return Err(Failure::Changed);
        }
        written.map_err(|error| match Torn::of(&error) {
            Some(torn) => Failure::Torn(torn.whole.clone()),
            None => Failure::System(error.into()),
        })?;
        Ok(prepared.change)
    }
}

#[cfg(test)]
#[path = "replace_tests.rs"]
pub(super) mod tests;
