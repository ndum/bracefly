//! What the shell offers: its dialogs, the task dialog, files and folders, dropped files, and
//! the clipboard.

use super::*;

handles! { HDROP }

constants! {
    GUID {
        FOLDERID_Downloads = GUID::from_u128(0x374de290_123f_4565_9164_39c4925e467b),
        FOLDERID_LocalAppData = GUID::from_u128(0xf1b32785_6fba_4fcf_9d55_7b8e7f157091),
        FOLDERID_RoamingAppData = GUID::from_u128(0x3eb685db_65f9_4cf6_a03a_e3ef65729f3d),
        FileOpenDialog = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7),
        FileSaveDialog = GUID::from_u128(0xc0b4e2f3_ba21_4773_8dba_335ec946eb8b),
    }
    PCWSTR {
        TD_ERROR_ICON = PCWSTR(without_provenance(65_534)),
        TD_INFORMATION_ICON = PCWSTR(without_provenance(65_533)),
        TD_WARNING_ICON = PCWSTR(without_provenance(65_535)),
    }
    u32 {
        ABE_BOTTOM = 3,
        ABE_LEFT = 0,
        ABE_RIGHT = 2,
        ABE_TOP = 1,
        ABM_GETAUTOHIDEBAREX = 11,
        ABM_GETSTATE = 4,
        ABS_AUTOHIDE = 1,
        FO_DELETE = 3,
        SEE_MASK_FLAG_NO_UI = 0x0400,
        SEE_MASK_IDLIST = 0x04,
    }
}

numbers! {
    KNOWN_FOLDER_FLAG(i32) {
        KF_FLAG_DEFAULT = 0,
    }
    SHCNE_ID(u32) {
        SHCNE_ASSOCCHANGED = 0x0800_0000,
    }
    SHCNF_FLAGS(u32) {
        SHCNF_IDLIST = 0,
    }
    SIGDN(i32) {
        SIGDN_FILESYSPATH = -2_147_123_200,
    }
    TASKDIALOG_COMMON_BUTTON_FLAGS(i32) {
        TDCBF_OK_BUTTON = 1,
    }
}

flags! {
    FILEOPENDIALOGOPTIONS(u32) {
        FOS_FILEMUSTEXIST = 0x1000,
        FOS_FORCEFILESYSTEM = 0x40,
        FOS_OVERWRITEPROMPT = 0x02,
        FOS_PICKFOLDERS = 0x20,
    }
    FILEOPERATION_FLAGS(u32) {
        FOF_ALLOWUNDO = 0x40,
        FOF_NOERRORUI = 0x0400,
        FOF_SILENT = 0x04,
        FOF_WANTNUKEWARNING = 0x4000,
    }
    TASKDIALOG_FLAGS(i32) {
        TDF_ALLOW_DIALOG_CANCELLATION = 0x08,
        TDF_POSITION_RELATIVE_TO_WINDOW = 0x1000,
        TDF_SIZE_TO_CONTENT = 0x0100_0000,
    }
}

structures! {
    #[repr(packed)]
    TASKDIALOGCONFIG {
        cbSize: u32,
        hwndParent: HWND,
        hInstance: HINSTANCE,
        dwFlags: TASKDIALOG_FLAGS,
        dwCommonButtons: TASKDIALOG_COMMON_BUTTON_FLAGS,
        pszWindowTitle: PCWSTR,
        pszMainIcon: PCWSTR,
        pszMainInstruction: PCWSTR,
        pszContent: PCWSTR,
        cButtons: u32,
        pButtons: *const TASKDIALOG_BUTTON,
        nDefaultButton: i32,
        cRadioButtons: u32,
        pRadioButtons: *const TASKDIALOG_BUTTON,
        nDefaultRadioButton: i32,
        pszVerificationText: PCWSTR,
        pszExpandedInformation: PCWSTR,
        pszExpandedControlText: PCWSTR,
        pszCollapsedControlText: PCWSTR,
        pszFooterIcon: PCWSTR,
        pszFooter: PCWSTR,
        pfCallback: *const c_void,
        lpCallbackData: isize,
        cxWidth: u32,
    }
    #[repr(packed)]
    TASKDIALOG_BUTTON {
        nButtonID: i32,
        pszButtonText: PCWSTR,
    }
    APPBARDATA {
        cbSize: u32,
        hWnd: HWND,
        uCallbackMessage: u32,
        uEdge: u32,
        rc: RECT,
        lParam: LPARAM,
    }
    SHELLEXECUTEINFOW {
        cbSize: u32,
        fMask: u32,
        hwnd: HWND,
        lpVerb: PCWSTR,
        lpFile: PCWSTR,
        lpParameters: PCWSTR,
        lpDirectory: PCWSTR,
        nShow: i32,
        hInstApp: HINSTANCE,
        lpIDList: *mut c_void,
        lpClass: PCWSTR,
        hkeyClass: HKEY,
        dwHotKey: u32,
        hIcon: HANDLE,
        hProcess: HANDLE,
    }
    SHFILEOPSTRUCTW {
        hwnd: HWND,
        wFunc: u32,
        pFrom: PCWSTR,
        pTo: PCWSTR,
        fFlags: u16,
        fAnyOperationsAborted: BOOL,
        hNameMappings: *mut c_void,
        lpszProgressTitle: PCWSTR,
    }
    COMDLG_FILTERSPEC {
        pszName: PCWSTR,
        pszSpec: PCWSTR,
    }
}

/// The way to a thing in the shell, of which only its address is used.
pub(crate) enum ITEMIDLIST {}

interfaces! {
    IModalWindow: IUnknown = 0xb4db1657_70d7_485e_8e3e_6fcb5a5c1802 {
        3 fn Show(owner: Option<HWND>) -> HRESULT as Result<()>;
    }
    IFileDialog: IModalWindow = 0x42f85136_db7e_439c_85f1_e4075d135fc8 {
        4 fn SetFileTypes(types: &[COMDLG_FILTERSPEC])
            as (
                count(types) => u32, types.as_ptr() => *const COMDLG_FILTERSPEC,
            ) -> HRESULT as Result<()>;
        9 fn SetOptions(options: FILEOPENDIALOGOPTIONS) -> HRESULT as Result<()>;
        10 fn GetOptions() => FILEOPENDIALOGOPTIONS;
        12 fn SetFolder(folder: &IShellItem) -> HRESULT as Result<()>;
        #[cfg(test)]
        13 fn GetFolder() => IShellItem;
        15 fn SetFileName(name: PCWSTR) -> HRESULT as Result<()>;
        #[cfg(test)]
        16 fn GetFileName() => PWSTR;
        20 fn GetResult() => IShellItem;
    }
    IFileOpenDialog: IFileDialog = 0xd57c7288_d4ad_4768_be02_9d969532d960 {}
    IFileSaveDialog: IFileDialog = 0x84bccd23_5fde_4cdb_aea4_af64b83d78ab {}
    IShellItem: IUnknown = 0x43826d1e_e718_42ee_bc55_a1e261c37bfe {
        5 fn GetDisplayName(form: SIGDN) => PWSTR;
    }
}

functions! {
    "shell32.dll" {
        fn DragAcceptFiles(window: HWND, accepts: bool);
        fn DragFinish(drop: HDROP);
        fn DragQueryFileW(drop: HDROP, file: u32, name: Option<*mut u16>, room: u32) -> u32;
        fn ILCreateFromPathW(path: PCWSTR) -> *mut ITEMIDLIST;
        fn ILFree(list: Option<*const ITEMIDLIST>);
        fn SHAppBarMessage(message: u32, about: *mut APPBARDATA) -> usize;
        fn SHChangeNotify(
            event: SHCNE_ID, flags: SHCNF_FLAGS, first: Option<*const c_void>,
            second: Option<*const c_void>,
        );
        fn SHCreateItemFromParsingName(path: PCWSTR)
            as (
                path => PCWSTR, null_mut() => *mut c_void, &IShellItem::ID => *const GUID,
            ) => IShellItem;
        fn SHFileOperationW(order: *mut SHFILEOPSTRUCTW) -> i32;
        fn SHGetKnownFolderPath(
            folder: *const GUID, flags: KNOWN_FOLDER_FLAG, user: Option<HANDLE>,
        ) => PWSTR;
        fn ShellExecuteExW(order: *mut SHELLEXECUTEINFOW) -> BOOL as Result<()>;
        fn ShellExecuteW(
            owner: Option<HWND>, action: PCWSTR, file: PCWSTR, arguments: PCWSTR,
            folder: PCWSTR, how: SHOW_WINDOW_CMD,
        ) -> HINSTANCE;
    }
    "user32.dll" {
        fn CloseClipboard() -> BOOL as Result<()>;
        fn EmptyClipboard() -> BOOL as Result<()>;
        fn GetClipboardData(format: u32) -> HANDLE as Result<HANDLE>;
        fn IsClipboardFormatAvailable(format: u32) -> BOOL as Result<()>;
        fn OpenClipboard(owner: Option<HWND>) -> BOOL as Result<()>;
        fn SetClipboardData(format: u32, memory: Option<HANDLE>) -> HANDLE as Result<HANDLE>;
    }
}
