//! The commands by the numbers with which a check asks a window for them.

use bracefly_core::ui::Command;

/// The commands, the first with the number one. A number keeps its meaning,
/// because the scripts of the checks have it; a new command goes to the end.
const COMMANDS: [Command; 79] = [
    Command::Save,
    Command::Undo,
    Command::Redo,
    Command::SelectAll,
    Command::Cut,
    Command::Copy,
    Command::Paste,
    Command::DuplicateLine,
    Command::DeleteLine,
    Command::MoveLineUp,
    Command::MoveLineDown,
    Command::AddNextOccurrence,
    Command::RemoveLastOccurrence,
    Command::SelectAllOccurrences,
    Command::AddCursorAbove,
    Command::AddCursorBelow,
    Command::CommandPalette,
    Command::CloseTab,
    Command::CloseAllTabs,
    Command::ReopenClosedTab,
    Command::NextTab,
    Command::PreviousTab,
    Command::SwitchTab,
    Command::ToggleFileTree,
    Command::NewFile,
    Command::NewFolder,
    Command::Rename,
    Command::MoveToTrash,
    Command::QuickOpen,
    Command::ToggleIgnoredFiles,
    Command::Quit,
    Command::CommentLine,
    Command::BlockComment,
    Command::ExtendSelection,
    Command::ShrinkSelection,
    Command::Find,
    Command::FindNext,
    Command::FindPrevious,
    Command::ToggleMatchCase,
    Command::ToggleWholeWords,
    Command::ToggleRegex,
    Command::ToggleInSelection,
    Command::Replace,
    Command::ReplaceMatch,
    Command::ReplaceAll,
    Command::ExcludeMatch,
    Command::TogglePreserveCase,
    Command::FindInFolder,
    Command::NextResult,
    Command::PreviousResult,
    Command::ReplaceInFolder,
    Command::GoToLine,
    Command::RecentFiles,
    Command::SearchEverywhere,
    Command::Back,
    Command::Forward,
    Command::CloseOtherTabs,
    Command::ToggleWrapping,
    Command::SaveAs,
    Command::ChangeEncoding,
    Command::ChangeLineEnding,
    Command::ChangeIndentation,
    Command::OpenSettingsFile,
    Command::LargerFont,
    Command::SmallerFont,
    Command::ResetFontSize,
    Command::Settings,
    Command::About,
    Command::ToggleTerminal,
    Command::NewTerminal,
    Command::OpenInTerminal,
    Command::ClearTerminal,
    Command::CloseTerminal,
    Command::AddLanguage,
    Command::CompleteWord,
    Command::Outline,
    Command::Format,
    Command::AddFormatter,
    Command::OpenBeside,
];

/// The commands for what runs, the first with the number after the shells.
const RUNS: [Command; 20] = [
    Command::Run,
    Command::Debug,
    Command::Stop,
    Command::Resume,
    Command::StepOver,
    Command::StepInto,
    Command::StepOut,
    Command::ToggleBreakpoint,
    Command::RemoveBreakpoints,
    Command::ToggleDebugger,
    Command::EditRuns,
    Command::AddDebugger,
    // What came later goes on behind these.
    Command::MoveTab,
    Command::OtherSide,
    Command::FileHistory,
    Command::DeleteHistory,
    Command::NextDifference,
    Command::PreviousDifference,
    Command::SwitchPreview,
    Command::ShowParameters,
];

/// The commands for the repository, the first with the number after those starts.
const GIT: [Command; 26] = [
    Command::CompareWithCommit,
    Command::NextChange,
    Command::PreviousChange,
    Command::RevertChange,
    Command::Commit,
    Command::CommitAndPush,
    Command::AmendCommit,
    Command::Push,
    Command::Pull,
    Command::Fetch,
    Command::Branches,
    Command::NewBranch,
    Command::MergeBranch,
    Command::RenameBranch,
    Command::DeleteBranch,
    Command::ToggleChanges,
    Command::OpenChanged,
    Command::DiscardChanges,
    Command::ShowCommit,
    Command::OpenOnServer,
    Command::NewRequest,
    Command::CreateRepository,
    Command::Clone,
    Command::ShowRequests,
    Command::SignIn,
    Command::CheckOutRequest,
];

/// The number of the first shell, that of the first command for what runs, that of
/// the first entry in the list of what can be started, and that of the first command
/// for the repository. The others of each kind have the numbers after it.
const FIRST_SHELL: usize = 80;
const FIRST_RUN: usize = 100;
const FIRST_START: usize = 120;
const FIRST_GIT: usize = 200;

/// The command with `number`.
pub(crate) fn command(number: usize) -> Option<Command> {
    let from = |first: usize| u8::try_from(number - first).ok();
    match number {
        FIRST_GIT.. => GIT.get(number - FIRST_GIT).copied(),
        FIRST_START.. => from(FIRST_START).map(Command::ChooseRun),
        FIRST_RUN.. => RUNS.get(number - FIRST_RUN).copied(),
        FIRST_SHELL.. => from(FIRST_SHELL).map(Command::StartShell),
        _ => COMMANDS.get(number.checked_sub(1)?).copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::command;
    use bracefly_core::ui::Command;

    /// Some of the numbers that the scripts use.
    #[test]
    fn a_number_keeps_its_command() {
        for (number, expected) in [
            (0, None),
            (1, Some(Command::Save)),
            (17, Some(Command::CommandPalette)),
            (29, Some(Command::QuickOpen)),
            (31, Some(Command::Quit)),
            (67, Some(Command::Settings)),
            (73, Some(Command::CloseTerminal)),
            (77, Some(Command::Format)),
            (79, Some(Command::OpenBeside)),
            (80, Some(Command::StartShell(0))),
            (82, Some(Command::StartShell(2))),
            (100, Some(Command::Run)),
            (107, Some(Command::ToggleBreakpoint)),
            (112, Some(Command::MoveTab)),
            (113, Some(Command::OtherSide)),
            (114, Some(Command::FileHistory)),
            (117, Some(Command::PreviousDifference)),
            (118, Some(Command::SwitchPreview)),
            (119, Some(Command::ShowParameters)),
            (121, Some(Command::ChooseRun(1))),
            (200, Some(Command::CompareWithCommit)),
            (204, Some(Command::Commit)),
            (215, Some(Command::ToggleChanges)),
            (222, Some(Command::Clone)),
            (224, Some(Command::SignIn)),
            (225, Some(Command::CheckOutRequest)),
            (226, None),
            (1000, None),
        ] {
            assert_eq!(command(number), expected, "{number}");
        }
    }
}
