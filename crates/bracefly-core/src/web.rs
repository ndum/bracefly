//! A request to a server over HTTPS, and its answer. The layer of the system sends it,
//! with the proxy and the certificates that the other programs of the user have.
//!
//! By itself the editor asks a server for a newer version and, where the user is signed
//! in, for the open requests. Any other request goes to a server at which the user has
//! signed in or wants to, and a sign-in goes only to the server that it is for and never
//! on to where that leads: over an encrypted connection, unless the user has typed a
//! server without one and allowed it.

use std::fmt;
use std::sync::Arc;

use crate::system_error::SystemError;

/// The most bytes that an answer can have.
pub const MOST: usize = 16 << 20;

/// What is asked of a server.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    /// Its name in small letters.
    pub host: String,
    /// The port, 443 where nobody says otherwise.
    pub port: u16,
    /// Whether the connection is not encrypted, as one to this computer can be, and one
    /// to a server for which the user has allowed it.
    pub is_plain: bool,
    /// The path with what follows it, from the first slash on.
    pub path: String,
    /// The headers, each with its name.
    pub headers: Vec<(String, String)>,
    /// What is sent along; `None` for a request that only reads.
    pub body: Option<String>,
    /// Whether it goes on to where the server leads, though never from an encrypted
    /// connection to one that is not. Without it that the server leads somewhere is the
    /// answer.
    pub follows: bool,
}

/// Without the headers, which can hold a sign-in.
impl fmt::Debug for Request {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "Request({}:{}{})", self.host, self.port, self.path)
    }
}

/// What the server says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Its number, such as 200 where all is well.
    pub status: u16,
    /// What it sends along.
    pub body: Vec<u8>,
}

/// Sends a request and waits for the answer, for a thread.
pub type Asker = Arc<dyn Fn(&Request) -> Result<Answer, SystemError> + Send + Sync>;

/// Whether `host` is this computer.
pub(crate) fn is_own(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

impl Request {
    /// One that reads `path` of the server at `host`, a name that can have a port. Whether
    /// it may be a plain one is for the caller to know ([`crate::git::sites::Site`]).
    #[must_use]
    pub(crate) fn of(host: &str, is_plain: bool, path: &str) -> Option<Self> {
        let host = host.to_ascii_lowercase();
        let (name, port) = match host.rsplit_once(':') {
            // What stands in brackets has colons of its own.
            Some((name, port)) if !port.ends_with(']') => (name, port.parse().ok()?),
            _ => (&*host, if is_plain { 80 } else { 443 }),
        };
        let is_whole = !name.is_empty() && path.starts_with('/');
        is_whole.then(|| Self {
            host: name.to_owned(),
            port,
            is_plain,
            path: path.to_owned(),
            headers: Vec::new(),
            body: None,
            follows: false,
        })
    }

    /// The same, but it goes on to where the server leads. For a request without a sign-in.
    #[must_use]
    pub(crate) const fn following(mut self) -> Self {
        self.follows = true;
        self
    }

    /// The same with the header `name`. One with the signs that end a line would be
    /// another request, and is left out.
    #[must_use]
    pub(crate) fn with(mut self, name: &str, value: &str) -> Self {
        if !value.contains(['\r', '\n', '\0']) {
            self.headers.push((name.to_owned(), value.to_owned()));
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, is_own};

    #[test]
    fn a_request_goes_over_an_encrypted_connection() {
        let of = |host: &str, is_plain: bool| {
            let request = Request::of(host, is_plain, "/a?b=c")?;
            Some((request.host, request.port))
        };
        let expected = |host: &str, port: u16| Some((host.to_owned(), port));
        assert_eq!(of("Api.GitHub.com", false), expected("api.github.com", 443));
        assert_eq!(
            of("git.example.org:8443", false),
            expected("git.example.org", 8443)
        );
        assert_eq!(of("[::1]", false), expected("[::1]", 443));
        assert_eq!(of("[::1]:3000", true), expected("[::1]", 3000));
        assert_eq!(of("localhost:3000", true), expected("localhost", 3000));
        assert_eq!(of("127.0.0.1", true), expected("127.0.0.1", 80));
        // Only these are this computer, whatever a name begins with.
        for (host, own) in [
            ("localhost", true),
            ("127.0.0.1", true),
            ("[::1]", true),
            ("git.example.org", false),
            ("localhost.example.org", false),
            ("127.0.0.1.nip.io", false),
        ] {
            assert_eq!(is_own(host), own, "{host}");
        }
        for host in ["", ":443", "a:b", "a:99999"] {
            assert_eq!(of(host, false), None, "{host}");
        }
        assert_eq!(Request::of("a", false, "b"), None);
    }

    #[test]
    fn a_request_stays_where_it_is_unless_it_is_told_to_follow() {
        let request = Request::of("a.example.org", false, "/").expect("a request");
        assert!(!request.follows);
        let request = request.with("Authorization", "Bearer secret");
        assert!(!request.follows);
        assert!(request.following().follows);
    }

    #[test]
    fn a_header_is_one_line_and_shows_nowhere() {
        let request = Request::of("a.example.org", false, "/").expect("a request");
        let request = request.with("Authorization", "Bearer secret");
        assert_eq!(request.headers.len(), 1);
        assert!(!format!("{request:?}").contains("secret"));
        let same = request.clone().with("X", "a\r\nHost: b");
        assert_eq!(same, request);
    }
}
