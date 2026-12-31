//! Processes and their consoles, libraries, memory, time, and what the system is.

use super::*;

handles! { HGLOBAL HLOCAL LPPROC_THREAD_ATTRIBUTE_LIST }

callbacks! {
    FARPROC() -> isize;
    PHANDLER_ROUTINE(u32) -> BOOL;
}

constants! {
    u32 {
        ATTACH_PARENT_PROCESS = 0xFFFF_FFFF,
        INFINITE = 0xFFFF_FFFF,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST = 0x0002_0002,
        PROC_THREAD_ATTRIBUTE_JOB_LIST = 0x0002_000D,
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE = 0x0002_0016,
    }
}

numbers! {
    CREATE_TOOLHELP_SNAPSHOT_FLAGS(u32) {
        TH32CS_SNAPPROCESS = 2,
    }
    GLOBAL_ALLOC_FLAGS(u32) {
        GMEM_MOVEABLE = 2,
    }
    HPCON(isize) {}
    JOBOBJECTINFOCLASS(i32) {
        JobObjectExtendedLimitInformation = 9,
    }
    JOB_OBJECT_LIMIT(u32) {
        JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x0800,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000,
    }
    LOAD_LIBRARY_FLAGS(u32) {
        LOAD_LIBRARY_SEARCH_SYSTEM32 = 0x0800,
    }
    PAGE_PROTECTION_FLAGS(u32) {
        PAGE_READWRITE = 4,
    }
    PROCESS_ACCESS_RIGHTS(u32) {
        PROCESS_QUERY_LIMITED_INFORMATION = 0x1000,
    }
    STARTUPINFOW_FLAGS(u32) {
        STARTF_USESTDHANDLES = 0x0100,
    }
    STD_HANDLE(u32) {
        STD_ERROR_HANDLE = 0xFFFF_FFF4,
        STD_OUTPUT_HANDLE = 0xFFFF_FFF5,
    }
    VIRTUAL_FREE_TYPE(u32) {
        MEM_RELEASE = 0x8000,
    }
}

flags! {
    PROCESS_CREATION_FLAGS(u32) {
        CREATE_NEW_PROCESS_GROUP = 0x0200,
        CREATE_NO_WINDOW = 0x0800_0000,
        CREATE_UNICODE_ENVIRONMENT = 0x0400,
        DETACHED_PROCESS = 0x08,
        EXTENDED_STARTUPINFO_PRESENT = 0x0008_0000,
    }
    VIRTUAL_ALLOCATION_TYPE(u32) {
        MEM_COMMIT = 0x1000,
        MEM_RESERVE = 0x2000,
    }
}

structures! {
    COORD {
        X: i16,
        Y: i16,
    }
    PROCESSENTRY32W {
        dwSize: u32,
        cntUsage: u32,
        th32ProcessID: u32,
        th32DefaultHeapID: usize,
        th32ModuleID: u32,
        cntThreads: u32,
        th32ParentProcessID: u32,
        pcPriClassBase: i32,
        dwFlags: u32,
        szExeFile: [u16; 260],
    }
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION,
        IoInfo: IO_COUNTERS,
        ProcessMemoryLimit: usize,
        JobMemoryLimit: usize,
        PeakProcessMemoryUsed: usize,
        PeakJobMemoryUsed: usize,
    }
    PROCESS_MEMORY_COUNTERS {
        cb: u32,
        PageFaultCount: u32,
        PeakWorkingSetSize: usize,
        WorkingSetSize: usize,
        QuotaPeakPagedPoolUsage: usize,
        QuotaPagedPoolUsage: usize,
        QuotaPeakNonPagedPoolUsage: usize,
        QuotaNonPagedPoolUsage: usize,
        PagefileUsage: usize,
        PeakPagefileUsage: usize,
    }
    MEMORYSTATUSEX {
        dwLength: u32,
        dwMemoryLoad: u32,
        ullTotalPhys: u64,
        ullAvailPhys: u64,
        ullTotalPageFile: u64,
        ullAvailPageFile: u64,
        ullTotalVirtual: u64,
        ullAvailVirtual: u64,
        ullAvailExtendedVirtual: u64,
    }
    OSVERSIONINFOW {
        dwOSVersionInfoSize: u32,
        dwMajorVersion: u32,
        dwMinorVersion: u32,
        dwBuildNumber: u32,
        dwPlatformId: u32,
        szCSDVersion: [u16; 128],
    }
    PROCESS_INFORMATION {
        hProcess: HANDLE,
        hThread: HANDLE,
        dwProcessId: u32,
        dwThreadId: u32,
    }
    STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW,
        lpAttributeList: LPPROC_THREAD_ATTRIBUTE_LIST,
    }
    STARTUPINFOW {
        cb: u32,
        lpReserved: PWSTR,
        lpDesktop: PWSTR,
        lpTitle: PWSTR,
        dwX: u32,
        dwY: u32,
        dwXSize: u32,
        dwYSize: u32,
        dwXCountChars: u32,
        dwYCountChars: u32,
        dwFillAttribute: u32,
        dwFlags: STARTUPINFOW_FLAGS,
        wShowWindow: u16,
        cbReserved2: u16,
        lpReserved2: *mut u8,
        hStdInput: HANDLE,
        hStdOutput: HANDLE,
        hStdError: HANDLE,
    }
    IO_COUNTERS {
        ReadOperationCount: u64,
        WriteOperationCount: u64,
        OtherOperationCount: u64,
        ReadTransferCount: u64,
        WriteTransferCount: u64,
        OtherTransferCount: u64,
    }
    JOBOBJECT_BASIC_LIMIT_INFORMATION {
        PerProcessUserTimeLimit: i64,
        PerJobUserTimeLimit: i64,
        LimitFlags: JOB_OBJECT_LIMIT,
        MinimumWorkingSetSize: usize,
        MaximumWorkingSetSize: usize,
        ActiveProcessLimit: u32,
        Affinity: usize,
        PriorityClass: u32,
        SchedulingClass: u32,
    }
}

functions! {
    "kernel32.dll" {
        fn AttachConsole(process: u32) -> BOOL as Result<()>;
        fn CloseHandle(handle: HANDLE) -> BOOL as Result<()>;
        fn ClosePseudoConsole(console: HPCON);
        fn CreateEventW(
            security: Option<*const SECURITY_ATTRIBUTES>, resets_by_hand: bool, is_set: bool,
            name: PCWSTR,
        ) -> HANDLE as Result<HANDLE>;
        fn CreateJobObjectW(
            security: Option<*const SECURITY_ATTRIBUTES>, name: PCWSTR,
        ) -> HANDLE as Result<HANDLE>;
        fn CreateProcessW(
            program: PCWSTR, command: Option<PWSTR>,
            security: Option<*const SECURITY_ATTRIBUTES>,
            thread_security: Option<*const SECURITY_ATTRIBUTES>, inherits: bool,
            flags: PROCESS_CREATION_FLAGS, environment: Option<*const c_void>, folder: PCWSTR,
            startup: *const STARTUPINFOW, process: *mut PROCESS_INFORMATION,
        ) -> BOOL as Result<()>;
        fn CreatePseudoConsole(size: COORD, input: HANDLE, output: HANDLE, flags: u32) => HPCON;
        fn CreateToolhelp32Snapshot(
            what: CREATE_TOOLHELP_SNAPSHOT_FLAGS, process: u32,
        ) -> HANDLE as Result<HANDLE>;
        fn DeleteProcThreadAttributeList(list: LPPROC_THREAD_ATTRIBUTE_LIST);
        fn ExpandEnvironmentStringsW(text: PCWSTR, whole: &mut [u16])
            as (text => PCWSTR, whole.as_mut_ptr() => *mut u16, count(whole) => u32) -> u32;
        fn FileTimeToSystemTime(
            time: *const FILETIME, whole: *mut SYSTEMTIME,
        ) -> BOOL as Result<()>;
        fn FreeConsole() -> BOOL as Result<()>;
        fn GetConsoleProcessList(processes: &mut [u32])
            as (processes.as_mut_ptr() => *mut u32, count(processes) => u32) -> u32;
        fn GetCurrentProcess() -> HANDLE;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetExitCodeProcess(process: HANDLE, code: *mut u32) -> BOOL as Result<()>;
        fn GetModuleHandleW(name: PCWSTR) -> HMODULE as Result<HMODULE>;
        fn GetProcAddress(library: HMODULE, name: *const c_char) -> FARPROC;
        fn GetProcessTimes(
            process: HANDLE, start: *mut FILETIME, end: *mut FILETIME, system: *mut FILETIME,
            user: *mut FILETIME,
        ) -> BOOL as Result<()>;
        fn GetStdHandle(which: STD_HANDLE) -> HANDLE as Result<HANDLE>;
        fn GetSystemTimePreciseAsFileTime(time: *mut FILETIME);
        fn GetUserDefaultLocaleName(name: &mut [u16])
            as (name.as_mut_ptr() => *mut u16, count(name).cast_signed() => i32) -> i32;
        fn GetUserDefaultUILanguage() -> u16;
        fn GlobalAlloc(flags: GLOBAL_ALLOC_FLAGS, size: usize) -> HGLOBAL as Result<HGLOBAL>;
        fn GlobalFree(memory: HGLOBAL) -> HGLOBAL;
        fn GlobalLock(memory: HGLOBAL) -> *mut c_void;
        fn GlobalMemoryStatusEx(status: *mut MEMORYSTATUSEX) -> BOOL as Result<()>;
        fn GlobalSize(memory: HGLOBAL) -> usize;
        fn GlobalUnlock(memory: HGLOBAL) -> BOOL as Result<()>;
        fn InitializeProcThreadAttributeList(
            list: Option<LPPROC_THREAD_ATTRIBUTE_LIST>, count: u32, reserved: Option<u32>,
            size: *mut usize,
        ) -> BOOL as Result<()>;
        fn K32GetProcessMemoryInfo(
            process: HANDLE, counters: *mut PROCESS_MEMORY_COUNTERS, size: u32,
        ) -> BOOL;
        fn LoadLibraryExW(
            name: PCWSTR, reserved: Option<HANDLE>, flags: LOAD_LIBRARY_FLAGS,
        ) -> HMODULE as Result<HMODULE>;
        fn LocalFree(memory: Option<HLOCAL>) -> HLOCAL;
        fn OpenProcess(
            access: PROCESS_ACCESS_RIGHTS, inherits: bool, process: u32,
        ) -> HANDLE as Result<HANDLE>;
        fn Process32FirstW(
            snapshot: HANDLE, process: *mut PROCESSENTRY32W,
        ) -> BOOL as Result<()>;
        fn Process32NextW(
            snapshot: HANDLE, process: *mut PROCESSENTRY32W,
        ) -> BOOL as Result<()>;
        fn ProcessIdToSessionId(process: u32, session: *mut u32) -> BOOL as Result<()>;
        fn ResetEvent(event: HANDLE) -> BOOL as Result<()>;
        fn ResizePseudoConsole(console: HPCON, size: COORD) -> HRESULT as Result<()>;
        fn SetConsoleCtrlHandler(function: PHANDLER_ROUTINE, adds: bool) -> BOOL as Result<()>;
        fn SetDefaultDllDirectories(which: LOAD_LIBRARY_FLAGS) -> BOOL as Result<()>;
        fn SetEvent(event: HANDLE) -> BOOL as Result<()>;
        fn SetHandleInformation(
            handle: HANDLE, which: u32, flags: HANDLE_FLAGS,
        ) -> BOOL as Result<()>;
        fn SetInformationJobObject(
            job: HANDLE, what: JOBOBJECTINFOCLASS, value: *const c_void, size: u32,
        ) -> BOOL as Result<()>;
        fn SetStdHandle(which: STD_HANDLE, handle: HANDLE) -> BOOL as Result<()>;
        fn SystemTimeToFileTime(
            whole: *const SYSTEMTIME, time: *mut FILETIME,
        ) -> BOOL as Result<()>;
        fn SystemTimeToTzSpecificLocalTimeEx(
            zone: Option<*const c_void>, universal: *const SYSTEMTIME, local: *mut SYSTEMTIME,
        ) -> BOOL as Result<()>;
        fn TerminateJobObject(job: HANDLE, code: u32) -> BOOL as Result<()>;
        fn TerminateProcess(process: HANDLE, code: u32) -> BOOL as Result<()>;
        fn UpdateProcThreadAttribute(
            list: LPPROC_THREAD_ATTRIBUTE_LIST, flags: u32, what: usize,
            value: Option<*const c_void>, size: usize, before: Option<*mut c_void>,
            returned: Option<*const usize>,
        ) -> BOOL as Result<()>;
        fn VirtualAlloc(
            address: Option<*const c_void>, size: usize, kind: VIRTUAL_ALLOCATION_TYPE,
            protection: PAGE_PROTECTION_FLAGS,
        ) -> *mut c_void;
        fn VirtualFree(
            address: *mut c_void, size: usize, kind: VIRTUAL_FREE_TYPE,
        ) -> BOOL as Result<()>;
        fn WaitForMultipleObjects(
            handles: &[HANDLE], waits_for_all: bool, milliseconds: u32,
        ) as (
            count(handles) => u32, handles.as_ptr() => *const HANDLE,
            waits_for_all.pass() => BOOL, milliseconds => u32,
        ) -> WAIT_EVENT;
        fn WaitForSingleObject(handle: HANDLE, milliseconds: u32) -> WAIT_EVENT;
        fn WaitForSingleObjectEx(
            handle: HANDLE, milliseconds: u32, is_alertable: bool,
        ) -> WAIT_EVENT;
    }
    "ntdll.dll" {
        fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> NTSTATUS;
    }
}
