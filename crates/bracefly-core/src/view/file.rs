//! The file of a view: the text as it was read, what the file holds of it since
//! the last save, and the encoding that it is written in. Reading and writing
//! happen in [`crate::file`] and [`crate::save`]; when a text is saved is the
//! workspace's.

use std::path::PathBuf;

use super::changes::Changes;
use super::{Scroll, TextView};
use crate::editorconfig::{Conventions, Properties};
use crate::encoding::{Encoding, Lacking};
use crate::file::{LineEnding, ReadError, TextFile};
use crate::history::State;
use crate::lang::Language;
use crate::save::Version;

/// How many bytes of the first line are looked at for the language, far more
/// than a system reads of a line that starts with `#!`.
const FIRST_LINE: usize = 1024;

impl TextView {
    /// A view of the file at `path`.
    ///
    /// # Errors
    ///
    /// As [`TextFile::read`].
    pub fn open(path: PathBuf) -> Result<Self, ReadError> {
        let properties = Conventions::default().of(&path);
        let file = TextFile::read_as(&path, properties.single_byte())?;
        Ok(Self::of_file(file, path, properties))
    }

    /// A view of `file`, which was read from `path`; `properties` is what the
    /// `.editorconfig` files and the settings say of it.
    pub(crate) fn of_file(file: TextFile, path: PathBuf, properties: Properties) -> Self {
        Self::of_text(file, Some(path), properties)
    }

    /// The same, also for a text without a file.
    pub(crate) fn of_text(file: TextFile, path: Option<PathBuf>, properties: Properties) -> Self {
        let mut view = Self {
            original: file.text.clone(),
            text: file.text,
            line_ending: file.line_ending,
            encoding: file.encoding,
            path,
            ..Self::default()
        };
        view.saved = view.version();
        view.take_properties(properties);
        view.detect();
        view
    }

    /// A view of a file that does not exist yet, at `path`: empty, its language
    /// from the name, and written when it is first saved.
    pub(crate) fn new_file(path: PathBuf, properties: Properties) -> Self {
        Self::of_file(TextFile::default(), path, properties)
    }

    /// The view of an empty text without a file; `properties` is what the
    /// settings say of it.
    pub(crate) fn without_file(properties: Properties) -> Self {
        let mut view = Self::default();
        view.set_properties(properties);
        view
    }

    /// Gives the text the file `path`; its language follows the new name unless
    /// the user chose one, and so does its indentation.
    pub(crate) fn set_path(&mut self, path: PathBuf, properties: Properties) {
        self.path = Some(path);
        self.take_properties(properties);
        self.detect();
    }

    /// Takes what the `.editorconfig` files and the settings say of the file
    /// now. What the files ask of new ones counts for one in which nothing says
    /// otherwise: the encoding while it is empty, and the ending of new lines
    /// while it has a single line. One that has something else than they asked
    /// before was given it by the user or by its bytes, and keeps it. None of
    /// this is a change to save.
    pub(super) fn take_properties(&mut self, properties: Properties) {
        let wrapped = self.wraps();
        let before = std::mem::replace(&mut self.properties, properties);
        if self.wraps() != wrapped {
            self.forget_goals();
        }
        self.highlight.set_limits(properties.settings.limits);
        let texts = [&self.original, &self.text];
        let is_empty = texts.iter().all(|text| text.is_empty());
        if is_empty && self.encoding == before.encoding.unwrap_or_default() {
            self.encoding = properties.encoding.unwrap_or_default();
            if !self.modified {
                self.saved.encoding = self.encoding;
            }
        }
        let has_one_line = texts.iter().all(|text| text.len_lines() == 1);
        if has_one_line && self.line_ending == before.line_ending() {
            self.line_ending = properties.line_ending();
        }
    }

    /// Finds out the language and the indentation of the text.
    fn detect(&mut self) {
        self.detect_language();
        self.detect_indentation();
    }

    /// Chooses the language of the file from its path and first line, unless
    /// the user chose one.
    fn detect_language(&mut self) {
        if self.language_chosen {
            return;
        }
        let Some(path) = &self.path else {
            return;
        };
        // The line can be as long as the file.
        let line = self.text.line_range(0).end.min(FIRST_LINE);
        let end = self.text.floor_char_boundary(line);
        let first: String = self.text.chunks(0..end).collect();
        self.set_language(Language::detect(path, first.trim_end()));
    }

    /// The languages of the user changed: a text gets what its file or the
    /// user's choice means now, and is coloured anew.
    pub(crate) fn follow_languages(&mut self) {
        if self.language_chosen {
            let id = self.language().id();
            self.set_language(Language::from_id(id).unwrap_or_default());
        }
        self.detect();
        // Code in one of them can stand in a text in another one.
        self.highlight.forget();
    }

    /// The name of the file; `None` for a text without one.
    pub(crate) fn file_name(&self) -> Option<String> {
        let name = self.path.as_deref()?.file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// A snapshot of the text as its file is to hold it, for a write in the
    /// background; cloning the rope shares its chunks.
    pub(crate) fn text_file(&self) -> TextFile {
        TextFile {
            text: self.text.clone(),
            encoding: self.encoding,
            line_ending: self.line_ending,
            lossy: false,
        }
    }

    /// The state of the history, which tells texts apart.
    pub(crate) fn history_state(&self) -> State {
        self.history.state()
    }

    /// What the file would hold if the text were saved now.
    pub(crate) fn version(&self) -> Version {
        Version {
            state: self.history.state(),
            encoding: self.encoding,
        }
    }

    /// Notes that `version` of the text is in the file; the marker of unsaved
    /// changes follows. It leaves the open step of undo open, so that
    /// automatic saving does not cut words.
    pub(crate) fn mark_saved(&mut self, version: Version) {
        self.saved = version;
        self.update_modified();
    }

    /// Begins anew with the text as it is, like a view of a file opened just
    /// now: no step of undo leads to what it was before, and the places
    /// noted there are those of another text, as if the file had closed.
    pub(crate) fn begin_anew(&mut self) {
        self.history.forget();
        self.turns.clear();
        self.changes = Changes::default();
        self.original = self.text.clone();
        self.set_carets(&[]);
        self.scroll = Scroll::default();
        self.detect();
        self.mark_saved(self.version());
    }

    /// Has the text of the view, which has just begun, count as one that is not
    /// saved, to be written in `encoding` with `line_ending`: it comes from
    /// before the editor ended without a goodbye, and no step of undo leads to
    /// what its file holds.
    pub(crate) fn begin_unsaved(&mut self, encoding: Encoding, line_ending: LineEnding) {
        (self.encoding, self.line_ending) = (encoding, line_ending);
        self.history.forget();
        self.update_modified();
    }

    /// The text or its encoding changed: the marker of unsaved changes
    /// follows.
    pub(super) fn update_modified(&mut self) {
        self.modified = self.version() != self.saved;
    }

    /// The view as it is once the file `path` holds its text, of which the
    /// `.editorconfig` files say `properties`. A text that had no file takes
    /// the encoding, if that holds it, and the line ending that they ask for,
    /// unless the user gave it others, and the text is tidied as at every save;
    /// `elsewhere` tells where the cursors of other tabs stand in it. What is
    /// typed afterwards is a step of undo of its own, so that Undo comes back
    /// to what was saved.
    pub(crate) fn as_file(
        &self,
        path: PathBuf,
        properties: Properties,
        elsewhere: impl FnOnce(&Self) -> Vec<usize>,
    ) -> Self {
        let mut view = self.clone();
        let is_new = view.path.is_none();
        view.set_path(path, properties);
        if is_new {
            // Where the files ask for what is usual anyway, the user can have
            // chosen the other one.
            let ending = properties.line_ending();
            if ending != self.properties.line_ending() {
                view.turn_endings(ending);
            }
            if let Some(encoding) = properties.encoding
                && view.encoding == Encoding::default()
            {
                // Without the characters the text stays in UTF-8.
                let _ = view.choose_encoding(encoding);
            }
        }
        view.tidy(elsewhere(&view));
        view.history.seal();
        view.mark_saved(view.version());
        view
    }

    /// Has the text written in `encoding` from the next save on, which makes
    /// the encoding a change that is not saved while there is a file.
    ///
    /// # Errors
    ///
    /// The first character of the text that the encoding cannot hold;
    /// nothing has changed then.
    pub(crate) fn choose_encoding(&mut self, encoding: Encoding) -> Result<(), Lacking> {
        encoding.holds(self.text.chunks(0..self.text.len_bytes()))?;
        self.set_encoding(encoding);
        Ok(())
    }

    /// Gives the text `encoding`, which holds all of it.
    pub(crate) fn set_encoding(&mut self, encoding: Encoding) {
        self.encoding = encoding;
        if self.path.is_none() {
            self.saved.encoding = encoding;
        }
        self.update_modified();
    }
}

#[cfg(test)]
mod tests {
    use crate::editorconfig::Properties;
    use crate::encoding::Encoding;
    use crate::file::{LineEnding, TextFile};
    use crate::rope::Rope;
    use crate::ui::{Command, Key};
    use crate::view::TextView;
    use crate::view::tests::{command, press, typed};
    use std::path::PathBuf;

    /// The view of a file with `bytes`, whose name says nothing about its
    /// language.
    fn view(bytes: &[u8]) -> TextView {
        let file = TextFile::decode(bytes).expect("text");
        TextView::of_file(file, PathBuf::from("a"), Properties::default())
    }

    #[test]
    fn a_file_is_shown_as_it_was_read_and_counts_as_saved() {
        let view = view(b"\xFF\xFEa\x00\r\x00\n\x00");
        assert_eq!(view.text.to_string(), "a\r\n");
        assert_eq!(
            (view.encoding, view.line_ending),
            (Encoding::Utf16Le, LineEnding::CrLf)
        );
        assert!(!view.modified);
        assert_eq!(view.version(), view.saved);
        assert_eq!(
            view.text_file().encode().expect("Unicode"),
            b"\xFF\xFEa\x00\r\x00\n\x00"
        );
    }

    #[test]
    fn a_chosen_encoding_is_a_change_that_is_not_saved() {
        let mut view = view(b"Gr\xF6sse");
        assert_eq!(view.encoding, Encoding::Windows1252);
        view.choose_encoding(Encoding::Utf8).expect("all of it");
        assert!(view.modified);
        // The one that the file has is none.
        view.choose_encoding(Encoding::Windows1252)
            .expect("as before");
        assert!(!view.modified);
        view.choose_encoding(Encoding::Utf16Be).expect("all of it");
        view.mark_saved(view.version());
        assert!(!view.modified);
        // One that a save of the older version tells about late.
        let old = view.version();
        view.choose_encoding(Encoding::Utf8WithBom).expect("all");
        view.mark_saved(old);
        assert!(view.modified);
    }

    #[test]
    fn an_encoding_that_lacks_a_character_is_not_taken() {
        let mut view = view("one\ntwo €\n漢".as_bytes());
        let lacking = view
            .choose_encoding(Encoding::Iso8859_1)
            .expect_err("no euro");
        assert_eq!((lacking.character, lacking.line), ('€', 2));
        assert_eq!(view.encoding, Encoding::Utf8);
        let lacking = view
            .choose_encoding(Encoding::Windows1252)
            .expect_err("no such character");
        assert_eq!((lacking.character, lacking.line), ('漢', 3));
        assert!(!view.modified);
    }

    #[test]
    fn a_first_line_as_long_as_the_file_names_its_language() {
        // The limit falls into a character of two bytes.
        let text = format!("#!/bin/sh -{}", "ä".repeat(super::FIRST_LINE));
        let view = view(text.as_bytes());
        assert_eq!(view.language(), crate::lang::Language::Shell);
        assert_eq!(view.text.to_string(), text);
    }

    #[test]
    fn a_view_that_begins_anew_forgets_what_the_text_was() {
        let mut view = view(b"one\n");
        let old = view.version();
        let lines = "#!/bin/sh\r\n".repeat(40);
        view.reload(TextFile::decode(lines.as_bytes()).expect("text"));
        assert!(view.can_undo() && view.line_ending == LineEnding::CrLf);
        view.cursor = 330;
        view.scroll.follow(&view.text, 220);
        let spot = view.spot();
        view.begin_anew();
        assert!(!view.can_undo() && !view.modified);
        assert_ne!(view.version(), old);
        // It starts at the top, and a place of before keeps its line.
        assert_eq!((view.cursor, view.first_line()), (0, 0));
        let (mut noted, line) = (spot, spot.line());
        view.follow(&mut noted);
        assert_eq!(noted.line(), line);
        assert_ne!(noted.version(), spot.version());
        assert_eq!(view.text.to_string(), lines);
        assert_eq!(view.language(), crate::lang::Language::Shell);
        // What is told late of the old text is not of this one.
        view.mark_saved(old);
        assert!(view.modified);
    }

    #[test]
    fn a_text_without_a_file_takes_an_encoding_for_its_first_save() {
        let mut view = TextView::new(Rope::new());
        view.choose_encoding(Encoding::Utf16Le).expect("nothing");
        assert!(!view.modified, "there is nothing to save");
        let path = PathBuf::from("new.rs");
        let view = view.as_file(path, Properties::default(), |_| Vec::new());
        assert!(!view.modified);
        assert_eq!(view.language(), crate::lang::Language::Rust);
        assert_eq!(
            view.text_file().encode().expect("Unicode"),
            b"\xFF\xFE",
            "the mark alone"
        );
    }

    /// What the view has as encoding and as line ending.
    fn format_of(view: &TextView) -> (Encoding, LineEnding) {
        (view.encoding, view.line_ending)
    }

    const UTF_16: &str = "charset = utf-16le\nend_of_line = crlf";
    const LATIN: &str = "charset = latin1\nend_of_line = lf";

    #[test]
    fn a_new_file_has_the_format_that_its_conventions_ask_for() {
        use Encoding::{Iso8859_1, Utf8, Utf8WithBom, Utf16Le, Windows1252};
        use LineEnding::{CrLf, Lf};
        for (bytes, pairs, wanted) in [
            (&b""[..], UTF_16, (Utf16Le, CrLf)),
            (b"", LATIN, (Iso8859_1, Lf)),
            (b"", "", (Utf8, Lf)),
            // A single line says nothing about how the next one ends.
            (b"one", UTF_16, (Utf8, CrLf)),
            // Everything else says what it is.
            (b"\xEF\xBB\xBF", UTF_16, (Utf8WithBom, CrLf)),
            (b"one\n", UTF_16, (Utf8, Lf)),
            (b"one\r\ntwo", LATIN, (Utf8, CrLf)),
            (b"Gr\xF6sse", "charset = utf-8", (Windows1252, Lf)),
        ] {
            let file = TextFile::decode(bytes).expect("text");
            let text = file.text.to_string();
            let properties = Properties::of_pairs(pairs);
            let view = TextView::of_file(file, PathBuf::from("a"), properties);
            assert_eq!(format_of(&view), wanted, "{bytes:?} with {pairs}");
            assert_eq!(view.text.to_string(), text);
            assert!(!view.modified && !view.can_undo());
        }
        let view = TextView::new_file(PathBuf::from("a"), Properties::of_pairs(UTF_16));
        assert_eq!(format_of(&view), (Utf16Le, CrLf));
        assert!(!view.modified);
    }

    #[test]
    fn a_file_that_was_emptied_is_no_new_one() {
        let empty = |view: &mut TextView| {
            command(view, Command::SelectAll);
            press(view, Key::Delete);
            assert!(view.text.is_empty());
            view.set_properties(Properties::of_pairs(UTF_16));
        };
        // It has the encoding that it was read with, and the ending of its
        // lines when it had several.
        for (bytes, ending) in [
            (&b"one"[..], LineEnding::CrLf),
            (b"one\ntwo", LineEnding::Lf),
        ] {
            let mut view = view(bytes);
            empty(&mut view);
            assert_eq!(format_of(&view), (Encoding::Utf8, ending));
        }
        // One that was new when it was opened takes them still. Undo leads to
        // the text that was saved, but not to its encoding.
        let mut view = view(b"");
        typed(&mut view, "one");
        view.mark_saved(view.version());
        empty(&mut view);
        assert_eq!(format_of(&view), (Encoding::Utf16Le, LineEnding::CrLf));
        command(&mut view, Command::Undo);
        assert_eq!(view.text.to_string(), "one");
        assert!(view.modified);
    }

    #[test]
    fn a_new_file_follows_its_conventions_until_something_else_is_in_it() {
        use Encoding::{Iso8859_1, Utf8, Utf16Be, Utf16Le};
        use LineEnding::{CrLf, Lf};
        let mut view = view(b"");
        for (pairs, wanted) in [
            (UTF_16, (Utf16Le, CrLf)),
            (LATIN, (Iso8859_1, Lf)),
            (UTF_16, (Utf16Le, CrLf)),
            ("", (Utf8, Lf)),
            (UTF_16, (Utf16Le, CrLf)),
        ] {
            view.set_properties(Properties::of_pairs(pairs));
            assert_eq!(format_of(&view), wanted, "{pairs}");
            assert!(!view.modified);
            // Nor is it a change to save after typing that was undone.
            let mut undone = view.clone();
            typed(&mut undone, "x");
            command(&mut undone, Command::Undo);
            assert!(!undone.modified, "{pairs}");
        }
        // Another program that leaves it empty changes nothing of that, nor
        // does one that writes a single line but for its encoding.
        view.reload(TextFile::decode(b"").expect("text"));
        assert_eq!(format_of(&view), (Utf16Le, CrLf));
        let mut read = view.clone();
        read.reload(TextFile::decode(b"one").expect("text"));
        assert_eq!(format_of(&read), (Utf8, CrLf));
        read.reload(TextFile::decode(b"one\ntwo").expect("text"));
        assert_eq!(format_of(&read), (Utf8, Lf));
        assert!(!read.modified);
        // Text that is typed is no empty file any more, and what the user
        // chose stays.
        let mut typed = view.clone();
        self::typed(&mut typed, "one");
        typed.set_properties(Properties::of_pairs(LATIN));
        assert_eq!(format_of(&typed), (Utf16Le, Lf));
        assert!(typed.modified);
        view.turn_endings(Lf);
        view.choose_encoding(Utf16Be).expect("nothing");
        assert!(view.modified);
        for pairs in [&format!("{UTF_16}\nindent_size = 3"), LATIN] {
            view.set_properties(Properties::of_pairs(pairs));
            assert_eq!(format_of(&view), (Utf16Be, Lf), "{pairs}");
        }
        assert!(view.modified);
    }

    #[test]
    fn the_first_file_of_a_text_brings_its_format() {
        use Encoding::{Iso8859_1, Utf8, Utf16Be, Utf16Le};
        use LineEnding::{CrLf, Lf};
        let as_file = |view: &TextView, pairs: &str| {
            let properties = Properties::of_pairs(pairs);
            view.as_file(PathBuf::from("b.rs"), properties, |_| Vec::new())
        };
        let text = TextView::new(Rope::from("one\ntwo"));
        let mut saved = as_file(&text, UTF_16);
        assert_eq!(format_of(&saved), (Utf16Le, CrLf));
        assert_eq!(saved.text.to_string(), "one\r\ntwo");
        assert!(!saved.modified);
        // The line endings are a step of undo, and the text that it was made
        // from is what it was.
        assert!(saved.undo_redo(true, &crate::testing::viewport(160)));
        assert_eq!(saved.text.to_string(), "one\ntwo");
        assert_eq!(format_of(&saved), (Utf16Le, Lf));
        assert_eq!(text.text.to_string(), "one\ntwo");
        assert_eq!((format_of(&text), &text.path), ((Utf8, Lf), &None));
        // A character that the encoding lacks keeps the text in UTF-8.
        let euro = TextView::new(Rope::from("one \u{20AC}\n"));
        assert_eq!(format_of(&as_file(&euro, LATIN)), (Utf8, Lf));
        let line = TextView::new(Rope::from("one"));
        assert_eq!(format_of(&as_file(&line, UTF_16)), (Utf16Le, CrLf));
        // What the user chose stays.
        let mut chosen = text.clone();
        chosen.turn_endings(CrLf);
        chosen.choose_encoding(Utf16Be).expect("all of it");
        let saved = as_file(&chosen, LATIN);
        assert_eq!(format_of(&saved), (Utf16Be, CrLf));
        assert_eq!(saved.text.to_string(), "one\r\ntwo");
        // So does what a file has that gets another name; one without a line
        // break or without a character has nothing.
        for (bytes, wanted) in [
            (&b"one\ntwo"[..], (Utf8, Lf)),
            (b"one", (Utf8, CrLf)),
            (b"", (Utf16Le, CrLf)),
        ] {
            let saved = as_file(&view(bytes), UTF_16);
            assert_eq!(format_of(&saved), wanted, "{bytes:?}");
            assert!(!saved.modified);
        }
        assert_eq!(format_of(&as_file(&view(b""), LATIN)), (Iso8859_1, Lf));
    }

    #[test]
    fn a_text_is_tidied_for_the_file_that_it_gets() {
        let pairs = "trim_trailing_whitespace = true\ninsert_final_newline = true";
        let properties = Properties::of_pairs(pairs);
        let mut text = view(b"one  \ntwo");
        crate::view::tests::typed(&mut text, "a  ");
        text.set_carets(&[]);
        text.cursor = 9;
        let version = text.text_version();
        // The first line changed.
        let saved = text.as_file(PathBuf::from("b"), properties, |_| Vec::new());
        assert_eq!(saved.text.to_string(), "a  one\ntwo\n");
        let elsewhere = |view: &TextView| {
            assert_eq!(view.text_version(), version);
            vec![1]
        };
        let saved = text.as_file(PathBuf::from("b"), properties, elsewhere);
        assert_eq!(saved.text.to_string(), "a  one  \ntwo\n");
        assert!(!saved.modified && text.modified);
        assert_eq!(text.text.to_string(), "a  one  \ntwo");
        // What is typed next is a step of its own.
        let mut saved = saved;
        crate::view::tests::typed(&mut saved, "b");
        assert!(saved.undo_redo(true, &crate::testing::viewport(160)));
        assert!(!saved.modified);
    }
}
