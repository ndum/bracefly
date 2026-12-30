//! A server at which the user has signed in: what runs there, and what it said of itself
//! and of the user at that time. The sign-in itself is in the store of Git.

use crate::chronicle::calendar::{seconds_in, written};
use crate::git::hosts::{Project, Service};
use crate::git::service::Facts;
use crate::git::sites::Site;
use crate::ui::Language;

/// A server at which the user has signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct Server {
    pub(in crate::workspace) site: Site,
    pub(in crate::workspace) service: Service,
    pub(in crate::workspace) facts: Facts,
}

impl Server {
    /// What the user is called there.
    pub(in crate::workspace) fn name(&self) -> &str {
        &self.facts.name
    }

    /// Whether its token is over at `now`, in seconds since 1970. GitLab names a day and
    /// lets it end at midnight in Greenwich, so on that day itself nothing is said yet.
    pub(in crate::workspace) fn has_ended(&self, now: i64) -> bool {
        let day = self.facts.last_day.as_deref();
        let end = day.and_then(|day| seconds_in(&format!("{day}T23:59:59Z")));
        end.is_some_and(|end| end < now)
    }

    /// What the settings say of it at `now`: who is signed in, which version of GitLab
    /// runs there, and until when the token lasts; or that it is over.
    pub(in crate::workspace) fn told(&self, now: i64, language: Language) -> String {
        let last_day = self.facts.last_day.as_deref();
        let last_day = last_day.and_then(|day| written(day, language));
        if let Some(day) = last_day.as_ref().filter(|_| self.has_ended(now)) {
            let (english, german) = (
                format!("The token expired on {day}."),
                format!("Das Token ist am {day} abgelaufen."),
            );
            return language.pick(&english, &german).into_owned();
        }
        let name = self.name();
        let (english, german) = (
            format!("Signed in as {name}"),
            format!("Angemeldet als {name}"),
        );
        let mut told = language.pick(&english, &german).into_owned();
        if let Some(version) = &self.facts.version {
            told.push_str(&format!(" · {} {version}", self.service.name()));
        }
        if let Some(day) = last_day {
            let (english, german) = (
                format!(" · Token valid until {day}"),
                format!(" · Token gültig bis {day}"),
            );
            told.push_str(&language.pick(&english, &german));
        }
        told
    }

    /// The line that the session has for it: what runs there, where, and the name of the
    /// user; then what else is known, each behind a tab with its name.
    pub(in crate::workspace) fn kept(&self) -> String {
        let Facts {
            name,
            version,
            last_day,
            shell,
        } = &self.facts;
        let mut line = format!("{} {} {name}", self.service.name(), self.site.shown());
        for (field, value) in [("version", version), ("last_day", last_day), ("ssh", shell)] {
            if let Some(value) = value {
                line.push_str(&format!("\t{field}={value}"));
            }
        }
        line
    }

    /// The server of such a line.
    pub(in crate::workspace) fn read(kept: &str) -> Option<Self> {
        let mut fields = kept.split('\t');
        let mut words = fields.next()?.splitn(3, ' ');
        let service = words.next()?;
        let service = [Service::GitHub, Service::GitLab]
            .into_iter()
            .find(|own| own.name() == service)?;
        let site = Site::read(words.next()?)?;
        let mut facts = Facts {
            name: words.next()?.to_owned(),
            ..Facts::default()
        };
        for (field, value) in fields.filter_map(|field| field.split_once('=')) {
            let value = Some(value.to_owned());
            match field {
                "version" => facts.version = value,
                "last_day" => facts.last_day = value,
                "ssh" => facts.shell = value,
                _ => {}
            }
        }
        Some(Self {
            site,
            service,
            facts,
        })
    }
}

/// `project`, which the address of a repository names, as the one of `servers` that has it
/// knows it, and what runs there. A server counts by its own host before one that calls
/// that its host for SSH.
pub(in crate::workspace) fn held_by(
    servers: &[Server],
    project: &Project,
) -> Option<(Project, Service)> {
    let find = |with_shell: bool| {
        servers.iter().find_map(|own| {
            let shell = own.facts.shell.as_deref().filter(|_| with_shell);
            Some((own.site.holds(project, shell)?, own.service))
        })
    };
    find(false).or_else(|| find(true))
}

#[cfg(test)]
mod tests {
    use super::{Server, held_by};
    use crate::chronicle::calendar::seconds_in;
    use crate::git::hosts::{Project, Service};
    use crate::git::service::Facts;
    use crate::git::sites::Site;
    use crate::ui::Language;

    /// The evening of December 29, 2026.
    const NOW: i64 = 1_798_567_200;

    fn server(place: &str, shell: Option<&str>) -> Server {
        Server {
            site: Site::read(place).expect("a server"),
            service: Service::GitLab,
            facts: Facts {
                name: "mara lund".to_owned(),
                version: Some("17.6".to_owned()),
                last_day: None,
                shell: shell.map(str::to_owned),
            },
        }
    }

    #[test]
    fn the_session_keeps_what_a_server_said() {
        let own = server("example.org:8443/git", Some("ssh.example.org"));
        let line = "GitLab example.org:8443/git mara lund\tversion=17.6\tssh=ssh.example.org";
        assert_eq!(own.kept(), line);
        assert_eq!(Server::read(line), Some(own));
        // A line of an earlier version has the name alone, and one of a later one more.
        let old = Server::read("GitHub github.com mara\tcolor=blue").expect("a server");
        assert_eq!((old.service, old.name()), (Service::GitHub, "mara"));
        assert_eq!(old.kept(), "GitHub github.com mara");
        assert_eq!(old.told(NOW, Language::English), "Signed in as mara");
        for line in [
            "",
            "GitHub",
            "GitHub github.com",
            "Gitea a.ch m",
            "GitLab a|b m",
        ] {
            assert_eq!(Server::read(line), None, "{line}");
        }
    }

    #[test]
    fn a_server_tells_its_version_and_the_end_of_the_token() {
        let line = "GitLab example.org mlund\tversion=17.6\tlast_day=2027-03-12";
        let own = Server::read(line).expect("a server");
        assert_eq!(
            own.told(NOW, Language::English),
            "Signed in as mlund · GitLab 17.6 · Token valid until March 12, 2027"
        );
        assert_eq!(
            own.told(NOW, Language::German),
            "Angemeldet als mlund · GitLab 17.6 · Token gültig bis 12. März 2027"
        );
        // A day that the session has wrong is left out.
        let own = Server::read("GitLab a.ch m\tlast_day=soon").expect("a server");
        assert_eq!(own.told(NOW, Language::English), "Signed in as m");
        assert!(!own.has_ended(i64::MAX));
    }

    #[test]
    fn a_token_is_over_once_its_last_day_is() {
        let own = Server::read("GitLab a.ch m\tlast_day=2026-12-12").expect("a server");
        let end = seconds_in("2026-12-13T00:00:00Z").expect("a moment");
        assert!(!own.has_ended(end - 1));
        assert!(own.has_ended(end));
        assert_eq!(
            own.told(end, Language::English),
            "The token expired on December 12, 2026."
        );
        assert_eq!(
            own.told(end, Language::German),
            "Das Token ist am 12. Dezember 2026 abgelaufen."
        );
        // Without a day it lasts.
        let own = Server::read("GitHub github.com m").expect("a server");
        assert!(!own.has_ended(i64::MAX));
    }

    #[test]
    fn a_repository_belongs_to_the_server_with_its_host() {
        let servers = [
            server("example.org/git", Some("code.example.org")),
            server("code.example.org", None),
        ];
        let held = |address: &str| {
            let project = Project::of(address).expect("a project");
            held_by(&servers, &project).map(|(own, _)| own.page())
        };
        let held = |address: &str| held(address).unwrap_or_default();
        assert_eq!(
            held("https://example.org/git/sea/tides.git"),
            "https://example.org/git/sea/tides"
        );
        assert_eq!(
            held("git@code.example.org:sea/tides.git"),
            "https://code.example.org/sea/tides"
        );
        assert_eq!(held("https://example.org/sea/tides.git"), "");
        let shell = &servers[..1];
        let project = Project::of("git@code.example.org:sea/tides.git").expect("a project");
        let (own, _) = held_by(shell, &project).expect("a server");
        assert_eq!(own.page(), "https://example.org/git/sea/tides");
    }
}
