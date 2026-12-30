//! What the key bindings of macOS that delete as far as some place keep for
//! Yank: Control and K puts the text that it takes away here, and Control and Y
//! puts it in again. Several of them in a row gather what they delete. As in
//! AppKit the whole program has one of it, apart from the clipboard.

use std::borrow::Cow;

/// What was deleted last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Killed {
    /// The text that each cursor deleted, in their order and with line
    /// feeds.
    pieces: Vec<String>,
    /// Whether the user did nothing else since, so that the next deletion
    /// joins this one.
    goes_on: bool,
}

impl Killed {
    /// Keeps `pieces`, the text that each cursor deleted after its place or,
    /// `before`, in front of it.
    pub(crate) fn keep(&mut self, pieces: Vec<String>, before: bool) {
        if self.goes_on && self.pieces.len() == pieces.len() {
            for (kept, piece) in self.pieces.iter_mut().zip(pieces) {
                kept.insert_str(if before { 0 } else { kept.len() }, &piece);
            }
        } else {
            self.pieces = pieces;
        }
        self.goes_on = true;
    }

    /// The user does something else: the next deletion begins anew.
    pub(crate) const fn end(&mut self) {
        self.goes_on = false;
    }

    /// What Yank puts in at cursor `index` of `count`: what that one deleted
    /// when there are as many as then, and otherwise the text of all, one
    /// line each. Empty when nothing was deleted yet.
    pub(crate) fn piece(&self, index: usize, count: usize) -> Cow<'_, str> {
        match self.pieces.get(index) {
            Some(piece) if self.pieces.len() == count => Cow::Borrowed(piece),
            _ => Cow::Owned(self.pieces.join("\n")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Killed;

    fn pieces(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    #[test]
    fn deletions_in_a_row_join_until_something_else_happens() {
        let mut killed = Killed::default();
        assert_eq!(killed.piece(0, 1), "");
        killed.keep(pieces(&["two"]), false);
        killed.keep(pieces(&[" three"]), false);
        killed.keep(pieces(&["one "]), true);
        assert_eq!(killed.piece(0, 1), "one two three");
        killed.end();
        killed.keep(pieces(&["four"]), true);
        assert_eq!(killed.piece(0, 1), "four");
    }

    #[test]
    fn each_cursor_gets_its_own_and_another_number_of_them_gets_all() {
        let mut killed = Killed::default();
        killed.keep(pieces(&["a", "b"]), false);
        killed.keep(pieces(&["1", "2"]), false);
        assert_eq!([killed.piece(0, 2), killed.piece(1, 2)], ["a1", "b2"]);
        assert_eq!(killed.piece(0, 1), "a1\nb2");
        assert_eq!(killed.piece(2, 3), "a1\nb2");
        // Other cursors than the last time begin anew.
        killed.keep(pieces(&["c"]), false);
        assert_eq!(killed.piece(0, 1), "c");
    }
}
