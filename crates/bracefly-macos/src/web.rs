//! Requests to a server with the URL loading of Foundation, which has the proxy and the
//! certificates of the system. It follows where a server leads only when it is told to,
//! and keeps neither cookies nor answers nor sign-ins.

use std::net::{IpAddr, ToSocketAddrs};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use block2::DynBlock;
use bracefly_core::system_error::SystemError;
use bracefly_core::web::{Answer, MOST, Request};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSObject, NSObjectProtocol, NSString,
    NSURL, NSURLRequest, NSURLSession, NSURLSessionConfiguration, NSURLSessionDataDelegate,
    NSURLSessionDataTask, NSURLSessionDelegate, NSURLSessionTask, NSURLSessionTaskDelegate,
    ns_string,
};

/// How long the server can say nothing, and how long all of it may take, in seconds.
const SILENCE: f64 = 30.0;
const PATIENCE: f64 = 120.0;
/// The same for a server in the local network, where the time begins with the question of
/// macOS whether the program may reach it.
const PATIENCE_NEAR: f64 = 60.0;

/// What a request has got so far, and who waits for all of it.
struct Coming {
    /// Whether it goes on to where the server leads.
    follows: bool,
    /// Whether the connection to the server is not encrypted.
    is_plain: bool,
    body: Mutex<Vec<u8>>,
    tell: Sender<Result<Answer, SystemError>>,
}

define_class!(
    /// Takes the answer to a request part by part, as much of it as counts. Unless the
    /// request is to follow, it stays where it is when the server leads somewhere else, so
    /// that a sign-in goes to nobody but the server that it is for.
    // SAFETY: NSObject has no requirements for its subclasses, and what it holds can be
    // used from any thread.
    #[unsafe(super(NSObject))]
    #[name = "BraceflyStay"]
    #[ivars = Coming]
    struct Stay;

    // SAFETY: the protocol has no requirements.
    unsafe impl NSObjectProtocol for Stay {}

    // SAFETY: the same.
    unsafe impl NSURLSessionDelegate for Stay {}

    // SAFETY: the methods have the types that the protocol says.
    unsafe impl NSURLSessionTaskDelegate for Stay {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn redirected(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionTask,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            go_on: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            let own = self.ivars();
            // Never from an encrypted connection to one that is not.
            let scheme = request.URL().and_then(|address| address.scheme());
            let is_safe = scheme.is_some_and(|scheme| &*scheme == ns_string!("https"));
            if own.follows && (own.is_plain || is_safe) {
                go_on.call((std::ptr::from_ref(request).cast_mut(),));
            } else {
                // Nothing in its place: what the server said is the answer.
                go_on.call((std::ptr::null_mut(),));
            }
        }

        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn completed(
            &self,
            _session: &NSURLSession,
            task: &NSURLSessionTask,
            error: Option<&NSError>,
        ) {
            let body = self.ivars().body.lock();
            let body = std::mem::take(&mut *body.unwrap_or_else(PoisonError::into_inner));
            // One that has all that counts was ended here.
            let error = error.filter(|_| body.len() < MOST);
            let answer = error.map_or_else(
                || {
                    let response = task.response();
                    let response =
                        response.and_then(|own| own.downcast::<NSHTTPURLResponse>().ok());
                    let status = response.map_or(0, |own| own.statusCode());
                    let status = u16::try_from(status).unwrap_or(0);
                    Ok(Answer { status, body })
                },
                |error| Err(reason(error)),
            );
            // Nobody waits any more when it took too long.
            let _ = self.ivars().tell.send(answer);
        }
    }

    // SAFETY: the same.
    unsafe impl NSURLSessionDataDelegate for Stay {
        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn received(&self, _session: &NSURLSession, task: &NSURLSessionDataTask, part: &NSData) {
            let body = self.ivars().body.lock();
            let mut body = body.unwrap_or_else(PoisonError::into_inner);
            body.extend(part.to_vec());
            // A server can send without an end.
            if body.len() >= MOST {
                body.truncate(MOST);
                task.cancel();
            }
        }
    }
);

impl Stay {
    fn new(request: &Request, tell: Sender<Result<Answer, SystemError>>) -> Retained<Self> {
        let own = Self::alloc().set_ivars(Coming {
            follows: request.follows,
            is_plain: request.is_plain,
            body: Mutex::default(),
            tell,
        });
        // SAFETY: NSObject begins this way.
        unsafe { msg_send![super(own), init] }
    }
}

/// The oldest version of TLS over which a server is asked, by its number.
const TLS_1_2: u16 = 0x0303;

/// Whether the server `host` lies in the local network. macOS lets a program reach that only
/// once the user allowed it, and until then refuses the connection.
fn is_near(host: &str, port: u16) -> bool {
    let name = host.trim_matches(['[', ']']);
    if name.ends_with(".local") {
        return true;
    }
    let places = (name, port).to_socket_addrs();
    places.is_ok_and(|mut places| {
        places.any(|place| match place.ip() {
            IpAddr::V4(own) => own.is_private() || own.is_link_local(),
            IpAddr::V6(own) => own.is_unique_local() || own.is_unicast_link_local(),
        })
    })
}

/// Sends `request` and waits for the answer.
///
/// # Errors
///
/// Why there is none.
pub(crate) fn ask(request: &Request) -> Result<Answer, SystemError> {
    autoreleasepool(|_| sent(request))
}

fn sent(request: &Request) -> Result<Answer, SystemError> {
    let scheme = if request.is_plain { "http" } else { "https" };
    let address = format!(
        "{scheme}://{}:{}{}",
        request.host, request.port, request.path
    );
    let address = NSURL::URLWithString(&NSString::from_str(&address));
    let address = address.ok_or(SystemError::InvalidName)?;
    let asked = NSMutableURLRequest::requestWithURL(&address);
    for (name, value) in &request.headers {
        let (name, value) = (NSString::from_str(name), NSString::from_str(value));
        asked.setValue_forHTTPHeaderField(Some(&value), &name);
    }
    if let Some(body) = &request.body {
        asked.setHTTPMethod(ns_string!("POST"));
        asked.setHTTPBody(Some(&NSData::with_bytes(body.as_bytes())));
    }
    let settings = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    settings.setTimeoutIntervalForRequest(SILENCE);
    let is_near = is_near(&request.host, request.port);
    let patience = if is_near { PATIENCE_NEAR } else { PATIENCE };
    settings.setTimeoutIntervalForResource(patience);
    // It goes on by itself once the user has answered the question of macOS.
    settings.setWaitsForConnectivity(is_near);
    settings.setHTTPShouldSetCookies(false);
    // The system asks for this by itself only of a program that allows no connection
    // without encryption. SAFETY: the setting takes a version as its number in 16 bits,
    // and there is this one.
    let () = unsafe { msg_send![&settings, setTLSMinimumSupportedProtocolVersion: TLS_1_2] };
    let (tell, told) = mpsc::channel();
    let stay = Stay::new(request, tell);
    // SAFETY: without a queue the session makes one of its own, and `stay` can be used
    // from any thread.
    let session = unsafe {
        NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
            &settings,
            Some(ProtocolObject::from_ref(&*stay)),
            None,
        )
    };
    let task = session.dataTaskWithRequest(&asked);
    task.resume();
    let answer = told.recv_timeout(Duration::from_secs_f64(PATIENCE + SILENCE));
    session.invalidateAndCancel();
    answer.unwrap_or(Err(SystemError::Unreachable))
}

/// Why there is no answer. The numbers are those of `NSURLErrorDomain`.
fn reason(error: &NSError) -> SystemError {
    match error.code() {
        // It took too long; the host is not found, does not answer or went away; the
        // computer is not connected.
        -1001 | -1003 | -1004 | -1005 | -1006 | -1009 => SystemError::Unreachable,
        -999 => SystemError::Cancelled,
        // The connection cannot be a safe one, or the certificate is not trusted.
        -1206..=-1200 => SystemError::Untrusted,
        _ => SystemError::told(&error.localizedDescription().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;

    use super::ask;
    use bracefly_core::system_error::SystemError;
    use bracefly_core::web::{Answer, MOST, Request};

    /// Reads what a program asks over `line`: the head, an empty line and the body.
    fn asked_over(line: &TcpStream) -> String {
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
        format!("{head}\r\n{}", String::from_utf8_lossy(&body))
    }

    /// A server on this computer that gives each connection the next answer, and hands
    /// back what it was sent.
    fn server(answers: Vec<String>) -> (u16, JoinHandle<Vec<String>>) {
        let own = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = own.local_addr().expect("an address").port();
        let asked = std::thread::spawn(move || {
            let answer = |answer: String| {
                let (mut line, _) = own.accept().expect("a connection");
                let asked = asked_over(&line);
                line.write_all(answer.as_bytes()).expect("sent");
                asked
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
        let is_so = asked[0].starts_with("GET /a/b?c=d%20e HTTP/1.1\r\n")
            && asked[0].contains("Authorization: Bearer secret\r\n")
            && !asked[1].to_ascii_lowercase().contains("cookie")
            && asked[2].starts_with("POST /a/b")
            && asked[2].ends_with("\r\n\r\n{\"a\":\"ä\"}");
        assert!(is_so, "{asked:?}");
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

    #[test]
    fn a_server_that_sends_without_an_end_is_cut_off() {
        let own = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = own.local_addr().expect("an address").port();
        let sent = std::thread::spawn(move || {
            let (mut line, _) = own.accept().expect("a connection");
            asked_over(&line);
            line.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                .expect("sent");
            let (part, mut count) = ([b'a'; 1 << 16], 0_usize);
            while line.write_all(&part).is_ok() {
                count += part.len();
            }
            count
        });
        let got = ask(&request(port, None)).expect("an answer");
        assert_eq!((got.status, got.body.len()), (200, MOST));
        // The connection ends soon after that.
        let sent = sent.join().expect("the server");
        assert!((MOST..4 * MOST).contains(&sent), "{sent}");
    }

    #[test]
    fn a_server_that_is_not_there_does_not_answer() {
        // Nobody has the port any more once it is given back.
        let own = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = own.local_addr().expect("an address").port();
        drop(own);
        assert_eq!(ask(&request(port, None)), Err(SystemError::Unreachable));
        // One without encryption is none for a request that needs it.
        let (port, _) = server(vec![answer("200 OK", "")]);
        let mut request = request(port, None);
        request.is_plain = false;
        let refused = ask(&request);
        assert!(refused.is_err(), "{refused:?}");
    }
}
