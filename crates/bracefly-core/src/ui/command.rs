//! What the user can have the editor do. The layers of the systems turn shortcuts and items of
//! menus into these commands; their names and shortcuts are in [`crate::commands`].

use super::Key;
/// A command of the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Save: write every file with unsaved changes.
    Save,
    /// Save the active text under a name that the user chooses, which its tab
    /// has from then on (the palette and the File menu).
    SaveAs,
    /// Select All, with the system's keys.
    SelectAll,
    /// Undo: take back the last step.
    Undo,
    /// Redo: bring back the last step undo took back.
    Redo,
    /// Cut, with the system's keys.
    Cut,
    /// Copy, with the system's keys.
    Copy,
    /// Paste, with the system's keys.
    Paste,
    /// Duplicate the line, or the selection.
    DuplicateLine,
    /// Delete the lines of the cursor or the selection.
    DeleteLine,
    /// Move the lines of the cursor or the selection up by one line.
    MoveLineUp,
    /// Move the lines of the cursor or the selection down by one line.
    MoveLineDown,
    /// Scroll to the start of the text without moving the cursor, as the Home
    /// key does on macOS.
    ScrollToStart,
    /// Scroll to the end of the text without moving the cursor, as the End key
    /// does on macOS.
    ScrollToEnd,
    /// Scroll up by a page without moving the cursor.
    ScrollPageUp,
    /// Scroll down by a page without moving the cursor.
    ScrollPageDown,
    /// Add Selection for Next Occurrence: select the word at the cursor, or add
    /// the next occurrence of the selection as a new cursor.
    AddNextOccurrence,
    /// Unselect Occurrence: remove the cursor that was added last.
    RemoveLastOccurrence,
    /// Select All Occurrences of the selection or of the word at the cursor.
    SelectAllOccurrences,
    /// Add a cursor on the line above, the gesture of a modifier pressed twice
    /// and held with the up arrow.
    AddCursorAbove,
    /// Add a cursor on the line below, the gesture of a modifier pressed twice
    /// and held with the down arrow.
    AddCursorBelow,
    /// Indent the lines of the cursors and selections by one level.
    IndentLines,
    /// Unindent the lines of the cursors and selections by one level.
    UnindentLines,
    /// Open a file through the system's dialog; on Windows without a key, in
    /// the command palette.
    OpenFile,
    /// Open: a folder through the system's dialog, on macOS also a file
    /// (Ctrl+O, ⌘ O).
    Open,
    /// Show or hide the file tree (Alt+1, ⌘ 1).
    ToggleFileTree,
    /// Show the terminals with the keys, or hide them when they have the keys
    /// (Alt+F12, ⌘ J).
    ToggleTerminal,
    /// Start the usual shell in one more terminal, in the folder of the window.
    NewTerminal,
    /// Start the shell with this number in the list of the shells.
    StartShell(u8),
    /// Start the usual shell in the folder that is chosen in the tree, or in
    /// that of the active file.
    OpenInTerminal,
    /// Empty the active terminal.
    ClearTerminal,
    /// Close the active terminal, which ends its shell.
    CloseTerminal,
    /// Show the next terminal or the one before, round all of them, to which the
    /// shortcuts of the tabs lead while a terminal has the keys.
    NextTerminal,
    /// The same the other way.
    PreviousTerminal,
    /// Quit: end the editor with all its windows, which all reopen at the next
    /// start (⌘ Q, on Windows the palette).
    Quit,
    /// Register the editor for the user: Open with and the command line (the
    /// palette).
    Register,
    /// Undo what Register did (the palette).
    Unregister,
    /// Choose the language of the active file from a list.
    ChangeLanguage,
    /// Choose the encoding that the active file is written in from a list.
    ChangeEncoding,
    /// Choose the line ending of every line of the active file from a list.
    ChangeLineEnding,
    /// Choose from a list how the active file is indented from now on.
    ChangeIndentation,
    /// A new file in the chosen folder of the file tree, without a folder a new
    /// text (Alt+Insert, ⌘ N).
    NewFile,
    /// A new folder in the chosen folder of the file tree.
    NewFolder,
    /// Rename the chosen entry of the file tree (Shift+F6, ⇧ F6).
    Rename,
    /// Move the chosen entry of the file tree to the trash (Delete in the tree,
    /// ⌘ ⌫ in the tree on macOS).
    MoveToTrash,
    /// Go to File: quick open, a file of the window's folder found by parts of
    /// its path (Ctrl+Shift+N, ⇧ ⌘ O).
    QuickOpen,
    /// Include the ignored files in quick open and the folder search of the
    /// window, or leave them out again.
    ToggleIgnoredFiles,
    /// List the files opened last (Ctrl+E, ⌘ E).
    RecentFiles,
    /// Search the files and the commands in one box (Shift pressed twice).
    SearchEverywhere,
    /// Go to a line and a column, typed in a box (Ctrl+G, ⌘ L).
    GoToLine,
    /// Go back to the place the cursor jumped from (Ctrl+Alt+Left, ⌘ [).
    Back,
    /// Go forward again after Back (Ctrl+Alt+Right, ⌘ ]).
    Forward,
    /// Open or close the command palette, Find Action of the JetBrains IDEs.
    CommandPalette,
    /// Close the active tab, asking about unsaved changes.
    CloseTab,
    /// Close every tab of the window but the active one.
    CloseOtherTabs,
    /// Close every tab of the window.
    CloseAllTabs,
    /// Close the folder of the window with its files and its terminals.
    CloseFolder,
    /// Open the file of the tab closed last again.
    ReopenClosedTab,
    /// Activate the tab right of the active one.
    NextTab,
    /// Activate the tab left of the active one.
    PreviousTab,
    /// Switch to the tab used before the active one.
    SwitchTab,
    /// Switch the other way through the tabs in the order of their use.
    SwitchTabBack,
    /// Show the file of the active tab on the other side of the text as well
    /// (Ctrl and the key with `\` on the US layout, ⌘ with it).
    OpenBeside,
    /// Move the active tab to the other side of the text (the menu of a tab).
    MoveTab,
    /// Give the keys to the text on the other side (F6, ⌥ ⇥).
    OtherSide,
    /// Comment or uncomment the lines of the cursors.
    CommentLine,
    /// Wrap the selection or the line in block comment marks, or unwrap it.
    BlockComment,
    /// Grow each selection by a step.
    ExtendSelection,
    /// Take back the last step of Extend Selection.
    ShrinkSelection,
    /// Wrap the lines of the active file that are wider than the window, or no
    /// longer (the palette).
    ToggleWrapping,
    /// Go on from the text of the active file in Markdown to the text with its
    /// preview, to the preview alone, and to the text again (Ctrl+Shift+V, ⇧ ⌘
    /// V).
    SwitchPreview,
    /// Open the search bar above the text of the active tab, or bring the keys
    /// back into it (Ctrl+F, ⌘ F).
    Find,
    /// Go to the next match of the search (F3, ⌘ G).
    FindNext,
    /// Go to the previous match of the search (Shift+F3, ⇧ ⌘ G).
    FindPrevious,
    /// Switch the option Match Case of the search (Alt+C, ⌃ ⌥ C).
    ToggleMatchCase,
    /// Switch the option Words of the search (Alt+W, ⌃ ⌥ W).
    ToggleWholeWords,
    /// Switch the option Regex of the search (Alt+X, ⌃ ⌥ X).
    ToggleRegex,
    /// Switch the option In Selection of the search (Ctrl+Alt+E, Alt+S, ⌃ ⌥ E).
    ToggleInSelection,
    /// Open the search bar with the row of Replace; in its fields the key
    /// switches In Selection (Ctrl+R, ⌘ R).
    Replace,
    /// Replace the current match and go to the next one (Alt+P, ⌃ ⌥ P).
    ReplaceMatch,
    /// Replace every match that is not excluded (Alt+A, ⌃ ⌥ A).
    ReplaceAll,
    /// Leave the current match out of Replace All, or take it in again (Alt+L,
    /// ⌃ ⌥ L).
    ExcludeMatch,
    /// Search in the files of the window's folder, in the panel below the text
    /// (Ctrl+Shift+F, ⇧ ⌘ F).
    FindInFolder,
    /// Open the next result of the folder search (Ctrl+Alt+Down, ⌥ ⌘ ↓).
    NextResult,
    /// Open the previous result of the folder search (Ctrl+Alt+Up, ⌥ ⌘ ↑).
    PreviousResult,
    /// Replace in the files of the window's folder, in the panel of the folder
    /// search with the row of Replace (Ctrl+Shift+R, ⇧ ⌘ R).
    ReplaceInFolder,
    /// Switch the option Preserve Case of the row of Replace (Alt+E).
    TogglePreserveCase,
    /// Make the text larger by one, in every window and for good (Alt+Shift+.,
    /// ⌃ ⇧ .).
    LargerFont,
    /// Make the text smaller by one (Alt+Shift+,, ⌃ ⇧ ,).
    SmallerFont,
    /// Give the text its default size again (the palette).
    ResetFontSize,
    /// Open the settings in a tab, or go to that tab (Ctrl+Alt+S, ⌘).
    Settings,
    /// Open the settings file as a tab, which is made first when there is none
    /// yet (the palette).
    OpenSettingsFile,
    /// Make a file that describes a language of the user's own, and open it (the
    /// palette).
    AddLanguage,
    /// Start the program that the title bar names (Shift+F10, ⌃ R).
    Run,
    /// Start it with a debugger, which stops it at the breakpoints (Shift+F9, ⌃
    /// D).
    Debug,
    /// End the program that runs or is debugged (Ctrl+F2, ⌘ F2).
    Stop,
    /// Have it go on to the next breakpoint (F9, ⌥ ⌘ R).
    Resume,
    /// Have it go on to the next line, over what this one calls (F8).
    StepOver,
    /// Have it go into what the line calls (F7).
    StepInto,
    /// Have it go on until it is out of what it is in (Shift+F8).
    StepOut,
    /// Set a breakpoint on the line of the cursor, or take it away (Ctrl+F8, ⌘
    /// F8).
    ToggleBreakpoint,
    /// Take away the breakpoints of all files.
    RemoveBreakpoints,
    /// Show the calls, the variables and the output of the program, or hide them
    /// (Alt+5, ⌘ 5).
    ToggleDebugger,
    /// Start what has this number in the list beside the button from now on.
    ChooseRun(u8),
    /// Open the file that says what is started in the folder, which is made
    /// first when there is none yet.
    EditRuns,
    /// Make a file that describes a debugger of the user's own, and open it
    /// (the palette).
    AddDebugger,
    /// Open the box with the outline of the file: its functions, types and
    /// headings (Ctrl+F12, ⌘ F12).
    Outline,
    /// List the words that complete the one before the cursor (Ctrl+Space, ⌃
    /// Space).
    CompleteWord,
    /// Show what the function takes that is being called at the cursor (Ctrl+P, ⌘
    /// P).
    ShowParameters,
    /// Format the active text with the usual tool of its language (Ctrl+Alt+L,
    /// ⌥ ⌘ L).
    Format,
    /// Make a file that describes a tool for formatting of the user's own, and
    /// open it (the palette).
    AddFormatter,
    /// Show what the active file had before, or the chosen one of the tree (the
    /// menu File).
    FileHistory,
    /// Go to the next place where the earlier state of a file differs from the
    /// present one (F7 on that page, where it is not [`Command::StepInto`]).
    NextDifference,
    /// Go to the one before (Shift+F7).
    PreviousDifference,
    /// Delete what the editor kept of all files, after a question (the
    /// palette).
    DeleteHistory,
    /// Go to the next place where the active file differs from the last commit
    /// (Ctrl+Alt+Shift+Down, ⌃ ⌥ ⇧ ↓).
    NextChange,
    /// Go to the one before (Ctrl+Alt+Shift+Up, ⌃ ⌥ ⇧ ↑).
    PreviousChange,
    /// Give the active file the lines of the last commit at its cursors
    /// (Ctrl+Alt+Z, ⌥ ⌘ Z).
    RevertChange,
    /// Show the active file, or the chosen one of the tree, beside the last
    /// commit.
    CompareWithCommit,
    /// Show the changes with the keys in the message for the next commit (Ctrl+K, ⌘
    /// K).
    Commit,
    /// Commit the ticked files and push the branch (Ctrl+Alt+K, ⌥ ⌘ K).
    CommitAndPush,
    /// Have the next commit take the place of the last one, or no longer.
    AmendCommit,
    /// Hand the commits of the branch to the server (Ctrl+Shift+K, ⇧ ⌘ K).
    Push,
    /// Fetch the commits of the server and take them into the branch (Ctrl+T, ⌘
    /// T).
    Pull,
    /// Fetch the commits of all servers without changing a file.
    Fetch,
    /// List the branches, to switch to one or to begin one (Ctrl+Shift and the key with
    /// the grave accent on the US layout, ⌃ ⇧ with it).
    Branches,
    /// Begin a branch (Ctrl+Alt+N, ⌥ ⌘ N).
    NewBranch,
    /// Merge a branch into the one that is checked out.
    MergeBranch,
    /// Give the branch that is checked out another name.
    RenameBranch,
    /// Delete a branch.
    DeleteBranch,
    /// Show or hide the view of the changes (Alt+0, ⌘ 0).
    ToggleChanges,
    /// Open the file that is chosen in the view of the changes.
    OpenChanged,
    /// Give that file back what the last commit has of it, after a question.
    DiscardChanges,
    /// Show the commit that is chosen there with its files.
    ShowCommit,
    /// Show the active file, the chosen commit or the project on the page of its
    /// server.
    OpenOnServer,
    /// Open the page that begins a pull request, or a merge request on GitLab.
    NewRequest,
    /// List the open ones of the project with the state of their checks.
    ShowRequests,
    /// Check Out Pull or Merge Request: the branch of the one that is chosen in the view
    /// of the changes, or that the active page is about (the palette).
    CheckOutRequest,
    /// Make a repository in the folder of the window.
    CreateRepository,
    /// Clone a repository into a folder that the user chooses.
    Clone,
    /// Sign in at GitHub, at GitLab or at a server of one's own with one of them.
    SignIn,
    /// Show the last section of the settings, about the program itself (the
    /// application menu of macOS, the menu Help and the palette).
    About,
    /// Show what changed with each version, in a tab.
    WhatIsNew,
    /// Look for a newer version of the editor.
    CheckForUpdates,
    /// End the editor, put the newer version in its place and start it again.
    InstallUpdate,
    /// Show the licenses of all that others made, in a tab.
    Licenses,
    /// Put what helps with an error into the clipboard: the version, the system and
    /// the graphics, without names and paths of the user.
    CopyFacts,
    /// The key ⌃ ⌥ E on macOS, which IntelliJ gives to In Selection in the
    /// search and to Preserve Case in the row of Replace.
    InSelectionOrPreserveCase,
    /// What a key binding of macOS asks of the text or the field that has the
    /// keys.
    Binding(Binding),
}

/// What the key bindings of macOS can ask of a text beside the keys and the
/// commands of the editor. The system binds ⌃ K, ⌃ Y, ⌃ T and ⌃ L, and a user's
/// own key file can name any of them. A row is a line as one sees it, which
/// AppKit calls a line, and a line is one of the text, which it calls a
/// paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// Delete the selection, or without one the text from the start of the
    /// row to the cursor.
    DeleteToRowStart,
    /// The same with the text from the cursor to the end of the row.
    DeleteToRowEnd,
    /// The same from the start of the line.
    DeleteToLineStart,
    /// The same to the end of the line (⌃ K).
    DeleteToLineEnd,
    /// Delete from the mark to the cursor or the selection.
    DeleteToMark,
    /// Delete the selection.
    DeleteSelection,
    /// Put in what one of these deleted last (⌃ Y).
    Yank,
    /// Swap the characters on both sides of the cursor (⌃ T).
    Transpose,
    /// Write the words at the cursor or in the selection in capitals.
    Uppercase,
    /// Write them in small letters.
    Lowercase,
    /// Write each of them with a capital first.
    Capitalize,
    /// Select the word at the cursor, or the whole of the words selected in
    /// part.
    SelectWord,
    /// Select the rows of the cursor or the selection.
    SelectRow,
    /// Select the lines of the cursor or the selection.
    SelectLine,
    /// Extend the selection to the start of the line, and from there to that
    /// of the line above.
    SelectToLineStart,
    /// Extend it to the end of the line, and from there to that of the line
    /// below.
    SelectToLineEnd,
    /// Set the mark at the cursor or the selection.
    SetMark,
    /// Select from the mark to the cursor or the selection.
    SelectToMark,
    /// Go to the mark, which goes where the cursor or the selection was.
    SwapWithMark,
    /// Scroll up by a row without moving the cursor.
    ScrollRowUp,
    /// Scroll down by a row without moving the cursor.
    ScrollRowDown,
    /// Scroll the cursor or the selection to the middle (⌃ L).
    Center,
}

impl Binding {
    /// Whether it changes the text.
    pub(crate) const fn changes_text(self) -> bool {
        self.deletes_as_far()
            || matches!(
                self,
                Self::DeleteSelection
                    | Self::Yank
                    | Self::Transpose
                    | Self::Uppercase
                    | Self::Lowercase
                    | Self::Capitalize
            )
    }

    /// Whether it deletes as far as some place, which Yank takes back.
    pub(crate) const fn deletes_as_far(self) -> bool {
        self.deletes_before()
            || matches!(
                self,
                Self::DeleteToRowEnd | Self::DeleteToLineEnd | Self::DeleteToMark
            )
    }

    /// Whether it deletes what is before the cursor.
    pub(crate) const fn deletes_before(self) -> bool {
        matches!(self, Self::DeleteToRowStart | Self::DeleteToLineStart)
    }
}

impl Command {
    /// The key that does in a list what this command does with the text: on
    /// macOS Home, End and the Page keys come as the commands that only scroll,
    /// also while a list or a field has the keys.
    pub(crate) const fn list_key(self) -> Option<Key> {
        match self {
            Self::ScrollToStart => Some(Key::Home),
            Self::ScrollToEnd => Some(Key::End),
            Self::ScrollPageUp => Some(Key::PageUp),
            Self::ScrollPageDown => Some(Key::PageDown),
            _ => None,
        }
    }
}
