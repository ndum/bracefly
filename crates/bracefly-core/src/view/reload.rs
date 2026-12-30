//! Taking the text of a file that another program changed. Only the lines from
//! the first to the last difference of the two texts are replaced, as one step
//! of undo, so that Undo brings back the text from before; VS Code reloads a
//! file the same way, by the edits between the two texts. The cursors and the
//! top of the window go with their lines. The text counts as saved afterwards.
//!
//! What takes its time with a large file is done before, in [`Renewed`], which
//! a thread makes; the view then takes it at once.

use std::cmp::Ordering;
use std::convert::Infallible;
use std::ops::Range;

use super::TextView;
use super::changes::{Role, kept_lines};
use crate::comparing::{Difference, difference};
use crate::encoding::Encoding;
use crate::file::TextFile;
use crate::history::{Caret, Change, EditKind, Piece};
use crate::rope::Rope;
use crate::work;

/// A file that another program changed, held against the text of its view.
#[derive(Debug, Default)]
pub(crate) struct Renewed {
    /// The encoding of the file now.
    encoding: Encoding,
    /// What gave way in the text; `None` when the file has the same one.
    exchange: Option<Exchange>,
}

/// Lines of a text that gave way to others.
#[derive(Debug)]
pub(super) struct Exchange {
    /// The text after it, which shares with the one before what stayed.
    text: Rope,
    /// Where the lines start in both.
    at: usize,
    removed: String,
    inserted: String,
    /// What the new lines kept of the old ones.
    kept: Box<[Piece]>,
}

impl Exchange {
    /// `inserted` in the place of the lines `gone` of the text `old`; `keep`
    /// tells what it kept of the text before.
    pub(super) fn new(
        old: &Rope,
        gone: Range<usize>,
        inserted: String,
        keep: impl FnOnce(&str, &str) -> Box<[Piece]>,
    ) -> Self {
        let removed = old.slice_to_string(gone.clone());
        let mut text = old.clone();
        text.replace(gone.clone(), &inserted);
        Self {
            text,
            at: gone.start,
            kept: keep(&removed, &inserted),
            removed,
            inserted,
        }
    }
}

impl Renewed {
    /// A file in `encoding` that still has the text of the view.
    pub(crate) const fn same(encoding: Encoding) -> Self {
        Self {
            encoding,
            exchange: None,
        }
    }

    /// A file in `encoding` that has `inserted` in the place of the lines
    /// `gone` of the text `old`.
    pub(crate) fn with(
        old: &Rope,
        gone: Range<usize>,
        inserted: String,
        encoding: Encoding,
    ) -> Self {
        let keep = |removed: &str, inserted: &str| {
            kept_lines(removed, inserted, removed.len() + inserted.len())
        };
        Self {
            encoding,
            exchange: Some(Exchange::new(old, gone, inserted, keep)),
        }
    }

    /// `file`, which was in the encoding `known` when its text was `old`; how
    /// the two texts differ is in `difference`.
    pub(crate) fn of(
        file: TextFile,
        difference: Option<Difference>,
        old: &Rope,
        known: Encoding,
    ) -> Self {
        let TextFile { text, encoding, .. } = file;
        let encoding = encoding.unless_still(known, text.chunks(0..text.len_bytes()));
        let Some(Difference { gone, came }) = difference else {
            return Self::same(encoding);
        };
        let inserted = text.slice_to_string(came);
        // It goes before the text of the view is made anew.
        drop(text);
        Self::with(old, gone, inserted, encoding)
    }
}

impl TextView {
    /// Takes the text of `file` at once, as [`Self::renew`] does.
    pub(crate) fn reload(&mut self, file: TextFile) {
        let go_on = |_| Ok::<_, Infallible>(());
        let Ok(difference) = difference(&self.text, &mut &file.text, go_on);
        self.renew(Renewed::of(file, difference, &self.text, self.encoding));
    }

    /// Takes `renewed`, the file as another program wrote it, which was held
    /// against the text as it is; see the module's description.
    pub(crate) fn renew(&mut self, renewed: Renewed) {
        let moment = self.moment();
        self.encoding = renewed.encoding;
        if let Some(exchange) = renewed.exchange {
            self.exchange(exchange, true);
        }
        // A single line says nothing about how the next one ends.
        if self.text.len_lines() > 1 {
            self.line_ending = self.endings().most();
        }
        self.detect_indentation();
        self.note_turn(moment);
        self.mark_saved(self.version());
    }

    /// What the cursor of `caret` and the other end of its selection are to the
    /// text around them. A file that `is_read` moved them by lines. In a text that
    /// was formatted a selection keeps its words, and a cursor stays behind the
    /// one that it touches, as after typing it.
    fn roles_of(&self, caret: &Caret, is_read: bool) -> (Role, Role) {
        if is_read {
            return (Role::Cursor, Role::Cursor);
        }
        match caret.anchor.map(|anchor| caret.cursor.cmp(&anchor)) {
            Some(Ordering::Greater) => (Role::End, Role::Start),
            Some(Ordering::Less) => (Role::Start, Role::End),
            Some(Ordering::Equal) | None => {
                let before = self.char_before(caret.cursor);
                let is_behind = before.is_some_and(|before| !before.is_whitespace());
                let role = if is_behind { Role::End } else { Role::Cursor };
                (role, role)
            }
        }
    }

    /// Takes the text of `exchange` as a step of undo of its own; with
    /// `is_read` it is the one that the file has.
    pub(super) fn exchange(&mut self, exchange: Exchange, is_read: bool) {
        let Exchange {
            text,
            at,
            removed,
            inserted,
            kept,
        } = exchange;
        let since = self.text_version();
        let top = self.top_byte();
        let roles: Vec<(Role, Role)> = {
            let carets = self.carets();
            carets
                .iter()
                .map(|caret| self.roles_of(caret, is_read))
                .collect()
        };
        let before = self.begin_edit();
        let old_lines = self.text.len_lines();
        let original = is_read.then(|| std::mem::replace(&mut self.original, text.clone()));
        let old = std::mem::replace(&mut self.text, text);
        // What the new text does not share of them is freed.
        work::free_when_large((old, original), removed.len());
        self.changes
            .push_keeping(at, removed.len(), inserted.len(), kept.clone());
        self.highlight
            .edited(&self.text, at, inserted.len(), old_lines);
        if let Some(pending) = &mut self.pending {
            // Lines are looked for again when the step is taken back.
            let kept = if is_read { Box::default() } else { kept };
            let change = Change {
                at,
                removed,
                inserted,
                kept,
            };
            pending.push(EditKind::Other, change);
        }
        let place = |at: usize| self.moved(at, since).unwrap_or(at);
        let carets = self.carets();
        let carets: Vec<Caret> = { carets.iter().zip(roles) }
            .map(|(caret, (cursor, anchor))| {
                let place = |at: usize, role| self.moved_as(at, since, role).unwrap_or(at);
                Caret {
                    cursor: place(caret.cursor, cursor),
                    anchor: caret.anchor.map(|at| place(at, anchor)),
                }
            })
            .collect();
        let closers = self.auto_closers.places();
        let closers = closers.filter_map(|at| self.moved(at, since)).collect();
        // A window at the top of the text stays there.
        if top > 0 {
            let top = place(top);
            self.scroll.follow(&self.text, top);
        }
        self.set_carets(&carets);
        // Cursors meet where the text between them is gone.
        self.merge_cursors();
        // Typing goes over the brackets that came with others also now, and
        // the next cursors are cloned from where these are.
        self.auto_closers = closers;
        self.cloning = None;
        self.end_edit(before);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::editorconfig::Properties;
    use crate::encoding::Encoding;
    use crate::file::TextFile;
    use crate::frame::Color;
    use crate::rope::Rope;
    use crate::testing::{TestPlatform, glyphs_of, viewport};
    use crate::theme::{DARK, TokenKind};
    use crate::ui::{App, Command, Event};
    use crate::view::TextView;

    fn file(text: &str) -> TextFile {
        TextFile::decode(text.as_bytes()).expect("text")
    }

    /// A view with the text of a Rust file.
    fn rust(text: &str) -> TextView {
        let mut view = TextView::new(Rope::from(text));
        view.set_path(PathBuf::from("a.rs"), Properties::default());
        view
    }

    fn send(view: &mut TextView, event: &Event) {
        view.handle(event, &viewport(160), &mut TestPlatform::default());
    }

    fn typed(view: &mut TextView, text: &str) {
        send(view, &Event::Text(text.to_owned()));
    }

    #[test]
    fn a_reload_keeps_the_cursors_and_can_be_undone() {
        let mut view = TextView::new(Rope::from("one\ntwo\nthree\n"));
        // The cursor at "three", a change above it.
        view.cursor = 8;
        view.reload(file("one\nTWO and more\nthree\n"));
        assert_eq!(view.text.to_string(), "one\nTWO and more\nthree\n");
        assert_eq!(view.cursor, 17);
        assert!(!view.modified);
        // Undo brings back the text from before, which differs from the
        // file.
        let viewport = crate::testing::viewport(160);
        assert!(view.undo_redo(true, &viewport));
        assert_eq!(view.text.to_string(), "one\ntwo\nthree\n");
        assert!(view.modified);
        // In a line that changed around it a cursor goes to the last of what
        // is still there, and beside the change it stays with the text.
        for (from, to) in [(2, 2), (6, 2), (7, 3), (8, 4)] {
            let mut view = TextView::new(Rope::from("abcdefgh"));
            view.cursor = from;
            view.reload(file("abXh"));
            assert_eq!(view.cursor, to, "from {from}");
        }
        // The same text changes nothing and leaves no step, also when the
        // file has another encoding now.
        let mut view = TextView::new(Rope::from("same"));
        view.modified = true;
        view.reload(file("same"));
        assert!(!view.modified);
        view.reload(file("\u{FEFF}same"));
        assert_eq!(view.encoding, Encoding::Utf8WithBom);
        assert!(!view.modified);
        assert!(!view.undo_redo(true, &viewport));
    }

    #[test]
    fn typing_before_and_after_a_reload_is_undone_by_itself() {
        let mut view = TextView::new(Rope::from("one\n"));
        typed(&mut view, "a");
        view.reload(file("aone\ntwo\n"));
        typed(&mut view, "b");
        let mut texts = Vec::new();
        while view.undo_redo(true, &viewport(160)) {
            texts.push(view.text.to_string());
        }
        assert_eq!(texts, ["aone\ntwo\n", "aone\n", "one\n"]);
    }

    #[test]
    fn what_one_does_goes_on_in_the_new_text() {
        // Typing goes over the bracket that came with the first one.
        let mut view = rust("one\nf\n");
        view.cursor = 5;
        typed(&mut view, "(");
        view.reload(file("new\none\nf()\n"));
        typed(&mut view, ")");
        assert_eq!(view.text.to_string(), "new\none\nf()\n");
        // Cursors are cloned from where they are now, not taken back.
        let mut view = rust("1\n2\n3\n4\n");
        view.cursor = 2;
        send(&mut view, &Event::Command(Command::AddCursorBelow));
        assert_eq!(view.carets().len(), 2);
        view.reload(file("1\n2\n3\nfour\n"));
        send(&mut view, &Event::Command(Command::AddCursorAbove));
        assert_eq!(view.carets().len(), 3);
    }

    #[test]
    fn the_colours_are_those_of_the_new_text() {
        let mut view = rust("let a;\nlet b;\n");
        let colours = |view: &mut TextView| -> Vec<Color> {
            let glyphs = glyphs_of(&view.frame(&viewport(160)));
            let letters = glyphs.iter().filter(|glyph| glyph.character == 'l');
            letters.map(|glyph| glyph.color).collect()
        };
        assert_eq!(colours(&mut view), [DARK.token(TokenKind::Keyword); 2]);
        view.reload(file("/*\nlet a;\nlet b;\n*/\n"));
        assert_eq!(colours(&mut view), [DARK.token(TokenKind::Comment); 2]);
    }

    #[test]
    fn a_file_without_other_characters_than_ascii_stays_in_its_encoding() {
        let mut view = TextView::new(Rope::from("a"));
        for (encoding, bytes, after) in [
            (Encoding::Windows1252, &b"b"[..], Encoding::Windows1252),
            (Encoding::Iso8859_1, b"c", Encoding::Iso8859_1),
            // The bytes show what the file is in now.
            (Encoding::Iso8859_1, b"\xC3\xA4", Encoding::Utf8),
            (
                Encoding::Windows1252,
                b"\xEF\xBB\xBFe",
                Encoding::Utf8WithBom,
            ),
            (Encoding::Windows1252, b"\xFF\xFEf\x00", Encoding::Utf16Le),
            (Encoding::Utf16Le, b"d", Encoding::Utf8),
            // No bytes at all say nothing.
            (Encoding::Utf16Le, b"", Encoding::Utf16Le),
            (Encoding::Utf8WithBom, b"", Encoding::Utf8WithBom),
            (Encoding::Iso8859_1, b"", Encoding::Iso8859_1),
            (Encoding::Utf16Le, b"\xEF\xBB\xBF", Encoding::Utf8WithBom),
            (Encoding::Utf8, b"\xE4", Encoding::Windows1252),
        ] {
            view.encoding = encoding;
            view.reload(TextFile::decode(bytes).expect("text"));
            assert_eq!(view.encoding, after, "{encoding:?} {bytes:?}");
            assert!(!view.modified);
        }
    }

    #[test]
    fn cursors_that_meet_in_the_new_text_type_once() {
        let mut view = TextView::new(Rope::from("one\ntwo\nthree\nfour\n"));
        view.cursor = 5;
        view.add_cursor(9, None);
        view.reload(file("one\nfour\n"));
        let viewport = crate::testing::viewport(160);
        view.handle(
            &Event::Text("x".to_owned()),
            &viewport,
            &mut TestPlatform::default(),
        );
        assert_eq!(view.text.to_string(), "one\nxfour\n");
        // Before the reload there were two.
        assert!(view.undo_redo(true, &viewport));
        assert!(view.undo_redo(true, &viewport));
        assert_eq!(view.carets().len(), 2);
    }
}
