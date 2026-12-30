//! Where the servers are that have GitHub or GitLab. One of one's own can have a port of
//! its own for its pages, lie below a path of its host, and have another name for SSH.

use super::credentials::is_host;
use super::hosts::Project;
use crate::web::{Request, is_own};

/// How many parts the path below which a server lies can have. More of them are those of
/// a project or of a page.
const DEEPEST: usize = 4;

/// The address of a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Site {
    /// The host in small letters, with a port where the pages have one of their own.
    host: String,
    /// The path below which the server lies, with the slash before it. Empty for one that
    /// has the host for itself.
    below: String,
    /// Whether its pages go over a connection without encryption.
    is_plain: bool,
}

impl Site {
    /// The server that has `host` for itself, over an encrypted connection.
    pub(crate) fn of(host: &str) -> Option<Self> {
        is_host(host).then(|| Self {
            host: host.to_ascii_lowercase(),
            below: String::new(),
            is_plain: false,
        })
    }

    /// The same over a connection without encryption, as the address of a repository can
    /// have it. Its pages are for the browser.
    pub(super) fn plain(host: &str) -> Option<Self> {
        Some(Self {
            is_plain: true,
            ..Self::of(host)?
        })
    }

    /// The server in `text`, which the user typed or the session kept: its name, or the
    /// address of it or of one of its pages.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let address = text.split_once("://");
        let (scheme, rest) = address.unwrap_or(("https", text));
        let is_plain = scheme.eq_ignore_ascii_case("http");
        if !is_plain && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let rest = rest.split(['?', '#']).next()?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        // A name before the host can hold a password, which goes nowhere. Without a scheme
        // it is the address of somebody's mail.
        let host = address.map_or(Some(host), |_| host.rsplit('@').next())?;
        let mut own = Self::of(host)?;
        own.is_plain = is_plain;
        // The pages of GitLab have a part `-` behind the path of a project.
        let parts = path.split('/').filter(|part| !part.is_empty());
        for part in parts.take_while(|part| *part != "-").take(DEEPEST) {
            let is_sign = |sign: char| sign.is_ascii_alphanumeric() || "-._~".contains(sign);
            if part.starts_with('.') || !part.chars().all(is_sign) {
                return None;
            }
            own.below.push('/');
            own.below.push_str(part);
        }
        Some(own)
    }

    /// The servers that this can mean, itself first: the address of a project or of a page
    /// is longer than that of its server.
    pub(crate) fn candidates(&self) -> impl Iterator<Item = Self> + '_ {
        std::iter::successors(Some(self.clone()), |own| {
            let (before, _) = own.below.rsplit_once('/')?;
            Some(Self {
                below: before.to_owned(),
                ..own.clone()
            })
        })
    }

    /// Its host, with a port where its pages have one of their own.
    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    /// The name of its host without the port.
    pub(crate) fn name(&self) -> &str {
        match self.host.rsplit_once(':') {
            // What stands in brackets has colons of its own.
            Some((name, port)) if !port.ends_with(']') => name,
            _ => &self.host,
        }
    }

    /// Whether its pages go over a connection without encryption.
    pub(crate) const fn is_plain(&self) -> bool {
        self.is_plain
    }

    /// Whether others can read what goes to it: over such a connection to another
    /// computer.
    pub(crate) fn is_open(&self) -> bool {
        self.is_plain && !is_own(self.name())
    }

    /// The same over an encrypted connection, for one that the user has not typed.
    pub(crate) fn encrypted(self) -> Self {
        let is_plain = self.is_plain && is_own(self.name());
        Self { is_plain, ..self }
    }

    /// How the user and the session have it: without the usual scheme.
    pub(crate) fn shown(&self) -> String {
        let scheme = if self.is_plain { "http://" } else { "" };
        format!("{scheme}{}{}", self.host, self.below)
    }

    /// Its first page.
    pub(crate) fn page(&self) -> String {
        let scheme = if self.is_plain { "http" } else { "https" };
        format!("{scheme}://{}{}", self.host, self.below)
    }

    /// The address with which `git` reaches the project at `path`.
    pub(crate) fn address_of(&self, path: &str) -> String {
        format!("{}/{path}.git", self.page())
    }

    /// A request for `path` of the server.
    pub(crate) fn request(&self, path: &str) -> Option<Request> {
        let path = format!("{}{path}", self.below);
        Request::of(&self.host, self.is_plain, &path)
    }

    /// `project`, which an address names, as one of this server; `None` when it lies
    /// elsewhere. An address for SSH says nothing of the port and of the path of the pages,
    /// and can have `shell` for its host, the name that the server has for SSH.
    pub(crate) fn holds(&self, project: &Project, shell: Option<&str>) -> Option<Project> {
        let named = &project.site;
        let path = if project.is_of_shell {
            let is_here = named.name() == self.name() || Some(named.name()) == shell;
            is_here.then_some(&*project.path)?
        } else {
            let below = self.below.trim_start_matches('/');
            let rest = (named.host == self.host).then_some(&*project.path)?;
            let rest = rest.strip_prefix(below)?;
            if below.is_empty() {
                rest
            } else {
                rest.strip_prefix('/')?
            }
        };
        path.contains('/').then(|| Project {
            site: self.clone(),
            path: path.to_owned(),
            is_of_shell: project.is_of_shell,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Site;
    use crate::git::hosts::Project;

    fn read(text: &str) -> Site {
        Site::read(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn a_server_is_read_from_its_name_and_from_its_pages() {
        for (text, shown) in [
            ("GitLab.com", "gitlab.com"),
            (" git.example.org:8443 ", "git.example.org:8443"),
            ("https://git.example.org/", "git.example.org"),
            ("HTTPS://Example.org/GitLab/", "example.org/GitLab"),
            ("example.org/tools/git", "example.org/tools/git"),
            ("https://mara:secret@example.org/git", "example.org/git"),
            (
                "https://example.org/git/sea/tides/-/merge_requests/7?tab=x#note",
                "example.org/git/sea/tides",
            ),
            (
                "https://git.example.org/a/b/c/d/e/f",
                "git.example.org/a/b/c/d",
            ),
            ("gitlab", "gitlab"),
            ("[::1]:3000/x", "[::1]:3000/x"),
            ("http://localhost:3000", "http://localhost:3000"),
        ] {
            let own = read(text);
            assert_eq!(own.shown(), shown, "{text}");
            assert_eq!(read(&own.shown()), own, "{text}");
        }
        for text in [
            "",
            "ssh://git.example.org",
            "mara@example.org",
            "ext::sh",
            "a b",
            "/a",
            "example.org/a b",
            "example.org/../x",
            "example.org/a\\b",
            "example.org/a%2fb",
            "ex\nample.org",
        ] {
            assert_eq!(Site::read(text), None, "{text}");
        }
    }

    #[test]
    fn an_address_can_mean_every_server_above_it() {
        let candidates = |text: &str| -> Vec<String> {
            let own = read(text);
            own.candidates().map(|own| own.shown()).collect()
        };
        assert_eq!(candidates("example.org"), ["example.org"]);
        assert_eq!(
            candidates("example.org/git/sea/tides"),
            [
                "example.org/git/sea/tides",
                "example.org/git/sea",
                "example.org/git",
                "example.org"
            ]
        );
    }

    #[test]
    fn a_server_has_pages_and_answers_below_its_path() {
        let own = read("example.org:8443/git");
        assert_eq!(
            (own.host(), own.name()),
            ("example.org:8443", "example.org")
        );
        assert_eq!(own.page(), "https://example.org:8443/git");
        let request = own.request("/api/v4/user").expect("a request");
        assert_eq!(
            (&*request.host, request.port, &*request.path),
            ("example.org", 8443, "/git/api/v4/user")
        );
        assert_eq!(read("[::1]:3000").name(), "[::1]");
        assert_eq!(read("[::1]").name(), "[::1]");
    }

    /// A connection without encryption is one that the user asks for by `http://`, and
    /// one to this computer is none to warn of.
    #[test]
    fn a_server_without_encryption_is_told_apart() {
        for (place, is_plain, is_open) in [
            ("git.example.org", false, false),
            ("https://git.example.org", false, false),
            ("http://git.example.org", true, true),
            ("http://git.example.org:8080/gitlab", true, true),
            ("http://localhost:3000", true, false),
            ("http://127.0.0.1", true, false),
            ("http://[::1]:3000", true, false),
            ("http://localhost.example.org", true, true),
        ] {
            let own = read(place);
            assert_eq!(
                (own.is_plain(), own.is_open()),
                (is_plain, is_open),
                "{place}"
            );
            let request = own.request("/x").expect("a request");
            assert_eq!(request.is_plain, is_plain, "{place}");
            assert!(!own.encrypted().is_open(), "{place}");
        }
        assert_eq!(
            read("http://git.example.org:8080/gitlab")
                .encrypted()
                .shown(),
            "git.example.org:8080/gitlab"
        );
    }

    #[test]
    fn a_server_knows_its_projects_by_every_address() {
        let below = read("example.org:8443/git");
        let alone = read("git.example.org");
        for (server, shell, address, path) in [
            (&alone, None, "https://git.example.org/a/b.git", Some("a/b")),
            (&alone, None, "git@git.example.org:a/b.git", Some("a/b")),
            (
                &alone,
                None,
                "ssh://git@git.example.org:2222/a/b",
                Some("a/b"),
            ),
            (&alone, None, "https://git.example.org:8443/a/b", None),
            (&alone, None, "https://example.org/a/b", None),
            (&alone, None, "git@ssh.example.org:a/b.git", None),
            (
                &alone,
                Some("ssh.example.org"),
                "git@ssh.example.org:a/b.git",
                Some("a/b"),
            ),
            (
                &alone,
                Some("ssh.example.org"),
                "https://ssh.example.org/a/b.git",
                None,
            ),
            (
                &below,
                None,
                "https://example.org:8443/git/sea/a/b.git",
                Some("sea/a/b"),
            ),
            (&below, None, "git@example.org:sea/b.git", Some("sea/b")),
            (&below, None, "https://example.org:8443/github/a/b", None),
            (&below, None, "https://example.org:8443/git/a", None),
            (&below, None, "https://example.org:8443/a/b", None),
        ] {
            let project = Project::of(address).unwrap_or_else(|| panic!("{address}"));
            let held = server.holds(&project, shell);
            assert_eq!(
                held.as_ref().map(|own| &*own.path),
                path,
                "{address} at {}",
                server.shown()
            );
            assert!(held.is_none_or(|own| own.site == *server), "{address}");
        }
    }
}
