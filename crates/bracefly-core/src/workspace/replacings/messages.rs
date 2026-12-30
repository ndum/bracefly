//! What the questions and the boxes of replacing in files say, in English and
//! German.

use std::fmt::Write as _;

use super::{Action, Report, Texts};
use crate::folder_search::replace::Failure;
use crate::ui::{Language, Platform};
use crate::workspace::searches::one_line;

/// The most files that a box names.
pub(super) const NAMED: usize = 10;
/// The most characters of a query or a replacement that a question shows.
const SHOWN: usize = 60;

/// `english` or `german`, for a text that holds words of the user, whose
/// spelling stays as it is.
pub(in crate::workspace) fn either(language: Language, english: String, german: String) -> String {
    match language {
        Language::English => english,
        Language::German | Language::SwissGerman => german,
    }
}

/// `count` files, in English and German.
pub(in crate::workspace) fn files_in(count: usize) -> (String, String) {
    if count == 1 {
        ("1 file".to_owned(), "1 Datei".to_owned())
    } else {
        (format!("{count} files"), format!("{count} Dateien"))
    }
}

/// `count` matches, in English and German.
pub(in crate::workspace) fn matches_in(count: usize) -> (String, String) {
    let english = if count == 1 {
        "1 match".to_owned()
    } else {
        format!("{count} matches")
    };
    (english, format!("{count} Treffer"))
}

/// The question before `action` in `files` files, for Replace with the
/// number of `matches`.
pub(in crate::workspace) fn question(
    action: Action,
    texts: &Texts,
    matches: usize,
    files: usize,
    language: Language,
) -> String {
    let quoted = |text: &str| language.quoted(&one_line(text, SHOWN));
    let (query, replacement) = (quoted(&texts.query), quoted(&texts.replacement));
    let removes = texts.replacement.is_empty();
    let (files_en, files_de) = files_in(files);
    let (matches_en, matches_de) = matches_in(matches);
    let (english, german) = match (action, removes) {
        (Action::Replace, false) => (
            format!("Replace {matches_en} of {query} in {files_en} with {replacement}?"),
            format!("{matches_de} von {query} in {files_de} durch {replacement} ersetzen?"),
        ),
        (Action::Replace, true) => (
            format!("Remove {matches_en} of {query} from {files_en}?"),
            format!("{matches_de} von {query} aus {files_de} entfernen?"),
        ),
        (Action::Undo, false) => (
            format!("Undo replacing {query} with {replacement} in {files_en}?"),
            format!(
                "Das Ersetzen von {query} durch {replacement} in {files_de} rückgängig machen?"
            ),
        ),
        (Action::Undo, true) => (
            format!("Undo removing {query} from {files_en}?"),
            format!("Das Entfernen von {query} aus {files_de} rückgängig machen?"),
        ),
        (Action::Redo, false) => (
            format!("Replace {query} with {replacement} in {files_en} again?"),
            format!("{query} in {files_de} erneut durch {replacement} ersetzen?"),
        ),
        (Action::Redo, true) => (
            format!("Remove {query} from {files_en} again?"),
            format!("{query} erneut aus {files_de} entfernen?"),
        ),
    };
    either(language, english, german)
}

/// What the question before Replace All adds when the search stopped at its
/// limit and lists `matches` matches.
pub(in crate::workspace) fn limit_text(matches: usize, language: Language) -> String {
    either(
        language,
        format!(
            "Only the first {matches} matches are listed; the remaining ones are not replaced."
        ),
        format!(
            "Nur die ersten {matches} Treffer sind aufgeführt; die übrigen werden nicht ersetzt."
        ),
    )
}

/// Asks `question` before `action`; false when the user cancels.
pub(in crate::workspace) fn ask(
    question: &str,
    action: Action,
    language: Language,
    platform: &mut dyn Platform,
) -> bool {
    let (english, german) = match action {
        Action::Replace => ("Replace", "Ersetzen"),
        Action::Undo => ("Undo", "Rückgängig machen"),
        Action::Redo => ("Redo", "Wiederholen"),
    };
    platform.confirm(
        question,
        &language.pick(english, german),
        &language.pick("Cancel", "Abbrechen"),
    )
}

/// Asks whether `action`, Undo or Redo, which cannot be done because of
/// `files`, is to be done in this tab only; false when the user
/// cancels.
pub(super) fn ask_for_tab(
    action: Action,
    files: &[(String, Failure)],
    language: Language,
    platform: &mut dyn Platform,
) -> bool {
    let (question, button) = if action == Action::Redo {
        (
            language.pick(
                "Redo it in this tab only?",
                "Nur in diesem Tab wiederholen?",
            ),
            language.pick("Redo in This Tab Only", "Nur in diesem Tab wiederholen"),
        )
    } else {
        (
            language.pick(
                "Undo it in this tab only?",
                "Nur in diesem Tab rückgängig machen?",
            ),
            language.pick(
                "Undo in This Tab Only",
                "Nur in diesem Tab rückgängig machen",
            ),
        )
    };
    let refusal = refused(action, files, language);
    platform.confirm(
        &format!("{question}\n\n{refusal}"),
        &button,
        &language.pick("Cancel", "Abbrechen"),
    )
}

/// `files` with their reasons, one to a line and at most [`NAMED`].
fn named(files: &[(String, Failure)], language: Language) -> String {
    let mut text = String::new();
    for (path, failure) in files.iter().take(NAMED) {
        let _ = write!(text, "\n{path}: {}", failure.message(language));
    }
    if let Some(more) = files.len().checked_sub(NAMED).filter(|more| *more > 0) {
        let (english, german) = (
            format!("\nand {more} more"),
            format!("\nund {more} weitere"),
        );
        text.push_str(&either(language, english, german));
    }
    text
}

/// What a box says of the files that a replacing left as they were.
pub(super) fn left_out(report: &Report, language: Language) -> String {
    let (files_en, files_de) = files_in(report.left_out.len());
    let (english, german) = match report.action {
        Action::Replace => (
            format!("Nothing was replaced in {files_en}:"),
            format!("In {files_de} wurde nichts ersetzt:"),
        ),
        Action::Undo => (
            format!("The replacement could not be undone in {files_en}:"),
            format!("In {files_de} konnte das Ersetzen nicht rückgängig gemacht werden:"),
        ),
        Action::Redo => (
            format!("The replacement could not be repeated in {files_en}:"),
            format!("In {files_de} konnte das Ersetzen nicht wiederholt werden:"),
        ),
    };
    let head = either(language, english, german);
    format!("{head}\n{}", named(&report.left_out, language))
}

/// What a box says when `action`, Undo or Redo, cannot be done because of
/// `files`.
pub(super) fn refused(action: Action, files: &[(String, Failure)], language: Language) -> String {
    let (english, german) = match (action, files.len()) {
        (Action::Redo, 1) => (
            "The replacement cannot be repeated because of this file:",
            "Das Ersetzen kann wegen dieser Datei nicht wiederholt werden:",
        ),
        (Action::Redo, _) => (
            "The replacement cannot be repeated because of these files:",
            "Das Ersetzen kann wegen dieser Dateien nicht wiederholt werden:",
        ),
        (_, 1) => (
            "The replacement cannot be undone because of this file:",
            "Das Ersetzen kann wegen dieser Datei nicht rückgängig gemacht werden:",
        ),
        _ => (
            "The replacement cannot be undone because of these files:",
            "Das Ersetzen kann wegen dieser Dateien nicht rückgängig gemacht werden:",
        ),
    };
    let head = language.pick(english, german);
    format!("{head}\n{}", named(files, language))
}
