//! What the editor keeps of a file whose last tab closed, as long as it runs:
//! the steps of undo with the replacings in the folder among them, and what the
//! user chose for the file by hand. The next tab with the file has them again,
//! in whichever window it opens. Where another program changed the file
//! meanwhile, the steps go: they lead away from a text that nobody has any
//! more.

use std::borrow::Cow;
use std::path::{MAIN_SEPARATOR, Path};
use std::rc::Rc;

use super::document::{Document, Shared};
use super::editor::Editor;
use crate::file::file_key;
use crate::history::State;
use crate::view::{Choices, Past};

/// What is kept of a file.
#[derive(Debug, Default)]
pub(super) struct Kept {
    /// The steps of undo and redo, with the states that replacings in the
    /// folder left among them.
    past: Option<(Past, Vec<(u64, State)>)>,
    choices: Choices,
}

impl Editor {
    /// The tab that `document` was taken from has closed: what outlives the
    /// text is kept, and the text goes, unless another tab shows it.
    pub(super) fn keep(&mut self, document: &Shared) {
        if Rc::strong_count(document) == 1 {
            let mut document = document.borrow_mut();
            self.keep_of(&mut document);
            document.view.free();
        }
    }

    /// Keeps what outlives the text of `document`.
    fn keep_of(&mut self, document: &mut Document) {
        let Some(key) = document.key().map(Cow::into_owned) else {
            return;
        };
        let choices = document.view.choices();
        if document.unread.is_some() {
            // Its text never came, and what is kept of the file already waits
            // for it still. Choices it can have from the session only.
            if choices != Choices::default() {
                self.kept.entry(key).or_default().choices = choices;
            }
            return;
        }
        let replaced = std::mem::take(&mut document.replaced);
        let kept = Kept {
            past: document.view.take_past().map(|past| (past, replaced)),
            choices,
        };
        if kept.past.is_some() || kept.choices != Choices::default() {
            self.kept.insert(key, kept);
        }
    }

    /// Whether steps of undo are kept of the file at `path`, for which the
    /// digest of its text is wanted.
    pub(super) fn keeps_steps(&self, path: &Path) -> bool {
        if self.kept.is_empty() {
            return false;
        }
        let kept = file_key(path).and_then(|key| self.kept.get(&key));
        kept.is_some_and(|kept| kept.past.is_some())
    }

    /// Gives `document`, whose text is there since a moment, what is kept of
    /// its file; `digest` is that of the text, when it is known already.
    pub(super) fn give_back(&mut self, document: &mut Document, digest: Option<u64>) {
        if self.kept.is_empty() {
            return;
        }
        let kept = document.key().and_then(|key| self.kept.remove(&*key));
        let Some(kept) = kept else {
            return;
        };
        document.view.choose(kept.choices);
        if let Some((past, replaced)) = kept.past
            && document.view.resume(past, digest)
        {
            document.replaced = replaced;
        }
    }

    /// The entry at `from` lies at `to` now, and so do the files in it. What
    /// lay there before is another entry.
    pub(super) fn keep_moved(&mut self, from: &Path, to: &Path) {
        if self.kept.is_empty() {
            return;
        }
        let (Some(from), Some(to)) = (file_key(from), file_key(to)) else {
            return;
        };
        if from == to {
            return;
        }
        let rest_of = |key: &str, folder: &str| -> Option<String> {
            let rest = key.strip_prefix(folder)?;
            (rest.is_empty() || rest.starts_with(MAIN_SEPARATOR)).then(|| rest.to_owned())
        };
        self.kept.retain(|key, _| rest_of(key, &to).is_none());
        let moved = |(key, kept): (String, Kept)| match rest_of(&key, &from) {
            Some(rest) => (format!("{to}{rest}"), kept),
            None => (key, kept),
        };
        self.kept = std::mem::take(&mut self.kept)
            .into_iter()
            .map(moved)
            .collect();
    }
}

#[cfg(test)]
mod tests;
