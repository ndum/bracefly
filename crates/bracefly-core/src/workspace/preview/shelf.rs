//! The pictures of a preview. How large each is, a thread finds out first, because the
//! page is laid out by that, and another one then reads those that are in sight, at the
//! size at which they show. The next size of a page has them read again, so that
//! nothing is kept but what shows, and of very many only those near what is in sight.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::layout::{Laid, Shown, Sizes};
use crate::markdown::Target;
use crate::near::Followed;
use crate::pictures::{self, Bitmap, Decoder, Stamp};
use crate::ui::{Event, Platform};
use crate::workspace::slot::Slot;

/// The folder of the text, and the one that its pictures have to lie in.
pub(super) type Base = (PathBuf, PathBuf);

/// A picture at the size at which it shows.
type Key = (Target, (u32, u32));

/// The pixels of some of them.
type Read = Vec<(Key, Option<Arc<Bitmap>>)>;

/// What a look at the files found: those that are other ones than before, each with its
/// size.
type Found = Vec<(Target, Stamp, Option<(u32, u32)>)>;

/// The most bytes of pixels that are kept of what is out of sight.
const MOST_BYTES: usize = if cfg!(test) {
    40_000
} else {
    128 * 1024 * 1024
};

/// The pictures.
#[derive(Debug, Default)]
pub(super) struct Shelf {
    /// What is known of each, and how often that changed.
    pub(super) sizes: Sizes,
    pub(super) revision: usize,
    stamps: HashMap<Target, Stamp>,
    /// Their pixels; none for one that the system could not read.
    bitmaps: HashMap<Key, Option<Arc<Bitmap>>>,
    looking: Option<Slot<Found>>,
    reading: Option<Slot<Read>>,
    /// Whether files may have changed since the last look, and whether the page has.
    is_stale: bool,
    is_new: bool,
    base: Option<Base>,
}

/// The picture and the size of `shown`, in whole pixels.
fn key_of(shown: &Shown) -> Key {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a size on a page, never less than zero"
    )]
    let whole = |side: f32| (side as u32).max(1);
    let size = (whole(shown.area.width), whole(shown.area.height));
    (Target::clone(&shown.source), size)
}

/// The file of `source`, as far as it is one that shows.
fn file_of(source: &str, (folder, root): &Base) -> Option<PathBuf> {
    pictures::file_in(source, folder, root)
}

impl Shelf {
    /// How many pictures have their pixels here.
    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.bitmaps.len()
    }

    /// Whether a look at the files was begun.
    #[cfg(test)]
    pub(super) fn has_looked(&self) -> bool {
        self.looking.is_some() || !self.sizes.is_empty()
    }

    /// What the last look found of `source`, with none for a file that is not read.
    #[cfg(test)]
    pub(super) fn stamp(&self, source: &str) -> Option<Stamp> {
        self.stamps.get(source).copied()
    }

    /// Files may have changed.
    pub(super) const fn files_changed(&mut self) {
        self.is_stale = true;
    }

    /// The page is `laid` now. What shows nowhere on it is let go.
    pub(super) fn page_changed(&mut self, laid: &Laid) {
        self.is_new = true;
        if !self.bitmaps.is_empty() {
            let keys: HashSet<Key> = laid.pictures.iter().map(key_of).collect();
            self.bitmaps.retain(|key, _| keys.contains(key));
        }
    }

    /// The pixels of `shown`, once they are there.
    pub(super) fn bitmap(&self, shown: &Shown) -> Option<Arc<Bitmap>> {
        self.bitmaps.get(&key_of(shown)).cloned().flatten()
    }

    /// Takes what the threads found; returns whether something shows otherwise.
    pub(super) fn take(&mut self, base: &Base) -> bool {
        let mut changed = false;
        if self.base.as_ref() != Some(base) {
            // The same names mean other files in another folder.
            *self = Self {
                revision: self.revision + 1,
                base: Some(base.clone()),
                ..Self::default()
            };
            changed = true;
        }
        if let Some(found) = self.looking.as_ref().and_then(Slot::take) {
            self.looking = None;
            if !found.is_empty() {
                // What is being read can be the pixels of before.
                self.reading = None;
            }
            for (source, stamp, size) in found {
                self.bitmaps.retain(|(own, _), _| *own != source);
                self.stamps.insert(Target::clone(&source), stamp);
                if self.sizes.insert(source, size) != Some(size) {
                    self.revision += 1;
                }
                changed = true;
            }
        }
        if let Some(read) = self.reading.as_ref().and_then(Slot::take) {
            self.reading = None;
            self.bitmaps.extend(read);
            changed = true;
        }
        changed
    }

    /// Has threads find out what is missing of the pictures of `laid`: how large they
    /// are and, of those between the heights `from` and `to`, their pixels.
    pub(super) fn ask(
        &mut self,
        laid: &Laid,
        (from, to): (f32, f32),
        base: &Base,
        followed: &Followed,
        platform: &mut dyn Platform,
    ) {
        let Some(decode) = platform.picture_decoder() else {
            return;
        };
        if self.looking.is_none() && (self.is_stale || self.is_new) {
            let is_stale = std::mem::take(&mut self.is_stale);
            self.is_new = false;
            let mut seen: HashSet<&Target> = HashSet::new();
            let sources = laid.pictures.iter().map(|shown| &shown.source);
            let sources: Vec<(Target, Option<Stamp>)> = sources
                .filter(|source| is_stale || !self.sizes.contains_key(*source))
                .filter(|source| seen.insert(source))
                .map(|source| (Target::clone(source), self.stamps.get(source).copied()))
                .collect();
            if !sources.is_empty() {
                let (base, followed) = (base.clone(), followed.clone());
                self.looking = Some(Slot::of(Event::Previewed, platform, move || {
                    let is_near = followed.reaches(&base.1);
                    looked(sources, &base, is_near)
                }));
            }
        }
        if self.reading.is_some() {
            return;
        }
        let is_near = |shown: &&Shown| {
            let area = shown.area;
            area.y < to && area.y + area.height > from
        };
        let is_there = |shown: &&Shown| matches!(self.sizes.get(&shown.source), Some(Some(_)));
        let wanted = { laid.pictures.iter() }.filter(is_near).filter(is_there);
        let wanted: HashSet<Key> = wanted.map(key_of).collect();
        let bytes = { self.bitmaps.values().flatten() }.map(|own| own.data.len());
        if bytes.sum::<usize>() > MOST_BYTES {
            self.bitmaps.retain(|key, _| wanted.contains(key));
        }
        let missing = wanted.into_iter();
        let missing = missing.filter(|key| !self.bitmaps.contains_key(key));
        let missing: Vec<Key> = missing.collect();
        if !missing.is_empty() {
            let (base, followed) = (base.clone(), followed.clone());
            self.reading = Some(Slot::of(Event::Previewed, platform, move || {
                let is_near = followed.reaches(&base.1);
                read(missing, &base, is_near, decode)
            }));
        }
    }
}

/// How large the pictures `sources` are, except for those whose files are the same as
/// at the look before, which gave the stamps. None shows where the folder is not near:
/// by a link it lies on another computer now.
fn looked(sources: Vec<(Target, Option<Stamp>)>, base: &Base, is_near: bool) -> Found {
    let look = |(source, before): (Target, Option<Stamp>)| {
        let file = file_of(&source, base).filter(|_| is_near);
        let stamp = file.as_deref();
        let stamp = stamp.and_then(|file| pictures::stamp_of(file, &base.1));
        if before == Some(stamp) {
            return None;
        }
        let file = file.filter(|_| stamp.is_some());
        let size = file.and_then(|file| Some(pictures::read(&file, &base.1)?.1.size()));
        Some((source, stamp, size))
    };
    sources.into_iter().filter_map(look).collect()
}

/// The pixels of the pictures `keys`; none where the folder is not near.
fn read(keys: Vec<Key>, base: &Base, is_near: bool, decode: Decoder) -> Read {
    let read = |key: Key| {
        let (source, size) = &key;
        let file = file_of(source, base).filter(|_| is_near);
        let bitmap = file.and_then(|file| at(&file, &base.1, *size, decode));
        (key, bitmap)
    };
    keys.into_iter().map(read).collect()
}

/// The picture in `file` at `size`.
fn at(file: &Path, root: &Path, size: (u32, u32), decode: Decoder) -> Option<Arc<Bitmap>> {
    let (bytes, measured) = pictures::read(file, root)?;
    measured.at(&bytes, size, decode).map(Arc::new)
}
