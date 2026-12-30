//! The commands that the command palette lists, with their names in English and
//! German. The German names are written with ß; the Swiss spelling comes from
//! [`Language::pick`].

use std::borrow::Cow;

use crate::ui::{Command, Language};

/// A command of the palette with its English name, after the JetBrains IDEs
/// where they have one, and its German name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The command.
    pub command: Command,
    /// Its name in English.
    pub english: &'static str,
    /// Its name in German, written with ß.
    pub german: &'static str,
}

impl Entry {
    /// The name in `language`.
    #[must_use]
    pub fn name(&self, language: Language) -> Cow<'static, str> {
        language.pick(self.english, self.german)
    }
}

/// The commands of the palette, which lists those of a search only while one
/// is open.
pub const PALETTE: &[Entry] = &[
    entry(Command::Open, "Open…", "Öffnen …"),
    entry(Command::OpenFile, "Open File…", "Datei öffnen …"),
    entry(Command::QuickOpen, "Go to File…", "Gehe zu Datei …"),
    entry(
        Command::RecentFiles,
        "Recent Files",
        "Zuletzt verwendete Dateien",
    ),
    entry(
        Command::SearchEverywhere,
        "Search Everywhere",
        "Überall suchen",
    ),
    entry(Command::GoToLine, "Go to Line…", "Gehe zu Zeile …"),
    entry(Command::Outline, "Go to Symbol…", "Gehe zu Symbol …"),
    entry(Command::Back, "Back", "Zurück"),
    entry(Command::Forward, "Forward", "Vorwärts"),
    entry(
        Command::ToggleFileTree,
        "Toggle File Tree",
        "Dateibaum ein-/ausblenden",
    ),
    entry(
        Command::ToggleTerminal,
        "Toggle Terminal",
        "Terminal ein-/ausblenden",
    ),
    entry(Command::NewTerminal, "New Terminal", "Neues Terminal"),
    entry(
        Command::OpenInTerminal,
        "Open Folder in Terminal",
        "Ordner im Terminal öffnen",
    ),
    entry(Command::ClearTerminal, "Clear Terminal", "Terminal leeren"),
    entry(
        Command::CloseTerminal,
        "Close Terminal",
        "Terminal schließen",
    ),
    entry(
        Command::ToggleIgnoredFiles,
        "Toggle Ignored Files",
        "Ignorierte Dateien ein-/ausschließen",
    ),
    entry(Command::NewFile, "New File", "Neue Datei"),
    entry(Command::NewFolder, "New Folder", "Neuer Ordner"),
    entry(Command::Rename, "Rename…", "Umbenennen …"),
    entry(
        Command::MoveToTrash,
        "Move to Trash",
        "In den Papierkorb verschieben",
    ),
    entry(Command::CloseTab, "Close Tab", "Tab schließen"),
    entry(
        Command::CloseOtherTabs,
        "Close Other Tabs",
        "Andere Tabs schließen",
    ),
    entry(
        Command::CloseAllTabs,
        "Close All Tabs",
        "Alle Tabs schließen",
    ),
    entry(Command::CloseFolder, "Close Folder", "Ordner schließen"),
    entry(
        Command::ReopenClosedTab,
        "Reopen Closed Tab",
        "Geschlossenen Tab wieder öffnen",
    ),
    entry(Command::NextTab, "Next Tab", "Nächster Tab"),
    entry(Command::PreviousTab, "Previous Tab", "Vorheriger Tab"),
    entry(Command::SwitchTab, "Switch Tab", "Tab wechseln"),
    entry(
        Command::OpenBeside,
        "Open in Other Pane",
        "Im anderen Bereich öffnen",
    ),
    entry(
        Command::MoveTab,
        "Move Tab to Other Pane",
        "Tab in den anderen Bereich verschieben",
    ),
    entry(
        Command::OtherSide,
        "Go to Other Pane",
        "Zum anderen Bereich wechseln",
    ),
    entry(Command::Save, "Save", "Speichern"),
    entry(Command::SaveAs, "Save As…", "Speichern unter …"),
    entry(Command::FileHistory, "Local History…", "Lokaler Verlauf …"),
    entry(
        Command::NextDifference,
        "Next Difference",
        "Nächster Unterschied",
    ),
    entry(
        Command::PreviousDifference,
        "Previous Difference",
        "Vorheriger Unterschied",
    ),
    entry(
        Command::DeleteHistory,
        "Delete Local History…",
        "Lokalen Verlauf löschen …",
    ),
    entry(Command::Commit, "Commit…", "Commit …"),
    entry(Command::CommitAndPush, "Commit and Push", "Commit und Push"),
    entry(
        Command::AmendCommit,
        "Amend Last Commit",
        "Letzten Commit ändern",
    ),
    entry(Command::Push, "Push", "Push"),
    entry(Command::Pull, "Pull", "Pull"),
    entry(Command::Fetch, "Fetch", "Fetch"),
    entry(Command::Branches, "Switch Branch…", "Branch wechseln …"),
    entry(Command::NewBranch, "New Branch…", "Neuer Branch …"),
    entry(Command::MergeBranch, "Merge Branch…", "Branch mergen …"),
    entry(
        Command::RenameBranch,
        "Rename Branch…",
        "Branch umbenennen …",
    ),
    entry(Command::DeleteBranch, "Delete Branch…", "Branch löschen …"),
    entry(
        Command::ToggleChanges,
        "Toggle Changes",
        "Änderungen ein-/ausblenden",
    ),
    entry(
        Command::OpenChanged,
        "Open Changed File",
        "Geänderte Datei öffnen",
    ),
    entry(
        Command::DiscardChanges,
        "Discard Changes…",
        "Änderungen verwerfen …",
    ),
    entry(Command::ShowCommit, "Show Commit", "Commit anzeigen"),
    entry(
        Command::OpenOnServer,
        "Open on GitHub or GitLab",
        "Auf GitHub oder GitLab öffnen",
    ),
    entry(
        Command::NewRequest,
        "Create Pull or Merge Request",
        "Pull oder Merge Request erstellen",
    ),
    entry(
        Command::ShowRequests,
        "Show Pull and Merge Requests",
        "Pull und Merge Requests anzeigen",
    ),
    entry(
        Command::CheckOutRequest,
        "Check Out Pull or Merge Request",
        "Pull oder Merge Request auschecken",
    ),
    entry(
        Command::CreateRepository,
        "Create Git Repository",
        "Git-Repository erstellen",
    ),
    entry(Command::Clone, "Clone Repository…", "Repository klonen …"),
    entry(
        Command::SignIn,
        "Sign In to GitHub or GitLab…",
        "Bei GitHub oder GitLab anmelden …",
    ),
    entry(
        Command::CompareWithCommit,
        "Compare with Last Commit",
        "Mit letztem Commit vergleichen",
    ),
    entry(
        Command::RevertChange,
        "Revert Change",
        "Änderung zurücksetzen",
    ),
    entry(Command::NextChange, "Next Change", "Nächste Änderung"),
    entry(
        Command::PreviousChange,
        "Previous Change",
        "Vorherige Änderung",
    ),
    entry(
        Command::LargerFont,
        "Increase Font Size",
        "Schriftgröße erhöhen",
    ),
    entry(
        Command::SmallerFont,
        "Decrease Font Size",
        "Schriftgröße verringern",
    ),
    entry(
        Command::ResetFontSize,
        "Reset Font Size",
        "Schriftgröße zurücksetzen",
    ),
    entry(Command::Settings, "Settings…", "Einstellungen …"),
    entry(
        Command::OpenSettingsFile,
        "Open Settings File",
        "Einstellungsdatei öffnen",
    ),
    entry(
        Command::AddLanguage,
        "Add Language…",
        "Sprache hinzufügen …",
    ),
    entry(
        Command::AddFormatter,
        "Add Formatter…",
        "Formatierer hinzufügen …",
    ),
    entry(Command::Run, "Run", "Ausführen"),
    entry(Command::Debug, "Debug", "Debuggen"),
    entry(Command::Stop, "Stop Program", "Programm beenden"),
    entry(Command::Resume, "Resume Program", "Programm fortsetzen"),
    entry(Command::StepOver, "Step Over", "Prozedurschritt"),
    entry(Command::StepInto, "Step Into", "Einzelschritt"),
    entry(Command::StepOut, "Step Out", "Rücksprung"),
    entry(
        Command::ToggleBreakpoint,
        "Toggle Breakpoint",
        "Haltepunkt umschalten",
    ),
    entry(
        Command::RemoveBreakpoints,
        "Remove All Breakpoints",
        "Alle Haltepunkte entfernen",
    ),
    entry(
        Command::ToggleDebugger,
        "Toggle Debugger",
        "Debugger ein-/ausblenden",
    ),
    entry(
        Command::EditRuns,
        "Edit Run Configurations…",
        "Startkonfigurationen bearbeiten …",
    ),
    entry(
        Command::AddDebugger,
        "Add Debugger…",
        "Debugger hinzufügen …",
    ),
    entry(Command::About, "About Bracefly", "Über Bracefly"),
    entry(Command::WhatIsNew, "What’s New", "Neuerungen"),
    entry(
        Command::CheckForUpdates,
        "Check for Updates",
        "Nach Updates suchen",
    ),
    entry(
        Command::InstallUpdate,
        "Restart and Update",
        "Neu starten und aktualisieren",
    ),
    entry(Command::Licenses, "Licenses", "Lizenzen"),
    entry(
        Command::CopyFacts,
        "Copy System Information",
        "Systeminformationen kopieren",
    ),
    entry(Command::Quit, "Quit Bracefly", "Bracefly beenden"),
    entry(
        Command::ChangeLanguage,
        "Change Language Mode…",
        "Sprachmodus ändern …",
    ),
    entry(
        Command::ChangeEncoding,
        "Change File Encoding…",
        "Dateicodierung ändern …",
    ),
    entry(
        Command::ChangeLineEnding,
        "Change Line Ending…",
        "Zeilenende ändern …",
    ),
    entry(
        Command::ChangeIndentation,
        "Change Indentation…",
        "Einrückung ändern …",
    ),
    entry(
        Command::SwitchPreview,
        "Toggle Markdown Preview",
        "Markdown-Vorschau umschalten",
    ),
    entry(
        Command::ToggleWrapping,
        "Toggle Word Wrap",
        "Zeilenumbruch umschalten",
    ),
    entry(
        Command::Register,
        "Register Bracefly for Open With and PATH",
        "Bracefly für Öffnen mit und PATH registrieren",
    ),
    entry(
        Command::Unregister,
        "Unregister Bracefly from Open With and PATH",
        "Registrierung für Öffnen mit und PATH aufheben",
    ),
    entry(Command::Undo, "Undo", "Rückgängig"),
    entry(Command::Redo, "Redo", "Wiederholen"),
    entry(Command::Cut, "Cut", "Ausschneiden"),
    entry(Command::Copy, "Copy", "Kopieren"),
    entry(Command::Paste, "Paste", "Einfügen"),
    entry(Command::SelectAll, "Select All", "Alles auswählen"),
    entry(
        Command::DuplicateLine,
        "Duplicate Line or Selection",
        "Zeile oder Auswahl duplizieren",
    ),
    entry(Command::DeleteLine, "Delete Line", "Zeile löschen"),
    entry(
        Command::MoveLineUp,
        "Move Line Up",
        "Zeile nach oben verschieben",
    ),
    entry(
        Command::MoveLineDown,
        "Move Line Down",
        "Zeile nach unten verschieben",
    ),
    entry(
        Command::IndentLines,
        "Indent Line or Selection",
        "Zeile oder Auswahl einrücken",
    ),
    entry(
        Command::UnindentLines,
        "Unindent Line or Selection",
        "Zeile oder Auswahl ausrücken",
    ),
    entry(
        Command::CompleteWord,
        "Show Suggestions",
        "Vorschläge anzeigen",
    ),
    entry(Command::ShowParameters, "Parameter Info", "Parameterinfo"),
    entry(Command::Format, "Format File", "Datei formatieren"),
    entry(
        Command::CommentLine,
        "Toggle Line Comment",
        "Zeilenkommentar umschalten",
    ),
    entry(
        Command::BlockComment,
        "Toggle Block Comment",
        "Blockkommentar umschalten",
    ),
    entry(
        Command::ExtendSelection,
        "Extend Selection",
        "Auswahl erweitern",
    ),
    entry(
        Command::ShrinkSelection,
        "Shrink Selection",
        "Auswahl verkleinern",
    ),
    entry(
        Command::AddNextOccurrence,
        "Add Selection for Next Occurrence",
        "Nächstes Vorkommen hinzufügen",
    ),
    entry(
        Command::RemoveLastOccurrence,
        "Unselect Occurrence",
        "Letztes Vorkommen entfernen",
    ),
    entry(
        Command::SelectAllOccurrences,
        "Select All Occurrences",
        "Alle Vorkommen auswählen",
    ),
    entry(
        Command::AddCursorAbove,
        "Add Cursor Above",
        "Cursor oberhalb hinzufügen",
    ),
    entry(
        Command::AddCursorBelow,
        "Add Cursor Below",
        "Cursor unterhalb hinzufügen",
    ),
    entry(Command::Find, "Find…", "Suchen …"),
    entry(Command::FindNext, "Find Next", "Weitersuchen"),
    entry(Command::FindPrevious, "Find Previous", "Vorheriges suchen"),
    entry(Command::Replace, "Replace…", "Ersetzen …"),
    entry(
        Command::FindInFolder,
        "Find in Folder…",
        "Im Ordner suchen …",
    ),
    entry(
        Command::NextResult,
        "Next Match in Folder",
        "Nächster Treffer im Ordner",
    ),
    entry(
        Command::PreviousResult,
        "Previous Match in Folder",
        "Vorheriger Treffer im Ordner",
    ),
    entry(
        Command::ReplaceInFolder,
        "Replace in Folder…",
        "Im Ordner ersetzen …",
    ),
    // Those of an open search.
    entry(Command::ReplaceMatch, "Replace Match", "Treffer ersetzen"),
    entry(Command::ReplaceAll, "Replace All", "Alle ersetzen"),
    entry(
        Command::ExcludeMatch,
        "Exclude Match",
        "Treffer ausschließen",
    ),
    entry(
        Command::ToggleMatchCase,
        "Match Case",
        "Groß-/Kleinschreibung beachten",
    ),
    entry(
        Command::ToggleWholeWords,
        "Match Whole Word",
        "Nur ganzes Wort suchen",
    ),
    entry(
        Command::ToggleRegex,
        "Use Regular Expression",
        "Regulären Ausdruck verwenden",
    ),
    entry(
        Command::ToggleInSelection,
        "Find in Selection",
        "In Auswahl suchen",
    ),
    entry(
        Command::TogglePreserveCase,
        "Preserve Case",
        "Groß-/Kleinschreibung beibehalten",
    ),
];

const fn entry(command: Command, english: &'static str, german: &'static str) -> Entry {
    Entry {
        command,
        english,
        german,
    }
}

/// The palette itself, which the menu bar of macOS has as well.
const OTHERS: &[Entry] = &[entry(
    Command::CommandPalette,
    "Command Palette",
    "Befehlspalette",
)];

/// The name of `command` in `language`, if it has one.
#[must_use]
pub fn name(command: Command, language: Language) -> Option<Cow<'static, str>> {
    PALETTE
        .iter()
        .chain(OTHERS)
        .find(|entry| entry.command == command)
        .map(|entry| entry.name(language))
}

/// The command that the palette lists with the English name `english`, which
/// the session keeps it by.
pub(crate) fn of_name(english: &str) -> Option<Command> {
    let entry = PALETTE.iter().find(|entry| entry.english == english)?;
    Some(entry.command)
}

#[cfg(test)]
mod tests {
    use super::{OTHERS, PALETTE};
    use crate::ui::Language;

    #[test]
    fn every_name_stands_for_one_command() {
        let entries: Vec<_> = PALETTE.iter().chain(OTHERS).collect();
        for (index, entry) in entries.iter().enumerate() {
            for other in &entries[..index] {
                assert_ne!(entry.command, other.command);
                for language in [Language::English, Language::German, Language::SwissGerman] {
                    assert_ne!(entry.name(language), other.name(language));
                }
            }
        }
    }
}
