//! The dialogs that the system draws: opening and saving a file, the questions
//! before a file with unsaved changes is closed and before several files
//! change, and messages. In a check, where nobody answers a box, what it would
//! say goes to standard error, and a dialog for files is cancelled unless
//! [`ANSWER`] names a path. The core gives the messages and the buttons of the
//! questions in the language of the interface; the dialogs for files are in
//! that of Windows.

use crate::size;
use std::path::{Path, PathBuf};

use bracefly_core::ui::{self, SaveChoice, SaveQuestion};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_ERROR_ICON, TD_INFORMATION_ICON,
    TD_WARNING_ICON, TDCBF_OK_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SIZE_TO_CONTENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog,
    FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IModalWindow, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDCANCEL, IDNO, IDOK, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING,
    MB_OK, MB_OKCANCEL, MB_SETFOREGROUND, MB_YESNOCANCEL, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE,
    MessageBoxW,
};
use windows::core::{BOOL, HRESULT, PCWSTR, s, w};

use crate::wide;
use crate::window::{open_windows, quiet};

/// The variable with the path that a dialog for files answers in a check.
const ANSWER: &str = "BRACEFLY_CHOOSE";

/// The other windows of the editor while a box of the system is open over one of
/// them. The system keeps the user out of that one alone, but none of them draws
/// meanwhile: nobody would see what they type there, and at the end of the editor
/// it would be lost.
pub(crate) struct Modal(Vec<HWND>);

impl Modal {
    pub(crate) fn over(owner: HWND) -> Self {
        let mut others = open_windows();
        // SAFETY: windows of this thread.
        unsafe {
            others.retain(|window| *window != owner && IsWindowEnabled(*window).as_bool());
            for window in &others {
                let _ = EnableWindow(*window, false);
            }
        }
        Self(others)
    }
}

impl Drop for Modal {
    fn drop(&mut self) {
        for window in &self.0 {
            // SAFETY: a window of this thread, or none any more, which does nothing.
            unsafe {
                let _ = EnableWindow(*window, true);
            }
        }
    }
}

/// What a dialog for files, described by `dialog`, answers in a check;
/// `None` when no check runs and the dialog is to be shown.
fn answer_in_a_check(dialog: &str) -> Option<Option<PathBuf>> {
    quiet().then(|| {
        bracefly_core::report!("dialog: {dialog}");
        std::env::var_os(ANSWER).map(PathBuf::from)
    })
}

/// The file system path of a chosen item.
fn item_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the name the shell allocates is read once and freed with the
    // allocator of COM.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast_const().cast()));
        path
    }
}

/// Shows `dialog` over `owner`; `None` when it is cancelled.
fn show(dialog: &IModalWindow, owner: HWND) -> Option<()> {
    let _modal = Modal::over(owner);
    // SAFETY: a dialog and a window of this thread.
    unsafe { dialog.Show(Some(owner)) }.ok()
}

/// The system's dialog for opening a file; `None` when it is cancelled.
pub(crate) fn choose_file_to_open(owner: HWND) -> Option<PathBuf> {
    if let Some(answer) = answer_in_a_check("open a file") {
        return answer;
    }
    // SAFETY: the dialog is a COM object of this thread, which initialised
    // COM as a single-threaded apartment.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)
            .ok()?;
        show(&dialog, owner)?;
        item_path(&dialog.GetResult().ok()?)
    }
}

/// The system's dialog for choosing a folder, Open on Windows; `None` when it
/// is cancelled.
pub(crate) fn choose_folder(owner: HWND) -> Option<PathBuf> {
    if let Some(answer) = answer_in_a_check("open a folder") {
        return answer;
    }
    // SAFETY: as for the file dialog above.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        show(&dialog, owner)?;
        item_path(&dialog.GetResult().ok()?)
    }
}

/// The system's dialog for saving a file under a new name, whose field for the
/// type says `every_file`; `None` when it is cancelled.
pub(crate) fn choose_file_to_save(
    owner: HWND,
    suggested: &Path,
    every_file: &str,
) -> Option<PathBuf> {
    if let Some(answer) = answer_in_a_check(&format!("save {}", suggested.display())) {
        return answer;
    }
    let dialog = save_dialog(suggested, every_file)?;
    // SAFETY: as for opening.
    unsafe {
        show(&dialog, owner)?;
        item_path(&dialog.GetResult().ok()?)
    }
}

/// That dialog, not shown yet, with the name of `suggested` and in its
/// folder. Its one type of files is `every_file`, so that it adds no ending to
/// a name.
fn save_dialog(suggested: &Path, every_file: &str) -> Option<IFileSaveDialog> {
    let name = wide(suggested.file_name()?);
    let folder = suggested.parent().map(wide);
    let every_file = wide(every_file);
    let types = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(every_file.as_ptr()),
        pszSpec: w!("*.*"),
    }];
    // SAFETY: as for opening; the texts live for the calls, which copy them.
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)
            .ok()?;
        dialog.SetFileTypes(&types).ok()?;
        dialog.SetFileName(PCWSTR(name.as_ptr())).ok()?;
        // Without one that is there, the dialog starts where it was last.
        let folder = folder.and_then(|folder| {
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(folder.as_ptr()), None).ok()
        });
        if let Some(folder) = folder {
            let _ = dialog.SetFolder(&folder);
        }
        Some(dialog)
    }
}

/// A message in a box over a window.
struct Shown<'a> {
    owner: HWND,
    /// Its first paragraph is the headline.
    message: &'a str,
    /// The buttons with their words, from the left; without one there is the OK of
    /// Windows.
    buttons: &'a [(MESSAGEBOX_RESULT, &'a str)],
    /// The one that Enter presses.
    usual: MESSAGEBOX_RESULT,
    /// The icon, of the two kinds of box the system has, or none.
    icon: Option<(PCWSTR, MESSAGEBOX_STYLE)>,
}

/// How the system shows a box whose buttons have words of their own.
type ShowTask =
    unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;

/// That function. It is in the common controls of version 6, which the manifest of the
/// program asks for, and is looked for with the first box, so that no start of the
/// editor waits for that library.
fn show_task() -> Option<ShowTask> {
    // SAFETY: a library of the system, from the folder of the system; the function has
    // this signature in every version that has it.
    unsafe {
        let library =
            LoadLibraryExW(w!("comctl32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let function = GetProcAddress(library, s!("TaskDialogIndirect"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            ShowTask,
        >(function))
    }
}

/// `text`, in which words of more than `longest` characters go on in a new line, behind
/// a separator of a path where there is one, or else behind a point, as in the name of a
/// server. The box would leave out the middle of a path that is wider than itself, but
/// what the user agrees to has to be there in full.
fn with_breaks(text: &str, longest: usize) -> String {
    let mut broken = String::with_capacity(text.len());
    // How many characters the word has since the last break, and the last separator and
    // the last point in it: how many characters end with each, and where in `broken`.
    let mut count = 0;
    let mut places = [None::<(usize, usize)>; 2];
    for character in text.chars() {
        if character.is_whitespace() {
            (count, places) = (0, [None; 2]);
            broken.push(character);
            continue;
        }
        if count == longest {
            let [separator, point] = places;
            let end = (count, broken.len());
            let (before, at) = separator.or(point).unwrap_or(end);
            broken.insert(at, '\n');
            count -= before;
            // What stands behind the break is a place for the next one.
            let next =
                |(own, place): (usize, usize)| (place > at).then(|| (own - before, place + 1));
            places = places.map(|place| place.and_then(next));
        }
        broken.push(character);
        count += 1;
        let place = Some((count, broken.len()));
        match character {
            '\\' | '/' => places[0] = place,
            '.' => places[1] = place,
            _ => {}
        }
    }
    broken
}

impl Shown<'_> {
    /// Shows the box and returns the button pressed; in a check `answer` at once.
    fn show(&self, answer: MESSAGEBOX_RESULT) -> MESSAGEBOX_RESULT {
        if quiet() {
            bracefly_core::report!("{}", self.message);
            return answer;
        }
        let _modal = Modal::over(self.owner);
        self.as_task().unwrap_or_else(|| self.as_message())
    }

    /// The box with its own words on the buttons; `None` where the system has none.
    fn as_task(&self) -> Option<MESSAGEBOX_RESULT> {
        let show = show_task()?;
        let (headline, more) = ui::headline(self.message);
        let (headline, more) = (wide(with_breaks(headline, 40)), wide(with_breaks(more, 64)));
        // An ampersand would underline the letter behind it.
        let words = self.buttons.iter().map(|(_, own)| own.replace('&', "&&"));
        let words: Vec<Vec<u16>> = words.map(wide).collect();
        let ids = self.buttons.iter().map(|(id, _)| id.0);
        let button = |(id, words): (i32, &Vec<u16>)| TASKDIALOG_BUTTON {
            nButtonID: id,
            pszButtonText: PCWSTR(words.as_ptr()),
        };
        let buttons: Vec<TASKDIALOG_BUTTON> = ids.zip(&words).map(button).collect();
        #[expect(clippy::cast_possible_truncation, reason = "a few buttons")]
        let count = buttons.len() as u32;
        let icon = self.icon.map_or(PCWSTR::null(), |(icon, _)| icon);
        let mut config = TASKDIALOGCONFIG {
            cbSize: size::<TASKDIALOGCONFIG>(),
            hwndParent: self.owner,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION
                | TDF_POSITION_RELATIVE_TO_WINDOW
                | TDF_SIZE_TO_CONTENT,
            pszWindowTitle: w!("Bracefly"),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: icon },
            pszMainInstruction: PCWSTR(headline.as_ptr()),
            pszContent: PCWSTR(more.as_ptr()),
            cButtons: count,
            pButtons: buttons.as_ptr(),
            nDefaultButton: self.usual.0,
            ..TASKDIALOGCONFIG::default()
        };
        if buttons.is_empty() {
            config.dwCommonButtons = TDCBF_OK_BUTTON;
        }
        let mut pressed = 0;
        let nothing = std::ptr::null_mut();
        // SAFETY: the texts and the buttons live for the call, which waits for the end
        // of the box.
        let shown = unsafe { show(&raw const config, &raw mut pressed, nothing, nothing.cast()) };
        shown.is_ok().then_some(MESSAGEBOX_RESULT(pressed))
    }

    /// The box with the words of Windows on its buttons.
    fn as_message(&self) -> MESSAGEBOX_RESULT {
        let mut style = match self.buttons.len() {
            0 | 1 => MB_OK,
            2 => MB_OKCANCEL,
            _ => MB_YESNOCANCEL,
        };
        if self.buttons.len() == 2 && self.usual == IDCANCEL {
            style |= MB_DEFBUTTON2;
        }
        style |= self.icon.map_or(MB_OK, |(_, icon)| icon);
        message_box(self.owner, self.message, style)
    }
}

/// Shows `message` in the simplest box of the system, of `style`.
fn message_box(owner: HWND, message: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let text = wide(message);
    // SAFETY: the text lives for the call.
    unsafe { MessageBoxW(Some(owner), PCWSTR(text.as_ptr()), w!("Bracefly"), style) }
}

/// Asks `question` before a file with unsaved changes is closed.
pub(crate) fn ask_to_save(owner: HWND, question: &SaveQuestion) -> SaveChoice {
    let shown = Shown {
        owner,
        message: &format!("{}\n\n{}", question.text, question.warning),
        buttons: &[
            (IDYES, &question.save),
            (IDNO, &question.discard),
            (IDCANCEL, &question.cancel),
        ],
        usual: IDYES,
        icon: Some((TD_WARNING_ICON, MB_ICONWARNING)),
    };
    match shown.show(IDCANCEL) {
        IDYES => SaveChoice::Save,
        IDNO => SaveChoice::Discard,
        _ => SaveChoice::Cancel,
    }
}

/// Asks `question`, to which the button `yes` agrees; whether the user did. `with_care`
/// Enter presses the other one.
pub(crate) fn confirm(
    owner: HWND,
    question: &str,
    (yes, no): (&str, &str),
    with_care: bool,
) -> bool {
    let shown = Shown {
        owner,
        message: question,
        buttons: &[(IDOK, yes), (IDCANCEL, no)],
        usual: if with_care { IDCANCEL } else { IDOK },
        icon: with_care.then_some((TD_WARNING_ICON, MB_ICONWARNING)),
    };
    shown.show(IDOK) == IDOK
}

/// Shows `message` in a box with an OK button, for what went well.
pub(crate) fn show_info(owner: HWND, message: &str) {
    tell(owner, message, (TD_INFORMATION_ICON, MB_ICONINFORMATION));
}

/// Shows an error message.
pub(crate) fn show_error(owner: HWND, message: &str) {
    tell(owner, message, (TD_ERROR_ICON, MB_ICONERROR));
}

/// Shows `message` with `icon` and an OK button.
fn tell(owner: HWND, message: &str, icon: (PCWSTR, MESSAGEBOX_STYLE)) {
    let shown = Shown {
        owner,
        message,
        buttons: &[],
        usual: IDOK,
        icon: Some(icon),
    };
    shown.show(IDOK);
}

/// Shows `message` after an error of the editor itself, before that ends. A
/// box hands messages to every window of its thread while it is open, and
/// the error can have come up in the middle of one: so it is on a thread of
/// its own, and it is the simplest box there is.
pub fn show_last_message(message: &str) {
    if quiet() {
        return bracefly_core::report!("{message}");
    }
    let message = message.to_owned();
    let style = MB_OK | MB_ICONERROR | MB_SETFOREGROUND;
    let box_thread = std::thread::spawn(move || message_box(HWND::default(), &message, style));
    let _ = box_thread.join();
}

#[cfg(test)]
mod tests {
    use super::{COMDLG_FILTERSPEC, item_path, save_dialog, w, with_breaks};
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };

    #[test]
    fn a_long_word_goes_on_in_the_next_line() {
        for (text, broken) in [
            ("one two", "one two"),
            ("12345678", "12345678"),
            ("123456789", "12345678\n9"),
            ("a 12345678 b", "a 12345678 b"),
            // A path breaks behind its last folder that has room.
            ("C:\\ab\\cdef\\g", "C:\\ab\\\ncdef\\g"),
            ("x /ab/cd/efgh/i", "x /ab/cd/\nefgh/i"),
            ("/1234567890/ab", "/\n12345678\n90/ab"),
            // The name of a server breaks behind a point, a path only without a separator.
            ("ab.cdef.ghi.k", "ab.cdef.\nghi.k"),
            ("/ab.cd.efgh", "/\nab.cd.\nefgh"),
            ("ab/c.defghi", "ab/\nc.defghi"),
            (
                "\u{E4}\u{F6}\u{FC}\u{E4}\u{F6}\u{FC}\u{E4}\u{F6}\u{FC}",
                "\u{E4}\u{F6}\u{FC}\u{E4}\u{F6}\u{FC}\u{E4}\u{F6}\n\u{FC}",
            ),
            // A break that is there counts like a blank.
            ("12345\n6789012", "12345\n6789012"),
        ] {
            assert_eq!(with_breaks(text, 8), broken, "{text}");
        }
    }

    /// The dialog is made and asked, and never shown.
    #[test]
    fn saving_starts_with_the_name_the_folder_and_a_type_for_every_file() {
        // SAFETY: COM of this thread, for the objects made below, which are
        // gone before it ends.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .expect("COM");
        let folder = std::env::temp_dir()
            .canonicalize()
            .expect("the folder for temporary files");
        // The shell writes paths without the prefix of the final one.
        let folder = folder.to_string_lossy().replace("\\\\?\\", "");
        let folder = std::path::Path::new(&folder);
        {
            let suggested = folder.join("Gr\u{FC}sse.txt");
            let dialog = save_dialog(&suggested, "All Files").expect("a dialog");
            // SAFETY: calls of a live object; the name is freed after it was
            // read.
            let (item, name) = unsafe {
                let name = dialog.GetFileName().expect("the name");
                let text = name.to_string().expect("UTF-16");
                CoTaskMemFree(Some(name.0.cast_const().cast()));
                (dialog.GetFolder().expect("the folder"), text)
            };
            assert_eq!(name, "Gr\u{FC}sse.txt");
            // A dialog takes its types once, so it has some.
            let types = [COMDLG_FILTERSPEC {
                pszName: w!("Others"),
                pszSpec: w!("*.*"),
            }];
            // SAFETY: as above.
            assert!(unsafe { dialog.SetFileTypes(&types) }.is_err());
            let shown = item_path(&item).expect("a path");
            assert_eq!(shown.canonicalize().ok(), folder.canonicalize().ok());
            // A folder that is not there does not keep the dialog away.
            let nowhere = folder.join("bracefly-none").join("a.txt");
            assert!(save_dialog(&nowhere, "All Files").is_some());
        }
        // SAFETY: as begun above.
        unsafe { CoUninitialize() };
    }
}
