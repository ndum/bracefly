//! What the commands do in a text.

use super::TextView;
use crate::frame::Viewport;
use crate::ui::{Command, Event, Platform};

impl TextView {
    /// The occurrence commands and the cloning of cursors remember their state only while they
    /// are repeated, which `event` can end.
    pub(super) fn end_repetitions(&mut self, event: &Event) {
        if !matches!(
            event,
            Event::Scroll { .. }
                | Event::Command(Command::AddNextOccurrence | Command::RemoveLastOccurrence)
        ) {
            self.occurrence_words = false;
        }
        // Moves with Shift keep the clones, as in the IntelliJ Platform.
        let shift_move = matches!(
            event,
            Event::Key { key, modifiers } if modifiers.shift && Self::moves(*key)
        );
        if !shift_move
            && !matches!(
                event,
                Event::Scroll { .. }
                    | Event::Command(Command::AddCursorAbove | Command::AddCursorBelow)
            )
        {
            self.cloning = None;
        }
    }

    /// Does what `command` means in the text; returns whether the window changed. The match has
    /// every command, so that a new one finds its place here or with the workspace.
    pub(super) fn run(
        &mut self,
        command: Command,
        viewport: &Viewport,
        platform: &mut dyn Platform,
    ) -> bool {
        match command {
            Command::SelectAll => self.select_all(),
            Command::Undo => self.undo_redo(true, viewport),
            Command::Redo => self.undo_redo(false, viewport),
            Command::Copy => self.copy(false, platform, viewport),
            Command::Cut => self.copy(true, platform, viewport),
            Command::Paste => self.paste(platform, viewport),
            Command::DuplicateLine => self.duplicate(viewport),
            Command::DeleteLine => self.delete_lines(viewport),
            Command::MoveLineUp => self.move_lines(true, viewport),
            Command::MoveLineDown => self.move_lines(false, viewport),
            Command::AddNextOccurrence => self.add_next_occurrence(viewport),
            Command::RemoveLastOccurrence => self.remove_last_occurrence(viewport),
            Command::SelectAllOccurrences => self.select_all_occurrences(viewport),
            Command::AddCursorAbove => self.clone_cursors(true, viewport),
            Command::AddCursorBelow => self.clone_cursors(false, viewport),
            Command::IndentLines => self.shift_lines(true, viewport),
            Command::UnindentLines => self.shift_lines(false, viewport),
            Command::CommentLine => self.comment_lines(viewport),
            Command::BlockComment => self.block_comment(viewport),
            Command::ExtendSelection => self.extend_selection(viewport),
            Command::ShrinkSelection => self.shrink_selection(viewport),
            Command::ToggleWrapping => self.toggle_wrapping(viewport),
            Command::Binding(binding) => self.bind(binding, viewport),
            Command::ScrollToStart
            | Command::ScrollToEnd
            | Command::ScrollPageUp
            | Command::ScrollPageDown => self.scroll_to(command, viewport),
            // The commands of the window and of its files are the workspace's.
            Command::Save
            | Command::SaveAs
            | Command::ChangeEncoding
            | Command::ChangeLineEnding
            | Command::ChangeIndentation
            | Command::OpenFile
            | Command::Open
            | Command::ToggleFileTree
            | Command::ToggleTerminal
            | Command::NewTerminal
            | Command::StartShell(_)
            | Command::OpenInTerminal
            | Command::ClearTerminal
            | Command::CloseTerminal
            | Command::NextTerminal
            | Command::PreviousTerminal
            | Command::NewFile
            | Command::NewFolder
            | Command::Rename
            | Command::MoveToTrash
            | Command::QuickOpen
            | Command::ToggleIgnoredFiles
            | Command::Quit
            | Command::Register
            | Command::Unregister
            | Command::ChangeLanguage
            | Command::CommandPalette
            | Command::LargerFont
            | Command::SmallerFont
            | Command::ResetFontSize
            | Command::Settings
            | Command::OpenSettingsFile
            | Command::AddLanguage
            | Command::AddFormatter
            | Command::Format
            | Command::Run
            | Command::Debug
            | Command::Stop
            | Command::Resume
            | Command::StepOver
            | Command::StepInto
            | Command::StepOut
            | Command::ToggleBreakpoint
            | Command::RemoveBreakpoints
            | Command::ToggleDebugger
            | Command::ChooseRun(_)
            | Command::EditRuns
            | Command::AddDebugger
            | Command::CompleteWord
            | Command::ShowParameters
            | Command::Outline
            | Command::About
            | Command::WhatIsNew
            | Command::CheckForUpdates
            | Command::InstallUpdate
            | Command::Licenses
            | Command::CopyFacts
            | Command::CloseTab
            | Command::CloseOtherTabs
            | Command::CloseAllTabs
            | Command::CloseFolder
            | Command::ReopenClosedTab
            | Command::NextTab
            | Command::PreviousTab
            | Command::SwitchTab
            | Command::SwitchTabBack
            | Command::SwitchPreview
            | Command::OpenBeside
            | Command::MoveTab
            | Command::OtherSide
            | Command::FileHistory
            | Command::NextDifference
            | Command::PreviousDifference
            | Command::DeleteHistory
            | Command::NextChange
            | Command::PreviousChange
            | Command::RevertChange
            | Command::CompareWithCommit
            | Command::Commit
            | Command::CommitAndPush
            | Command::AmendCommit
            | Command::Push
            | Command::Pull
            | Command::Fetch
            | Command::Branches
            | Command::NewBranch
            | Command::MergeBranch
            | Command::RenameBranch
            | Command::DeleteBranch
            | Command::ToggleChanges
            | Command::OpenChanged
            | Command::DiscardChanges
            | Command::ShowCommit
            | Command::OpenOnServer
            | Command::NewRequest
            | Command::ShowRequests
            | Command::CheckOutRequest
            | Command::CreateRepository
            | Command::Clone
            | Command::SignIn
            | Command::GoToLine
            | Command::RecentFiles
            | Command::SearchEverywhere
            | Command::Back
            | Command::Forward
            // The search bar is the workspace's.
            | Command::Find
            | Command::FindNext
            | Command::FindPrevious
            | Command::ToggleMatchCase
            | Command::ToggleWholeWords
            | Command::ToggleRegex
            | Command::ToggleInSelection
            | Command::Replace
            | Command::ReplaceMatch
            | Command::ReplaceAll
            | Command::ExcludeMatch
            | Command::TogglePreserveCase
            | Command::InSelectionOrPreserveCase
            // So is the panel of the folder search.
            | Command::FindInFolder
            | Command::NextResult
            | Command::PreviousResult
            | Command::ReplaceInFolder => false,
        }
    }
}
