//! Requests over HTTP, who has a connection, and the checks of a signature.

use super::*;

handles! { BCRYPT_ALG_HANDLE BCRYPT_KEY_HANDLE }

constants! {
    BCRYPT_ALG_HANDLE {
        BCRYPT_ECDSA_P256_ALG_HANDLE = BCRYPT_ALG_HANDLE(without_provenance_mut(0x02E1)),
        BCRYPT_SHA256_ALG_HANDLE = BCRYPT_ALG_HANDLE(without_provenance_mut(0x41)),
    }
    PCWSTR {
        BCRYPT_ECCPUBLIC_BLOB = w!("ECCPUBLICBLOB"),
    }
    u32 {
        BCRYPT_ECDSA_PUBLIC_P256_MAGIC = 0x3153_4345,
        ERROR_WINHTTP_CANNOT_CONNECT = 12_029,
        ERROR_WINHTTP_CONNECTION_ERROR = 12_030,
        ERROR_WINHTTP_NAME_NOT_RESOLVED = 12_007,
        ERROR_WINHTTP_SECURE_CHANNEL_ERROR = 12_157,
        ERROR_WINHTTP_SECURE_FAILURE = 12_175,
        ERROR_WINHTTP_TIMEOUT = 12_002,
        WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH = 2,
        WINHTTP_DISABLE_COOKIES = 1,
        WINHTTP_DISABLE_REDIRECTS = 2,
        WINHTTP_ENABLE_SSL_REVOCATION = 1,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 = 0x0800,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3 = 0x2000,
        WINHTTP_OPTION_AUTOLOGON_POLICY = 77,
        WINHTTP_OPTION_DISABLE_FEATURE = 63,
        WINHTTP_OPTION_ENABLE_FEATURE = 79,
        WINHTTP_OPTION_IGNORE_CERT_REVOCATION_OFFLINE = 155,
        WINHTTP_OPTION_SECURE_PROTOCOLS = 84,
        WINHTTP_QUERY_FLAG_NUMBER = 0x2000_0000,
        WINHTTP_QUERY_STATUS_CODE = 19,
    }
}

numbers! {
    WINHTTP_OPEN_REQUEST_FLAGS(u32) {
        WINHTTP_FLAG_SECURE = 0x0080_0000,
    }
    BCRYPT_FLAGS(u32) {}
    ADDRESS_FAMILY(u16) {
        AF_INET = 2,
    }
    WINHTTP_ACCESS_TYPE(u32) {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY = 4,
    }
    TCP_TABLE_CLASS(i32) {
        TCP_TABLE_OWNER_PID_CONNECTIONS = 4,
    }
}

structures! {
    MIB_TCPROW_OWNER_PID {
        dwState: u32,
        dwLocalAddr: u32,
        dwLocalPort: u32,
        dwRemoteAddr: u32,
        dwRemotePort: u32,
        dwOwningPid: u32,
    }
    BCRYPT_ECCKEY_BLOB {
        dwMagic: u32,
        cbKey: u32,
    }
}

functions! {
    "winhttp.dll" {
        fn WinHttpCloseHandle(handle: *mut c_void) -> BOOL as Result<()>;
        fn WinHttpConnect(
            session: *mut c_void, server: PCWSTR, port: u16, reserved: u32,
        ) -> *mut c_void;
        fn WinHttpOpen(
            agent: PCWSTR, access: WINHTTP_ACCESS_TYPE, proxy: PCWSTR, bypass: PCWSTR,
            flags: u32,
        ) -> *mut c_void;
        fn WinHttpOpenRequest(
            connection: *mut c_void, method: PCWSTR, path: PCWSTR, version: PCWSTR,
            referrer: PCWSTR, accepts: *const PCWSTR, flags: WINHTTP_OPEN_REQUEST_FLAGS,
        ) -> *mut c_void;
        fn WinHttpQueryHeaders(
            request: *mut c_void, what: u32, name: PCWSTR, value: Option<*mut c_void>,
            size: *mut u32, index: *mut u32,
        ) -> BOOL as Result<()>;
        fn WinHttpReadData(
            request: *mut c_void, buffer: *mut c_void, size: u32, read: *mut u32,
        ) -> BOOL as Result<()>;
        fn WinHttpReceiveResponse(
            request: *mut c_void, reserved: *mut c_void,
        ) -> BOOL as Result<()>;
        fn WinHttpSendRequest(
            request: *mut c_void, headers: Option<&[u16]>, data: Option<*const c_void>,
            size: u32, whole: u32, own: usize,
        ) as (
            request => *mut c_void, headers.map_or(null(), <[u16]>::as_ptr) => *const u16,
            headers.map_or(0, count) => u32, data.pass() => *const c_void, size => u32,
            whole => u32, own => usize,
        ) -> BOOL as Result<()>;
        fn WinHttpSetOption(handle: *const c_void, option: u32, value: &[u8])
            as (
                handle => *const c_void, option => u32, value.as_ptr() => *const u8,
                count(value) => u32,
            ) -> BOOL as Result<()>;
        fn WinHttpSetTimeouts(
            handle: *mut c_void, resolve: i32, connect: i32, send: i32, receive: i32,
        ) -> BOOL as Result<()>;
    }
    "iphlpapi.dll" {
        fn GetExtendedTcpTable(
            table: Option<*mut c_void>, size: *mut u32, is_sorted: bool, family: u32,
            class: TCP_TABLE_CLASS, reserved: u32,
        ) -> u32;
    }
    "bcrypt.dll" {
        fn BCryptDestroyKey(key: BCRYPT_KEY_HANDLE) -> NTSTATUS;
        fn BCryptHash(algorithm: BCRYPT_ALG_HANDLE, bytes: &[u8], hash: &mut [u8])
            as (
                algorithm => BCRYPT_ALG_HANDLE, null() => *const u8, 0 => u32,
                bytes.as_ptr() => *const u8, count(bytes) => u32, hash.as_mut_ptr() => *mut u8,
                count(hash) => u32,
            ) -> NTSTATUS;
        fn BCryptImportKeyPair(
            algorithm: BCRYPT_ALG_HANDLE, wrapped: Option<BCRYPT_KEY_HANDLE>, kind: PCWSTR,
            key: *mut BCRYPT_KEY_HANDLE, bytes: &[u8], flags: u32,
        ) as (
            algorithm => BCRYPT_ALG_HANDLE, wrapped.pass() => BCRYPT_KEY_HANDLE, kind => PCWSTR,
            key => *mut BCRYPT_KEY_HANDLE, bytes.as_ptr() => *const u8, count(bytes) => u32,
            flags => u32,
        ) -> NTSTATUS;
        fn BCryptVerifySignature(
            key: BCRYPT_KEY_HANDLE, padding: Option<*const c_void>, hash: &[u8],
            signature: &[u8], flags: BCRYPT_FLAGS,
        ) as (
            key => BCRYPT_KEY_HANDLE, padding.pass() => *const c_void,
            hash.as_ptr() => *const u8, count(hash) => u32, signature.as_ptr() => *const u8,
            count(signature) => u32, flags => BCRYPT_FLAGS,
        ) -> NTSTATUS;
    }
}
