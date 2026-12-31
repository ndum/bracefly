//! Requests to a server with WinHTTP, which has the proxy and the certificates of
//! Windows. It follows where a server leads only when it is told to, sends no sign-in of
//! Windows and keeps no cookies.

use std::ffi::c_void;
use std::io::{Error, Result};
use std::time::{Duration, Instant};

use bracefly_core::system_error::SystemError;
use bracefly_core::web::{Answer, MOST, Request};

use crate::wide;
use crate::win32::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_SECURE_CHANNEL_ERROR, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
    PCWSTR, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
    WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS, WINHTTP_ENABLE_SSL_REVOCATION,
    WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_ENABLE_FEATURE, WINHTTP_OPTION_IGNORE_CERT_REVOCATION_OFFLINE,
    WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, w,
};

/// How long the name, the connection, the sending and the answer may take, in
/// milliseconds. The connection has the time in which Windows looks for the issuer of a
/// certificate that it does not know, so that the reason is told and not a silence.
const PATIENCE: [i32; 4] = [10_000, 30_000, 30_000, 30_000];
/// How long all of it may take. A server could send a byte of its answer every few
/// seconds for ever.
const ALL: Duration = Duration::from_secs(120);

/// Something that WinHTTP opened, closed at its end.
struct Handle(*mut c_void);

impl Handle {
    fn of(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err(Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// Sets the option `name` to the number `value`.
    fn set(&self, name: u32, value: u32) -> Result<()> {
        // SAFETY: the handle is open, and these options take a number of 32 bits.
        unsafe { WinHttpSetOption(self.0, name, &value.to_ne_bytes()) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is open, and nobody has it any more.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Sends `request` and waits for the answer.
///
/// # Errors
///
/// Why there is none.
pub(crate) fn ask(request: &Request) -> std::result::Result<Answer, SystemError> {
    sent(request).map_err(|error| reason(&error))
}

/// Why there is no answer. WinHTTP has numbers of its own, from 12000 on, for which the
/// system has no words.
fn reason(error: &Error) -> SystemError {
    let number = error.raw_os_error().map(i32::cast_unsigned);
    let is_one = |numbers: &[u32]| number.is_some_and(|own| numbers.contains(&own));
    if is_one(&[
        ERROR_WINHTTP_TIMEOUT,
        ERROR_WINHTTP_NAME_NOT_RESOLVED,
        ERROR_WINHTTP_CANNOT_CONNECT,
        ERROR_WINHTTP_CONNECTION_ERROR,
    ]) {
        SystemError::Unreachable
    } else if is_one(&[
        ERROR_WINHTTP_SECURE_FAILURE,
        ERROR_WINHTTP_SECURE_CHANNEL_ERROR,
    ]) {
        SystemError::Untrusted
    } else {
        let own = number.filter(|number| (12_000..13_000).contains(number));
        own.and_then(|number| i32::try_from(number).ok())
            .map_or_else(
                || SystemError::from(error),
                |number| SystemError::Other("WinHTTP".to_owned(), Some(number)),
            )
    }
}

/// Lets `set` choose the two kinds of encryption that are safe today, or the older one of
/// them alone where Windows does not have the other: Windows 10 has no TLS 1.3.
fn choose_protocols(set: impl Fn(u32) -> Result<()>) -> Result<()> {
    set(WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
        .or_else(|_| set(WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2))
}

fn sent(request: &Request) -> Result<Answer> {
    let begun = Instant::now();
    // SAFETY: a null means none. The name of the program is a header of the request.
    let session = Handle::of(unsafe {
        WinHttpOpen(
            PCWSTR::null(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    })?;
    let [name, connection, sending, answer] = PATIENCE;
    // SAFETY: the session is open.
    unsafe { WinHttpSetTimeouts(session.0, name, connection, sending, answer) }?;
    choose_protocols(|protocols| session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, protocols))?;
    let host = wide(&request.host);
    // SAFETY: the session is open, and the name lives as long as the call.
    let server =
        Handle::of(unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), request.port, 0) })?;
    let verb = if request.body.is_some() {
        w!("POST")
    } else {
        w!("GET")
    };
    let flags = if request.is_plain {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    } else {
        WINHTTP_FLAG_SECURE
    };
    let path = wide(&request.path);
    // SAFETY: the connection is open, the texts live as long as the call, and a null means
    // that the server may answer with anything.
    let sent = Handle::of(unsafe {
        WinHttpOpenRequest(
            server.0,
            verb,
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    })?;
    // Where it goes on to another server, it never goes from an encrypted connection to
    // one that is not; Windows has it so.
    let stays = if request.follows {
        0
    } else {
        WINHTTP_DISABLE_REDIRECTS
    };
    sent.set(
        WINHTTP_OPTION_DISABLE_FEATURE,
        stays | WINHTTP_DISABLE_COOKIES,
    )?;
    sent.set(
        WINHTTP_OPTION_AUTOLOGON_POLICY,
        WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
    )?;
    if !request.is_plain {
        // A certificate that was called back counts no more. Where nobody can say whether
        // it was, as in many closed networks, it does.
        sent.set(WINHTTP_OPTION_ENABLE_FEATURE, WINHTTP_ENABLE_SSL_REVOCATION)?;
        sent.set(WINHTTP_OPTION_IGNORE_CERT_REVOCATION_OFFLINE, 1)?;
    }
    let headers = request.headers.iter();
    let headers: String = headers
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let headers: Vec<u16> = headers.encode_utf16().collect();
    let body = request.body.as_deref().unwrap_or_default().as_bytes();
    let length = u32::try_from(body.len()).map_err(|_| crate::win32::E_INVALIDARG)?;
    // SAFETY: the request is open, and the headers and the body live until the answer is
    // there, because this is no session whose calls come back before their end.
    unsafe {
        WinHttpSendRequest(
            sent.0,
            Some(&headers)
                .filter(|own| !own.is_empty())
                .map(Vec::as_slice),
            (length > 0).then(|| body.as_ptr().cast()),
            length,
            length,
            0,
        )?;
        WinHttpReceiveResponse(sent.0, std::ptr::null_mut())?;
    }
    let (mut status, mut size) = (0_u32, 4_u32);
    // SAFETY: the answer is there, and the number has the size that is given.
    unsafe {
        WinHttpQueryHeaders(
            sent.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )?;
    }
    let mut body = Vec::new();
    let mut part = vec![0_u8; 64 << 10];
    loop {
        let mut count = 0;
        let room = u32::try_from(part.len()).unwrap_or(u32::MAX);
        // SAFETY: the buffer has that much room and lives as long as the call.
        unsafe { WinHttpReadData(sent.0, part.as_mut_ptr().cast(), room, &raw mut count) }?;
        let count = usize::try_from(count).unwrap_or(0);
        if count == 0 || body.len() >= MOST {
            break;
        }
        if begun.elapsed() > ALL {
            return Err(Error::from_raw_os_error(
                ERROR_WINHTTP_TIMEOUT.cast_signed(),
            ));
        }
        body.extend_from_slice(&part[..count]);
    }
    Ok(Answer {
        status: u16::try_from(status).unwrap_or(0),
        body,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::{ask, choose_protocols};
    use crate::win32::ERROR_INVALID_PARAMETER;
    use bracefly_core::system_error::SystemError;
    use bracefly_core::web::{Answer, Request};
    use std::io::Error;

    /// A server on this computer that gives each connection the next answer, and hands
    /// back what it was sent.
    fn server(answers: Vec<String>) -> (u16, JoinHandle<Vec<String>>) {
        let own = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = own.local_addr().expect("an address").port();
        let asked = std::thread::spawn(move || {
            let answer = |answer: String| {
                let (mut line, _) = own.accept().expect("a connection");
                let mut reader = BufReader::new(line.try_clone().expect("the same line"));
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut own = String::new();
                    reader.read_line(&mut own).expect("a line");
                    if own.trim().is_empty() {
                        break;
                    }
                    if let Some(count) = own.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = count.trim().parse().expect("a number");
                    }
                    head.push_str(&own);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("the body");
                line.write_all(answer.as_bytes()).expect("sent");
                format!("{head}\r\n{}", String::from_utf8_lossy(&body))
            };
            answers.into_iter().map(answer).collect()
        });
        (port, asked)
    }

    fn request(port: u16, body: Option<&str>) -> Request {
        Request {
            host: "127.0.0.1".to_owned(),
            port,
            is_plain: true,
            path: "/a/b?c=d%20e".to_owned(),
            headers: vec![("Authorization".to_owned(), "Bearer secret".to_owned())],
            body: body.map(str::to_owned),
            follows: false,
        }
    }

    fn answer(head: &str, body: &str) -> String {
        let length = body.len();
        format!("HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
    }

    /// What Windows 10 does with a choice that names TLS 1.3 is taken from what it says
    /// of numbers that it does not know.
    #[test]
    fn an_older_windows_encrypts_without_the_newest_protocol() {
        const TLS1_2: u32 = 0x800;
        const TLS1_3: u32 = 0x2000;
        let refused = || Error::from_raw_os_error(ERROR_INVALID_PARAMETER.0.cast_signed());
        for (knows, expected) in [
            (TLS1_2 | TLS1_3, Ok(vec![TLS1_2 | TLS1_3])),
            (TLS1_2, Ok(vec![TLS1_2 | TLS1_3, TLS1_2])),
            (0, Err(refused().to_string())),
        ] {
            let asked = RefCell::new(Vec::new());
            let chosen = choose_protocols(|protocols| {
                asked.borrow_mut().push(protocols);
                (protocols & !knows == 0).then_some(()).ok_or_else(refused)
            });
            let chosen = chosen.map(|()| asked.into_inner());
            assert_eq!(chosen.map_err(|error| error.to_string()), expected);
        }
    }

    #[test]
    fn a_request_gets_its_answer_and_goes_nowhere_else() {
        let long = "ä".repeat(100_000);
        let (port, asked) = server(vec![
            answer("200 OK\r\nSet-Cookie: a=b", &long),
            answer("302 Found\r\nLocation: /else", ""),
            answer("422 No", "{}"),
        ]);
        let got = ask(&request(port, None)).expect("an answer");
        assert_eq!((got.status, got.body.len()), (200, long.len()));
        // Where the server leads nobody goes, and it gets no cookie back.
        let led = ask(&request(port, None)).expect("an answer");
        assert_eq!(led.status, 302);
        let sent = ask(&request(port, Some("{\"a\":\"ä\"}")));
        let expected = Answer {
            status: 422,
            body: b"{}".to_vec(),
        };
        assert_eq!(sent, Ok(expected));
        let asked = asked.join().expect("the server");
        assert!(
            asked[0].starts_with("GET /a/b?c=d%20e HTTP/1.1\r\n"),
            "{asked:?}"
        );
        assert!(
            asked[0].contains("Authorization: Bearer secret\r\n"),
            "{asked:?}"
        );
        assert!(
            !asked[1].to_ascii_lowercase().contains("cookie"),
            "{asked:?}"
        );
        assert!(asked[2].starts_with("POST /a/b"), "{asked:?}");
        assert!(asked[2].ends_with("\r\n\r\n{\"a\":\"ä\"}"), "{asked:?}");
    }

    /// A file of a release lies on another server than its page.
    #[test]
    fn a_request_goes_on_where_it_is_told_to() {
        let (other, there) = server(vec![answer("200 OK", "the file")]);
        let head = format!("302 Found\r\nLocation: http://127.0.0.1:{other}/file");
        let (port, asked) = server(vec![answer(&head, "elsewhere")]);
        let mut own = request(port, None);
        (own.follows, own.headers) = (true, Vec::new());
        let got = ask(&own).expect("an answer");
        assert_eq!((got.status, got.body), (200, b"the file".to_vec()));
        assert_eq!(asked.join().expect("the server").len(), 1);
        let there = there.join().expect("the other one");
        assert!(there[0].starts_with("GET /file HTTP/1.1\r\n"), "{there:?}");
    }

    /// Asks real servers over encrypted connections: those that `BRACEFLY_ASK` names, with
    /// a blank between two of them, and says what came of each.
    #[test]
    #[ignore = "asks servers on the network"]
    fn real_servers_answer_or_are_not_trusted() {
        for host in std::env::var("BRACEFLY_ASK").unwrap_or_default().split(' ') {
            let (name, port) = host.split_once(':').unwrap_or((host, "443"));
            let mut own = request(port.parse().expect("a port"), None);
            own.host = name.to_owned();
            own.is_plain = false;
            own.path = "/".to_owned();
            own.headers = vec![("User-Agent".to_owned(), "Mozilla/5.0".to_owned())];
            let answer = ask(&own);
            let answer = answer.map(|answer| (answer.status, answer.body.len()));
            println!("{host}: {answer:?}");
        }
    }

    #[test]
    fn a_server_that_is_not_there_does_not_answer() {
        // Nobody has the port any more once it is given back, unless another server gets the
        // same one at once.
        let ask_nobody = || {
            let own = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
            let port = own.local_addr().expect("an address").port();
            drop(own);
            ask(&request(port, None))
        };
        assert!((0..5).any(|_| ask_nobody() == Err(SystemError::Unreachable)));
        // One without encryption is none for a request that needs it.
        let (port, _) = server(vec![answer("200 OK", "")]);
        let mut request = request(port, None);
        request.is_plain = false;
        let refused = ask(&request);
        assert!(refused.is_err(), "{refused:?}");
    }
}
