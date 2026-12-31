# Changelog

## 0.11.1 (preview)

### Editing

Text in search fields, dialogs and all other input fields can now be selected with the mouse:
by dragging, with a double click for a word and a triple click for the line. A long text in a
field stays where it is when you click it. A double click on the last letter of a word no
longer selects the space behind it.

A file that is not a text file, such as an archive, can now be opened as text with a button. It
is read-only then.

## 0.11.0 (preview)

### Editing

The up and down arrow keys now start from the edge of a selection. Lines that are moved stay
selected, and Enter between JSX tags always indents. Text with mixed line endings no longer
crashes the editor.

### Saving and local history

If another program changes a file while it is being saved, Bracefly now asks instead of
overwriting the change. If saving to a network drive is interrupted, the previous contents are
restored. A damaged backup of unsaved text no longer keeps Bracefly from starting.

### Terminal

The cursor stays in its line when the window is resized, and the output of a program that has
ended can always be selected.

### Running and debugging

When several processes stop at breakpoints, Bracefly shows them one after the other. If the
debugger ends unexpectedly or rejects a step, a message says why. On Windows, Stop Program also
ends what the program has started in the background.

### Git

The selected branch stays selected while the list is updated. Stopping a fetch, pull or push
no longer breaks a commit that is being written in a terminal at the same time.

### Accessibility and input methods

On Windows, Bracefly no longer crashes when a screen reader connects while a dialog is open.

### Security

Folders from unknown sources are safer to open. A repository can no longer make Git run a
program or contact another computer before you agree, and Bracefly follows links to other
computers only after asking, wherever they are. Several kinds of files that crashed or froze
the editor now open normally. When Bracefly runs as administrator, updates wait for the next
normal start.

### Installation and updates

Bracefly now supports Windows 10, version 22H2 (x64). Code appears in Consolas there, since
Cascadia Code only comes with Windows 11. On versions of Windows 11 before 24H2, no black
window flashes up at startup any more.

Bracefly no longer uses packages from other projects. It now declares the functions of
Windows and macOS that it needs itself.

## 0.9.0 (preview)

The first version of Bracefly, for Windows 11 (x64) and macOS 27 (Apple Silicon).

### Folders and windows

Each folder has a window of its own with a file tree, tabs and a split view. The next start
restores the session, and unsaved text survives a crash.

### Editing

Multiple cursors, automatic brackets and quotation marks, commands for lines and comments,
and a list of the functions, types and headings in a file.

### Suggestions

Names from the files of the folder and from the standard library, with parameters and types.
After a dot, the members of the value appear, and in a call the parameters of the function.

### Languages and formatting

Syntax highlighting, also for types and function calls, and indentation for more than fifty
languages and formats. A small file adds any other one. Formatting uses the formatter of the
project or of the computer.

### Find and replace

In a file or in the whole folder, also with regular expressions. The search in the folder
skips the files that Git ignores.

### Saving and local history

Changes are saved automatically, but never over those of another program. The local history
keeps earlier versions of a file for 30 days.

### Markdown preview

Beside the text or in its place, with tables, task lists, images and highlighted code. The
preview loads nothing from the network.

### Terminal

The shells of the computer below the text, with tabs, color schemes, a font of their own and
the symbols of prompts such as Powerlevel10k.

### Running and debugging

One button starts the current file or its project, for example with Cargo, Go, .NET, Swift,
Gradle, Maven, npm or make. At a breakpoint, the call stack and the values of the variables
are shown. The settings list the programs for each language and help to install missing ones.

### Git

Changed files and lines, comparison with the last commit, commits, branches, push, pull, fetch
and clone, and the history of a file. All of it uses the installed Git.

### GitHub and GitLab

Signing in, cloning your own repositories and creating new ones, also for organizations and
groups. Open pull and merge requests are shown with their description, checks, reviews and
changed files. Self-hosted servers are supported.

### Settings and keyboard shortcuts

A light and a dark color scheme, and an interface in English and German. A search finds
settings by their names, and keyboard shortcuts also by pressing them. The settings file only
contains what differs from the defaults.

### Accessibility and input methods

All parts of the window support screen readers on Windows and macOS. Chinese, Japanese and
Korean can be entered in the text, in fields and in the terminal.

### Installation and updates

Installers for Windows and macOS that need no administrator rights. Released versions download
updates, check them against a key of the project and install them when the editor is closed.
A page about the program shows its version and its file locations.
