//! Files, pipes, the registry, and who may use them.

use super::*;

handles! { HKEY PSECURITY_DESCRIPTOR PSID }

constants! {
    HKEY {
        HKEY_CURRENT_USER = HKEY(without_provenance_mut(0xFFFF_FFFF_8000_0001)),
        HKEY_LOCAL_MACHINE = HKEY(without_provenance_mut(0xFFFF_FFFF_8000_0002)),
    }
    u32 {
        PIPE_UNLIMITED_INSTANCES = 255,
        SDDL_REVISION_1 = 1,
    }
}

numbers! {
    FILE_ACCESS_RIGHTS(u32) {
        FILE_LIST_DIRECTORY = 1,
    }
    FILE_CREATION_DISPOSITION(u32) {
        CREATE_NEW = 0x01,
        OPEN_EXISTING = 3,
    }
    MOVE_FILE_FLAGS(u32) {
        MOVEFILE_WRITE_THROUGH = 8,
    }
    REG_OPEN_CREATE_OPTIONS(u32) {
        REG_OPTION_NON_VOLATILE = 0,
    }
    REG_ROUTINE_FLAGS(u32) {
        RRF_RT_REG_DWORD = 0x10,
        RRF_RT_REG_SZ = 0x02,
    }
    REG_VALUE_TYPE(u32) {
        REG_EXPAND_SZ = 2,
        REG_SZ = 1,
    }
    REPLACE_FILE_FLAGS(u32) {}
    SE_OBJECT_TYPE(i32) {
        SE_KERNEL_OBJECT = 6,
    }
    TOKEN_ACCESS_MASK(u32) {
        TOKEN_QUERY = 8,
    }
    TOKEN_INFORMATION_CLASS(i32) {
        TokenElevation = 20,
        TokenOwner = 4,
        TokenUser = 1,
    }
}

flags! {
    FILE_FLAGS_AND_ATTRIBUTES(u32) {
        FILE_ATTRIBUTE_NORMAL = 0x80,
        FILE_FLAG_BACKUP_SEMANTICS = 0x0200_0000,
        FILE_FLAG_FIRST_PIPE_INSTANCE = 0x0008_0000,
        FILE_FLAG_OPEN_REPARSE_POINT = 0x0020_0000,
        FILE_FLAG_OVERLAPPED = 0x4000_0000,
        PIPE_ACCESS_DUPLEX = 3,
        SECURITY_IDENTIFICATION = 0x0001_0000,
        SECURITY_SQOS_PRESENT = 0x0010_0000,
    }
    FILE_NOTIFY_CHANGE(u32) {
        FILE_NOTIFY_CHANGE_ATTRIBUTES = 4,
        FILE_NOTIFY_CHANGE_DIR_NAME = 2,
        FILE_NOTIFY_CHANGE_FILE_NAME = 1,
        FILE_NOTIFY_CHANGE_LAST_WRITE = 16,
        FILE_NOTIFY_CHANGE_SIZE = 8,
    }
    FILE_SHARE_MODE(u32) {
        FILE_SHARE_DELETE = 4,
        FILE_SHARE_NONE = 0,
        FILE_SHARE_READ = 1,
        FILE_SHARE_WRITE = 2,
    }
    NAMED_PIPE_MODE(u32) {
        PIPE_READMODE_BYTE = 0,
        PIPE_REJECT_REMOTE_CLIENTS = 8,
        PIPE_TYPE_BYTE = 0,
        PIPE_WAIT = 0,
    }
    OBJECT_SECURITY_INFORMATION(u32) {
        OWNER_SECURITY_INFORMATION = 1,
    }
    REG_SAM_FLAGS(u32) {
        KEY_READ = 0x0002_0019,
        KEY_WRITE = 0x0002_0006,
    }
}

structures! {
    SECURITY_ATTRIBUTES {
        nLength: u32,
        lpSecurityDescriptor: *mut c_void,
        bInheritHandle: BOOL,
    }
    TOKEN_ELEVATION {
        TokenIsElevated: u32,
    }
    FILE_NOTIFY_INFORMATION {
        NextEntryOffset: u32,
        Action: u32,
        FileNameLength: u32,
        FileName: [u16; 1],
    }
    OVERLAPPED {
        Internal: usize,
        InternalHigh: usize,
        Offset: u32,
        OffsetHigh: u32,
        hEvent: HANDLE,
    }
}

functions! {
    "kernel32.dll" {
        fn CancelIoEx(
            file: HANDLE, overlapped: Option<*const OVERLAPPED>,
        ) -> BOOL as Result<()>;
        fn ConnectNamedPipe(
            pipe: HANDLE, overlapped: Option<*mut OVERLAPPED>,
        ) -> BOOL as Result<()>;
        fn CreateFileW(
            name: PCWSTR, access: u32, sharing: FILE_SHARE_MODE,
            security: Option<*const SECURITY_ATTRIBUTES>,
            disposition: FILE_CREATION_DISPOSITION, flags: FILE_FLAGS_AND_ATTRIBUTES,
            template: Option<HANDLE>,
        ) -> HANDLE as Result<HANDLE>;
        fn CreateNamedPipeW(
            name: PCWSTR, flags: FILE_FLAGS_AND_ATTRIBUTES, mode: NAMED_PIPE_MODE, most: u32,
            output: u32, input: u32, milliseconds: u32,
            security: Option<*const SECURITY_ATTRIBUTES>,
        ) -> HANDLE;
        fn CreatePipe(
            read: *mut HANDLE, write: *mut HANDLE, security: Option<*const SECURITY_ATTRIBUTES>,
            size: u32,
        ) -> BOOL as Result<()>;
        fn GetNamedPipeServerProcessId(pipe: HANDLE, process: *mut u32) -> BOOL as Result<()>;
        fn GetOverlappedResult(
            file: HANDLE, overlapped: *const OVERLAPPED, moved: *mut u32, waits: bool,
        ) -> BOOL as Result<()>;
        fn MoveFileExW(from: PCWSTR, to: PCWSTR, flags: MOVE_FILE_FLAGS) -> BOOL as Result<()>;
        fn ReadDirectoryChangesW(
            folder: HANDLE, buffer: *mut c_void, size: u32, is_deep: bool,
            what: FILE_NOTIFY_CHANGE, returned: Option<*mut u32>,
            overlapped: Option<*mut OVERLAPPED>, function: Option<*const c_void>,
        ) -> BOOL as Result<()>;
        fn ReadFile(
            file: HANDLE, buffer: &mut [u8], read: Option<*mut u32>,
            overlapped: Option<*mut OVERLAPPED>,
        ) as (
            file => HANDLE, buffer.as_mut_ptr() => *mut u8, count(buffer) => u32,
            read.pass() => *mut u32, overlapped.pass() => *mut OVERLAPPED,
        ) -> BOOL as Result<()>;
        fn ReplaceFileW(
            replaced: PCWSTR, replacement: PCWSTR, backup: PCWSTR, flags: REPLACE_FILE_FLAGS,
            exclude: Option<*const c_void>, reserved: Option<*const c_void>,
        ) -> BOOL as Result<()>;
        fn WaitNamedPipeW(name: PCWSTR, milliseconds: u32) -> BOOL;
        fn WriteFile(
            file: HANDLE, bytes: &[u8], written: Option<*mut u32>,
            overlapped: Option<*mut OVERLAPPED>,
        ) as (
            file => HANDLE, bytes.as_ptr() => *const u8, count(bytes) => u32,
            written.pass() => *mut u32, overlapped.pass() => *mut OVERLAPPED,
        ) -> BOOL as Result<()>;
    }
    "advapi32.dll" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: PCWSTR, revision: u32, descriptor: *mut PSECURITY_DESCRIPTOR,
            size: Option<*mut u32>,
        ) -> BOOL as Result<()>;
        fn EqualSid(first: PSID, second: PSID) -> BOOL as Result<()>;
        fn GetSecurityInfo(
            handle: HANDLE, kind: SE_OBJECT_TYPE, parts: OBJECT_SECURITY_INFORMATION,
            owner: Option<*mut PSID>, group: Option<*mut PSID>,
            rights: Option<*mut *mut c_void>, audited: Option<*mut *mut c_void>,
            descriptor: Option<*mut PSECURITY_DESCRIPTOR>,
        ) -> WIN32_ERROR;
        fn GetTokenInformation(
            token: HANDLE, what: TOKEN_INFORMATION_CLASS, value: Option<*mut c_void>, size: u32,
            needed: *mut u32,
        ) -> BOOL as Result<()>;
        fn OpenProcessToken(
            process: HANDLE, access: TOKEN_ACCESS_MASK, token: *mut HANDLE,
        ) -> BOOL as Result<()>;
        fn RegCloseKey(key: HKEY) -> WIN32_ERROR;
        fn RegCreateKeyExW(
            key: HKEY, path: PCWSTR, reserved: Option<u32>, class: PCWSTR,
            options: REG_OPEN_CREATE_OPTIONS, access: REG_SAM_FLAGS,
            security: Option<*const SECURITY_ATTRIBUTES>, made: *mut HKEY,
            disposition: Option<*mut u32>,
        ) -> WIN32_ERROR;
        fn RegDeleteKeyValueW(key: HKEY, path: PCWSTR, name: PCWSTR) -> WIN32_ERROR;
        fn RegDeleteKeyW(key: HKEY, path: PCWSTR) -> WIN32_ERROR;
        fn RegDeleteTreeW(key: HKEY, path: PCWSTR) -> WIN32_ERROR;
        fn RegEnumKeyExW(
            key: HKEY, place: u32, name: Option<PWSTR>, length: *mut u32,
            reserved: Option<*const u32>, class: Option<PWSTR>, class_length: Option<*mut u32>,
            written: Option<*mut FILETIME>,
        ) -> WIN32_ERROR;
        fn RegEnumValueW(
            key: HKEY, place: u32, name: Option<PWSTR>, length: *mut u32,
            reserved: Option<*const u32>, kind: Option<*mut u32>, data: Option<*mut u8>,
            size: Option<*mut u32>,
        ) -> WIN32_ERROR;
        fn RegGetValueW(
            key: HKEY, path: PCWSTR, name: PCWSTR, flags: REG_ROUTINE_FLAGS,
            kind: Option<*mut REG_VALUE_TYPE>, data: Option<*mut c_void>,
            size: Option<*mut u32>,
        ) -> WIN32_ERROR;
        fn RegOpenKeyExW(
            key: HKEY, path: PCWSTR, options: Option<u32>, access: REG_SAM_FLAGS,
            opened: *mut HKEY,
        ) -> WIN32_ERROR;
        fn RegQueryInfoKeyW(
            key: HKEY, class: Option<PWSTR>, class_length: Option<*mut u32>,
            reserved: Option<*const u32>, keys: Option<*mut u32>, longest_key: Option<*mut u32>,
            longest_class: Option<*mut u32>, values: Option<*mut u32>,
            longest_name: Option<*mut u32>, longest_value: Option<*mut u32>,
            descriptor: Option<*mut u32>, written: Option<*mut FILETIME>,
        ) -> WIN32_ERROR;
        fn RegQueryValueExW(
            key: HKEY, name: PCWSTR, reserved: Option<*const u32>,
            kind: Option<*mut REG_VALUE_TYPE>, data: Option<*mut u8>, size: Option<*mut u32>,
        ) -> WIN32_ERROR;
        fn RegSetValueExW(
            key: HKEY, name: PCWSTR, reserved: Option<u32>, kind: REG_VALUE_TYPE, data: &[u8],
        ) as (
            key => HKEY, name => PCWSTR, reserved.pass() => u32, kind => REG_VALUE_TYPE,
            data.as_ptr() => *const u8, count(data) => u32,
        ) -> WIN32_ERROR;
    }
}
