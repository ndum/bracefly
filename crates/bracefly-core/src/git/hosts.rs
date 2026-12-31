//! The pages that GitHub and GitLab have for a repository, a file, a commit and a new
//! request: the address of the server tells the host and the project, and the browser
//! shows the page with the sign-in that the user has there.

use std::fmt::Write as _;

use super::sites::Site;

/// What runs on a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Service {
    GitHub,
    GitLab,
}

impl Service {
    /// Its name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
        }
    }

    /// What it calls a request to take over a branch, and several of them.
    pub(crate) const fn requests(self) -> [&'static str; 2] {
        match self {
            Self::GitHub => ["Pull Request", "Pull Requests"],
            Self::GitLab => ["Merge Request", "Merge Requests"],
        }
    }

    /// The number of a request as it writes it.
    pub(crate) fn numbered(self, number: u64) -> String {
        match self {
            Self::GitHub => format!("#{number}"),
            Self::GitLab => format!("!{number}"),
        }
    }

    /// Under which name it has the commits of a request that another project brings.
    pub(crate) fn reference_of(self, number: u64) -> String {
        match self {
            Self::GitHub => format!("refs/pull/{number}/head"),
            Self::GitLab => format!("refs/merge-requests/{number}/head"),
        }
    }

    /// What it calls the checks of a request.
    pub(crate) const fn checks(self) -> &'static str {
        match self {
            Self::GitHub => "Checks",
            Self::GitLab => "Pipeline",
        }
    }

    /// The scopes that a token for the editor needs, as the service writes them.
    pub(crate) const fn scopes(self) -> &'static str {
        match self {
            Self::GitHub => "repo, workflow",
            Self::GitLab => "api",
        }
    }

    /// The page of the server at `site` where the user makes a token for the editor, with
    /// what that has to reach already filled in: the projects, their requests and the
    /// commits that `git` hands over.
    pub(crate) fn page_for_token(self, site: &Site) -> String {
        let path = match self {
            Self::GitHub => "/settings/tokens/new?description=Bracefly&scopes=repo%2Cworkflow",
            Self::GitLab => "/-/user_settings/personal_access_tokens?name=Bracefly&scopes=api",
        };
        format!("{}{path}", site.page())
    }

    /// Whether `host` is one of the two servers that everybody knows, or belongs to one of
    /// them. No other server speaks for these.
    pub(crate) fn is_usual(host: &str) -> bool {
        ["github.com", "gitlab.com"].iter().any(|known| {
            let before = host.strip_suffix(known);
            before.is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
    }

    /// The one that the name of the host `host` gives away. A server of one's own can be
    /// called anything.
    pub(crate) fn of(host: &str) -> Option<Self> {
        if host.contains("gitlab") {
            Some(Self::GitLab)
        } else if host.contains("github") {
            Some(Self::GitHub)
        } else {
            None
        }
    }
}

/// A project on a host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Project {
    pub(crate) site: Site,
    /// The path of the project there, such as `owner/name`.
    pub(crate) path: String,
    /// Whether its address is one for SSH, which says nothing of the pages but the host.
    pub(super) is_of_shell: bool,
}

impl Project {
    /// The project behind `address`, one that `git` takes: `https://host/a/b.git`,
    /// `git@host:a/b.git` or `ssh://git@host:22/a/b`. `None` for a folder and for
    /// what names no host.
    pub(crate) fn of(address: &str) -> Option<Self> {
        let address = address.trim();
        let (scheme, rest) = match address.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => {
                // The short form of SSH. A single letter before the colon is a drive, and
                // two colons name a program that brings the files.
                let (host, path) = address.split_once(':')?;
                let is_host = host.len() > 1 && !host.contains(['/', '\\']);
                if !is_host || path.is_empty() || path.starts_with(':') {
                    return None;
                }
                return Self::new(host, path, "ssh");
            }
        };
        // As everybody who goes there reads it, the host ends at the first of these signs. A
        // name before an `@` behind them is none of a user.
        let end = rest.find(['/', '?', '#'])?;
        let (host, path) = rest.split_at(end);
        Self::new(host, path.strip_prefix('/')?, &scheme)
    }

    fn new(host: &str, path: &str, scheme: &str) -> Option<Self> {
        // The name before the host can hold a password, which goes nowhere.
        let host = host.rsplit('@').next()?.to_ascii_lowercase();
        let (site, is_of_shell) = match scheme {
            "https" => (Site::of(&host)?, false),
            "http" => (Site::plain(&host)?, false),
            // That port is one of SSH or of the service of `git`. A name without a dot
            // is one that the user gave a host in the configuration of SSH.
            "ssh" | "git" | "git+ssh" | "ssh+git" => {
                let host = host.split(':').next()?;
                let host = match Service::of(host).filter(|_| !host.contains('.')) {
                    Some(Service::GitHub) => "github.com",
                    Some(Service::GitLab) => "gitlab.com",
                    // Where the port of SSH is closed, both have a host of its own for it.
                    None if host == "ssh.github.com" => "github.com",
                    None if host == "altssh.gitlab.com" => "gitlab.com",
                    None => host,
                };
                (Site::of(host)?, true)
            }
            _ => return None,
        };
        let path = path.split(['?', '#']).next()?.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        path.contains('/').then(|| Self {
            site,
            path: path.to_owned(),
            is_of_shell,
        })
    }

    /// Its page.
    pub(crate) fn page(&self) -> String {
        format!("{}/{}", self.site.page(), escaped(&self.path, true))
    }

    /// The page of `file` as `at` has it, a branch or a commit, at the lines `lines`,
    /// which count from one.
    pub(crate) fn page_of_file(
        &self,
        service: Service,
        at: &str,
        file: &str,
        lines: Option<(usize, usize)>,
    ) -> String {
        let middle = match service {
            Service::GitHub => "blob",
            Service::GitLab => "-/blob",
        };
        let (at, file) = (escaped(at, true), escaped(file, true));
        let mut page = format!("{}/{middle}/{at}/{file}", self.page());
        if let Some((first, last)) = lines {
            let _ = write!(page, "#L{first}");
            if last > first {
                let before = if service == Service::GitHub { "L" } else { "" };
                let _ = write!(page, "-{before}{last}");
            }
        }
        page
    }

    /// The page of the commit `id`.
    pub(crate) fn page_of_commit(&self, service: Service, id: &str) -> String {
        let middle = match service {
            Service::GitHub => "commit",
            Service::GitLab => "-/commit",
        };
        format!("{}/{middle}/{}", self.page(), escaped(id, false))
    }

    /// The page of the request with this number.
    pub(crate) fn page_of_request(&self, service: Service, number: u64) -> String {
        let middle = match service {
            Service::GitHub => "pull",
            Service::GitLab => "-/merge_requests",
        };
        format!("{}/{middle}/{number}", self.page())
    }

    /// The page of the check with this number, which has what it said.
    pub(crate) fn page_of_check(&self, service: Service, number: u64) -> String {
        let middle = match service {
            Service::GitHub => "runs",
            Service::GitLab => "-/jobs",
        };
        format!("{}/{middle}/{number}", self.page())
    }

    /// The page that begins a request to take over `branch`: a pull request, which GitLab
    /// calls a merge request.
    pub(crate) fn page_for_request(&self, service: Service, branch: &str) -> String {
        match service {
            Service::GitHub => {
                format!("{}/compare/{}?expand=1", self.page(), escaped(branch, true))
            }
            Service::GitLab => format!(
                "{}/-/merge_requests/new?merge_request%5Bsource_branch%5D={}",
                self.page(),
                escaped(branch, false)
            ),
        }
    }
}

/// `text` as a part of an address, with its slashes where they part it.
pub(crate) fn escaped(text: &str, has_slashes: bool) -> String {
    let mut told = String::with_capacity(text.len());
    for byte in text.bytes() {
        let is_plain = byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
        if is_plain || (has_slashes && byte == b'/') {
            told.push(char::from(byte));
        } else {
            let _ = write!(told, "%{byte:02X}");
        }
    }
    told
}

#[cfg(test)]
mod tests {
    use super::{Project, Service};

    #[test]
    fn every_form_of_an_address_leads_to_the_page() {
        for (address, page) in [
            ("https://github.com/a/b.git", "https://github.com/a/b"),
            ("https://github.com/a/b/", "https://github.com/a/b"),
            (
                "https://me:secret@Example.org/a/b.git",
                "https://example.org/a/b",
            ),
            ("git@github.com:a/b.git", "https://github.com/a/b"),
            ("git@github-work:a/b.git", "https://github.com/a/b"),
            (
                "ssh://git@ssh.github.com:443/a/b.git",
                "https://github.com/a/b",
            ),
            ("git@altssh.gitlab.com:a/b.git", "https://gitlab.com/a/b"),
            (
                "ssh://git@git.example.org:2222/g/s/b.git",
                "https://git.example.org/g/s/b",
            ),
            ("https://git.a.ch:8443/a/b.git", "https://git.a.ch:8443/a/b"),
            ("http://localhost:3000/a/b", "http://localhost:3000/a/b"),
            ("git://a.ch/a/b", "https://a.ch/a/b"),
            (
                "git@example.org:~me/b c.git",
                "https://example.org/~me/b%20c",
            ),
        ] {
            let project = Project::of(address).unwrap_or_else(|| panic!("{address}"));
            assert_eq!(project.page(), page, "{address}");
        }
        for address in [
            "",
            "../b.git",
            "/srv/git/b.git",
            "C:/git/b.git",
            "C:\\git\\b.git",
            "file:///srv/b/c.git",
            "ext::sh -c a% b/c",
            "https://github.com",
            "https://github.com/a",
            "https://a b/c/d",
            "https://a\"&calc/c/d",
            "git@example.org:",
            // `git` goes to the host before these signs.
            "https://evil.example?@github.com/a/b.git",
            "https://evil.example#@github.com/a/b.git",
        ] {
            assert_eq!(Project::of(address), None, "{address}");
        }
        let project = Project::of("https://evil.example/@github.com/a/b.git").expect("a project");
        assert_eq!(project.site.name(), "evil.example");
    }

    #[test]
    fn nobody_speaks_for_the_servers_that_everybody_knows() {
        for host in [
            "github.com",
            "ssh.github.com",
            "gitlab.com",
            "altssh.gitlab.com",
        ] {
            assert!(Service::is_usual(host), "{host}");
        }
        for host in [
            "github.company.example",
            "mygithub.com",
            "gitlab.com.evil.example",
            "",
        ] {
            assert!(!Service::is_usual(host), "{host}");
        }
    }

    #[test]
    fn each_service_has_its_own_pages() {
        let github = Project::of("git@github.com:a/b.git").expect("a project");
        let gitlab = Project::of("https://gitlab.com/g/b.git").expect("a project");
        let (hub, lab) = (Service::GitHub, Service::GitLab);
        assert_eq!(
            github.page_of_file(hub, "feature/x", "src/a b.rs", Some((3, 5))),
            "https://github.com/a/b/blob/feature/x/src/a%20b.rs#L3-L5"
        );
        assert_eq!(
            gitlab.page_of_file(lab, "main", "a#1.rs", Some((3, 5))),
            "https://gitlab.com/g/b/-/blob/main/a%231.rs#L3-5"
        );
        assert_eq!(
            github.page_of_file(hub, "main", "a", Some((3, 3))),
            "https://github.com/a/b/blob/main/a#L3"
        );
        assert_eq!(
            [
                github.page_of_commit(hub, "abc"),
                gitlab.page_of_commit(lab, "abc")
            ],
            [
                "https://github.com/a/b/commit/abc",
                "https://gitlab.com/g/b/-/commit/abc"
            ]
        );
        assert_eq!(
            [
                github.page_for_request(hub, "fix/a&b"),
                gitlab.page_for_request(lab, "fix/a&b")
            ],
            [
                "https://github.com/a/b/compare/fix/a%26b?expand=1",
                "https://gitlab.com/g/b/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix%2Fa%26b"
            ]
        );
    }

    #[test]
    fn a_host_can_tell_what_runs_on_it() {
        for (host, service) in [
            ("github.com", Some(Service::GitHub)),
            ("gitlab.com", Some(Service::GitLab)),
            ("gitlab.example.org", Some(Service::GitLab)),
            ("my-gitlab.example.org", Some(Service::GitLab)),
            ("github.example.org", Some(Service::GitHub)),
            ("git.example.org", None),
            ("notgithub.org", Some(Service::GitHub)),
        ] {
            assert_eq!(Service::of(host), service, "{host}");
        }
    }
}
