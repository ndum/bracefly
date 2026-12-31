//! Files that other programs change, delete or move. The window asks the
//! platform layer to watch its folder as a tree, without the folders that every
//! folder feature skips and without `node_modules` and `target`, and the folder
//! of every open file outside that tree. When something changed there, every
//! open file is checked against the stamp the editor took when it last read or
//! wrote the file: the modification time and the size, which tell the editor's
//! own saves apart. A save does the same before it writes, because the word of
//! the system can come after the pause of automatic saving. A file without
//! unsaved changes is reloaded at once, keeping the cursors and the first line;
//! a file with unsaved changes gets a bar with Reload and Keep Mine; a file
//! that is gone stays open with its text, its tab struck through, and a bar.
//! Automatic saving waits for both until the user decides; Save writes such a
//! file only in the active tab.
//!
//! The new text of a file is held against the old one beside the windows
//! ([`Renewal`]), which show the old one until then. Nobody waits for it,
//! because a file such as a log can change many times a second while the user
//! types in another one. When there is not enough memory for what changed, the
//! bar with Reload and Keep Mine comes, too.
//!
//! Checking every open file on every change costs a look at a few files and
//! covers the changes that a full buffer of the system lost. Whether the system
//! lets the editor write a file is asked again only when there is a sign of a
//! change or when it did not before, because that opens the file for writing.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Instant;

use super::Workspace;
use super::document::{Document, Shared};
use crate::editorconfig::Conventions;
use crate::file::Lock;
use crate::frame::Viewport;
use crate::near;
use crate::programs::command::brief;
use crate::reading::{Comparison, Unreadable};
use crate::save::{FileStamp, Version};
use crate::ui::Platform;
use crate::watch::{Scope, Watch};
use crate::work;

/// What another program did to the file of a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outside {
    /// It changed the file while the tab had unsaved changes.
    Changed,
    /// It deleted or moved the file.
    Gone,
}

/// A file that another program changed, while it is held against the text of
/// its tabs.
#[derive(Debug)]
pub(super) struct Renewal {
    comparison: Comparison,
    /// What it is held against. With another text what comes of it means
    /// nothing any more.
    version: Version,
    /// Whether the user asked for the text of the file with Reload, which
    /// takes the place of changes that are not saved.
    is_wanted: bool,
}

impl Renewal {
    /// Waits for its end, at most up to `until`.
    pub(super) fn wait(&self, until: Option<Instant>) {
        self.comparison.wait(until);
    }

    /// When it began.
    pub(super) const fn since(&self) -> Instant {
        self.comparison.since()
    }
}

impl Workspace {
    /// The folders the window needs watched: that of the settings file for the
    /// file alone, the window's own as a tree, the open ones in the tree that
    /// lie behind a link, and the folder of each open file that the tree's
    /// watch does not see, also of the one that a link leads to.
    fn wanted_watches(&self) -> Vec<Watch> {
        let tree = self.tree.as_ref();
        let mut watches = self.editor.borrow().settings.watches().to_vec();
        let by = |folder: &Path, scope| Watch::new(folder.to_path_buf(), scope).by(&self.followed);
        watches.extend(tree.map(|tree| by(&tree.root, Scope::Tree)));
        watches.extend(self.repository_watches());
        let mut add = |folder: &Path| {
            let watch = by(folder, Scope::Entries);
            if !watches.contains(&watch) {
                watches.push(watch);
            }
        };
        for folder in tree.iter().flat_map(|tree| &tree.behind_links) {
            add(folder);
        }
        let is_seen = |folder: &Path| tree.is_some_and(|tree| tree.is_watched(folder));
        for tab in self.tabs.iter() {
            let doc = tab.doc();
            let own = doc.view.path.as_deref().and_then(Path::parent);
            if let Some(folder) = own
                && !is_seen(doc.folder.as_deref().unwrap_or(folder))
            {
                add(folder);
            }
            let behind = doc.behind.as_deref().and_then(Path::parent);
            if let Some(folder) = behind.filter(|folder| !is_seen(folder)) {
                add(folder);
            }
        }
        watches
    }

    /// Tells the platform layer what to watch when that changed.
    pub(super) fn update_watches(&mut self, platform: &mut dyn Platform) {
        let wanted = self.wanted_watches();
        if wanted != self.watches {
            platform.watch(&wanted);
            self.watches = wanted;
        }
    }

    /// Something changed in the watched folders: every open file is checked,
    /// and the tree shows what came and went, unless a name is being typed
    /// in it. Returns whether the window changed.
    pub(super) fn files_changed(&mut self, viewport: &Viewport) -> bool {
        self.look_again(viewport) || self.field.is_none() && self.tree.is_some()
    }

    /// The same, and returns whether something is not as the window knew it.
    pub(super) fn look_again(&mut self, viewport: &Viewport) -> bool {
        let mut changed = false;
        let mut conventions = self.conventions();
        let mut seen = HashSet::new();
        for index in 0..self.tabs.len() {
            // Nobody asks behind a link that somebody put into the way.
            let path = self.tabs[index].doc().view.path.clone();
            let far = path.and_then(|path| self.followed.far_link(&path, &mut seen));
            if far.is_some() {
                changed |= note_gone(&mut self.tabs[index].doc_mut());
                continue;
            }
            changed |= self.follow_conventions(index, &mut conventions, viewport);
            changed |= self.check_tab(index);
        }
        if self.field.is_none()
            && let Some(tree) = &mut self.tree
        {
            changed |= tree.rebuild();
        }
        changed
    }

    /// Takes what the `.editorconfig` files and the settings say now of the
    /// text of tab `index`; returns whether the window changed.
    pub(super) fn follow_conventions(
        &self,
        index: usize,
        conventions: &mut Conventions,
        viewport: &Viewport,
    ) -> bool {
        let tab = &self.tabs[index];
        let island = self.island(self.tabs.side_of(index), viewport);
        let shown = self.tabs.is_shown(index);
        let shown = shown.then(|| self.text_area_on(&island));
        let mut doc = tab.doc_mut();
        let properties = match &doc.view.path {
            Some(path) => conventions.of(path),
            None => conventions.without_file(),
        };
        if *doc.view.properties() == properties {
            return false;
        }
        let before = doc.view.look();
        match shown.flatten() {
            Some((_, text)) => {
                let view = doc.view_of(tab.id);
                view.rewrap(&text, |view| view.set_properties(properties));
            }
            None => doc.view.set_properties(properties),
        }
        doc.view.look() != before
    }

    /// Checks the file of tab `index`, to which no link leads that nobody agreed to, against
    /// the stamp the editor took; returns whether the window changed.
    fn check_tab(&self, index: usize) -> bool {
        self.tabs
            .get(index)
            .is_some_and(|tab| check_by(&mut tab.doc_mut(), look_there))
    }

    /// Reload on the bar: the file's text replaces the tab's, as one step
    /// of undo, once it is there; the bar stays until then.
    pub(super) fn reload_tab(&self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            begin_renewal(&mut tab.doc_mut(), true);
        }
    }

    /// Takes the files that other programs changed and that are held against
    /// their texts by now, and tells why Reload brought nothing. Returns
    /// whether the window changed.
    pub(super) fn follow_renewals(&self, platform: &mut dyn Platform) -> bool {
        let now = Instant::now();
        let mut changed = false;
        let mut untold = Vec::new();
        for tab in self.tabs.iter() {
            let mut doc = tab.doc_mut();
            let until = doc.reader.deadline(now, false);
            changed |= follow_renewal(&mut doc, until);
            if doc.rests.is_some_and(|until| until <= now) {
                doc.rests = None;
                changed |= check_again(&mut doc);
            }
            if let Some(reason) = doc.unrenewed.take() {
                untold.extend(doc.view.path.clone().map(|path| (path, reason)));
            }
        }
        for (path, reason) in untold {
            platform.show_error(&self.unreadable(&path, &reason));
        }
        changed
    }

    /// Whether the text of `document` may go where its path leads. Where
    /// others can write into the folder, one of them can have put a link to
    /// any file of the user in the place of this one since it was read; then
    /// the user is asked.
    fn may_write_behind(&self, document: &Shared, platform: &mut dyn Platform) -> bool {
        let end = {
            let mut doc = document.borrow_mut();
            doc.look_behind();
            let is_other = doc.behind != doc.end;
            doc.behind.clone().filter(|_| is_other)
        };
        let Some(end) = end else {
            return true;
        };
        let path = document.borrow().view.path.clone().unwrap_or_default();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let (name, place) = (brief(&name, 80), brief(&near::readable(&end), 200));
        let english = format!(
            "Write to the file that the link leads to?\n\
             \n\
             {name} has been replaced by a link since it was opened. It leads to this file:\n\
             {place}"
        );
        let german = format!(
            "In die Datei schreiben, zu der die Verknüpfung führt?\n\
             \n\
             {name} wurde seit dem Öffnen durch eine Verknüpfung ersetzt. Sie führt zu dieser \
             Datei:\n\
             {place}"
        );
        let question = self.language.pick(&english, &german);
        let write = self.language.pick("Write", "Schreiben");
        let cancel = self.language.pick("Cancel", "Abbrechen");
        let agrees = platform.confirm_with_care(&question, &write, &cancel);
        if agrees {
            document.borrow_mut().end = Some(end);
        }
        agrees
    }

    /// Keep Mine on the bar, and Save for a file that another program changed
    /// or removed: the text of tab `index` is written.
    pub(super) fn write_back(&self, index: usize, platform: &mut dyn Platform) {
        let path = self.tabs[index].doc().view.path.clone();
        if path.is_some_and(|path| !self.may_follow(&path, platform)) {
            return;
        }
        let document = &self.tabs[index].doc;
        if !self.may_write_behind(document, platform) {
            return;
        }
        {
            let mut doc = document.borrow_mut();
            if doc.outside == Some(Outside::Gone) {
                // It can have come back since. One with another text stays as
                // it is: the save finds it, too, or the tab takes its text.
                look(&mut doc);
                if doc.renewal.is_some() {
                    return;
                }
            } else if doc.outside == Some(Outside::Changed) {
                // The user decided against what the file holds now, also
                // when the write fails and the bar tells why.
                let stamp = doc.view.path.as_deref().map(FileStamp::of);
                doc.stamp = stamp.and_then(Result::ok).or(doc.stamp);
                doc.outside = None;
                doc.renewal = None;
                doc.lock = None;
                doc.writes_over = true;
            }
        }
        self.write_soon(document, platform);
    }
}

/// Checks the file of `doc` against the stamp the editor took; returns
/// whether the document changed. While a write of the file runs, the check
/// waits for its end, when the stamp of the write is known, and while the file
/// is being read, for the text. After that it waits a while, too.
pub(super) fn check(doc: &mut Document) -> bool {
    check_by(doc, look)
}

/// The same, where `look` looks at the file.
fn check_by(doc: &mut Document, look: impl FnOnce(&mut Document) -> bool) -> bool {
    let is_read = doc.is_being_read() || doc.renewal.is_some();
    if doc.saving.is_some() || is_read || doc.rests.is_some() {
        doc.recheck = true;
        return false;
    }
    look(doc)
}

/// Makes up for a check that had to wait, if there was one; returns whether
/// the document changed.
pub(super) fn check_again(doc: &mut Document) -> bool {
    std::mem::take(&mut doc.recheck) && check(doc)
}

/// Begins to hold the file of `doc` against its text, which the user asked for
/// or not.
fn begin_renewal(doc: &mut Document, is_wanted: bool) {
    let view = &doc.view;
    let path = view.path.as_ref();
    let Some(path) = path.filter(|path| doc.followed.reaches(path)) else {
        return;
    };
    let single_byte = view.properties().single_byte();
    let reader = &doc.reader;
    doc.renewal = Some(Renewal {
        comparison: reader.compare(path, &view.text, view.encoding, single_byte),
        version: view.version(),
        is_wanted,
    });
}

/// Waits until `until`, or without it to the end, for what came of holding the
/// file of `doc` against its text, and takes it. Returns whether the document
/// changed.
pub(super) fn follow_renewal(doc: &mut Document, until: Option<Instant>) -> bool {
    let mut changed = false;
    // Without an end, what a look at the file begins is waited for as well.
    while let Some(renewal) = doc.renewal.take() {
        renewal.wait(until);
        let since = renewal.comparison.since();
        let outcome = match renewal.comparison.end() {
            Ok(outcome) => outcome,
            Err(comparison) => {
                doc.renewal = Some(Renewal {
                    comparison,
                    ..renewal
                });
                break;
            }
        };
        doc.rests = doc.reader.rest(since, Instant::now());
        match outcome {
            outcome if renewal.version != doc.view.version() => {
                // Something was typed meanwhile: the bar asks. After Reload it
                // still does.
                work::free(outcome);
                changed |= !renewal.is_wanted && look(doc);
            }
            Ok(compared) => {
                doc.take(compared);
                changed = true;
            }
            Err(reason) if renewal.is_wanted => doc.unrenewed = Some(reason),
            Err(Unreadable::TooLarge(_)) => {
                changed |= doc.outside != Some(Outside::Changed);
                doc.outside = Some(Outside::Changed);
            }
            // One that another program still keeps to itself is read at the
            // next change.
            Err(Unreadable::Failed(_)) => {}
        }
    }
    changed
}

/// Notes that the file of `doc` is gone; returns whether nobody knew that. One that was
/// never written, as one named from outside before its first save, is not gone.
pub(super) fn note_gone(doc: &mut Document) -> bool {
    let is_new = doc.stamp.is_some() && doc.outside != Some(Outside::Gone);
    if is_new {
        doc.outside = Some(Outside::Gone);
    }
    is_new
}

/// Checks the file as [`check`] does, also while a write of it runs. A link can have come into
/// the way there since, and what lies behind it counts as gone until the user agrees.
pub(super) fn look(doc: &mut Document) -> bool {
    let path = doc.view.path.as_deref();
    if path.is_some_and(|path| !doc.followed.reaches(path)) {
        doc.renewal = None;
        return note_gone(doc);
    }
    look_there(doc)
}

fn look_there(doc: &mut Document) -> bool {
    let Some(path) = doc.view.path.clone() else {
        return false;
    };
    // A text that comes back from its copy looks at its file once it is there.
    if doc.copied.left_in().is_some() {
        return false;
    }
    doc.renewal = None;
    let stamp = match FileStamp::of(&path) {
        Ok(stamp) => stamp,
        Err(error) if error.kind() == ErrorKind::NotFound => return note_gone(doc),
        // A file that cannot be looked at now is checked at the next change.
        Err(_) => return false,
    };
    let came_back = doc.outside == Some(Outside::Gone);
    if came_back {
        doc.outside = None;
    }
    if let Some(known) = doc.stamp.filter(|known| known.same_content(stamp)) {
        doc.stamp = Some(stamp);
        let is_other = known.protected != stamp.protected;
        return check_lock(doc, &path, came_back, is_other);
    }
    // A link can lead elsewhere now.
    doc.look_behind();
    if !doc.is_text() {
        // There is no text that would stay until the new one is there.
        return doc.begin_reading(false).is_ok() || came_back;
    }
    if doc.view.modified {
        // Unsaved changes: the bar asks.
        doc.outside = Some(Outside::Changed);
        return true;
    }
    begin_renewal(doc, false);
    came_back
}

/// Asks the system whether it lets the editor write the file of `doc` at
/// `path`, which holds what the editor read of it: when it did not before, when
/// the file `came_back`, or when with `is_other` its mark of protection is
/// another one. Returns whether the document changed.
fn check_lock(doc: &mut Document, path: &Path, came_back: bool, is_other: bool) -> bool {
    let lock = match doc.lock {
        // Those are of the content.
        Some(Lock::Lossy | Lock::NotText) => doc.lock,
        None if !came_back && !is_other => None,
        _ => Lock::of(path),
    };
    let changed = came_back || lock != doc.lock;
    if changed {
        doc.relock(lock);
    }
    changed
}

#[cfg(test)]
mod tests;
