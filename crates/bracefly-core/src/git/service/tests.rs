//! Tests of what the services are asked for and of how their answers are read. The test
//! plays the server.

use std::sync::{Arc, Mutex};

use super::{
    AT_ONCE, Account, Check, Checks, Facts, Listed, NewProject, Opened, Opinion, Owner, Refusal,
    Service, Stage, Visibility, found_at, gitlab, is_path, requests, words_in,
};
use crate::git::credentials::SignIn;
use crate::git::sites::Site;
use crate::json::Json;
use crate::system_error::SystemError;
use crate::web::{Answer, Asker, Request};

/// What the test was asked, each as `host/path body`.
type Asked = Arc<Mutex<Vec<String>>>;

/// A server that answers a path with the number and the text in `answers`, and what it
/// was asked. The first one that the path begins with counts.
fn server(answers: &'static [(&'static str, u16, &'static str)]) -> (Asker, Asked) {
    let asked = Asked::default();
    let told = Arc::clone(&asked);
    let asker: Asker = Arc::new(move |request: &Request| {
        assert!(!request.is_plain);
        let own = request.headers.iter();
        let mut own = own.filter(|(name, _)| name == "Authorization");
        assert_eq!(
            own.next().map(|(_, value)| value.as_str()),
            Some("Bearer secret")
        );
        let body = request.body.as_deref().unwrap_or_default();
        let line = format!("{}{} {body}", request.host, request.path);
        told.lock().expect("no panic").push(line.trim().to_owned());
        let mut answers = answers.iter();
        let answer = answers.find(|(path, ..)| request.path.starts_with(path));
        let (_, status, body) = answer.ok_or(SystemError::Unreachable)?;
        Ok(Answer {
            status: *status,
            body: body.as_bytes().to_vec(),
        })
    });
    (asker, asked)
}

fn mara() -> SignIn {
    SignIn::of("mara", "secret").expect("a sign-in")
}

fn account(
    service: Service,
    host: &str,
    answers: &'static [(&'static str, u16, &'static str)],
) -> (Account, Asked) {
    let (asker, asked) = server(answers);
    (Account::new(service, site(host), mara(), asker), asked)
}

fn listed(path: &str, visibility: Visibility) -> Listed {
    Listed {
        path: path.to_owned(),
        visibility,
        at: None,
    }
}

fn new(name: &str, visibility: Visibility) -> NewProject {
    NewProject {
        name: name.to_owned(),
        owner: None,
        visibility,
    }
}

/// A server that nobody is signed in at: what it answers to each start of a path, and
/// what it was asked.
fn stranger(answers: &'static [(&'static str, u16, &'static str)]) -> (Asker, Asked) {
    let asked = Asked::default();
    let told = Arc::clone(&asked);
    let asker: Asker = Arc::new(move |request: &Request| {
        let mut names = request.headers.iter().map(|(name, _)| name);
        assert!(!names.any(|name| name == "Authorization"));
        let line = format!("{}:{}{}", request.host, request.port, request.path);
        told.lock().expect("no panic").push(line);
        let mut answers = answers.iter();
        let answer = answers.find(|(path, ..)| request.path.starts_with(path));
        let (_, status, body) = answer.unwrap_or(&("", 404, "<html>"));
        Ok(Answer {
            status: *status,
            body: body.as_bytes().to_vec(),
        })
    });
    (asker, asked)
}

fn site(place: &str) -> Site {
    Site::read(place).expect("a server")
}

#[test]
fn a_server_says_what_runs_there_before_anybody_signs_in() {
    const NOBODY: &str = r#"{"message":"401 Unauthorized"}"#;
    // The two that everybody knows are not asked.
    let (asker, asked) = stranger(&[]);
    for (place, service) in [
        ("GitHub.com", Service::GitHub),
        ("https://gitlab.com/sea/tides", Service::GitLab),
    ] {
        let found = found_at(&site(place), &asker).expect("it is known");
        assert_eq!((found.0.page().matches('/').count(), found.1), (2, service));
    }
    assert_eq!(asked.lock().expect("no panic")[..], [""; 0]);
    // One of its own with GitLab, whatever its name is and wherever it lies.
    let (asker, asked) = stranger(&[("/git/api/v4/version", 401, NOBODY)]);
    let own = site("https://github.example.org:8443/git/sea/tides");
    let (place, service) = found_at(&own, &asker).expect("it answers");
    assert_eq!(
        (&*place.shown(), service),
        ("github.example.org:8443/git", Service::GitLab)
    );
    let asked = asked.lock().expect("no panic");
    assert_eq!(asked.len(), 5);
    assert_eq!(
        asked[1],
        "github.example.org:8443/git/sea/tides/api/v3/meta"
    );
    let (asker, _) = stranger(&[("/api/v3/meta", 200, r#"{"installed_version":"3.15"}"#)]);
    let found = found_at(&site("git.example.org"), &asker).expect("it answers");
    assert_eq!(found.1, Service::GitHub);
    // A page for people, or one that leads elsewhere, is no answer to a program.
    for (status, body) in [
        (200, "<html>"),
        (302, ""),
        (404, "{}"),
        (200, "[]"),
        (200, "1"),
    ] {
        let asker: Asker = Arc::new(move |_: &Request| {
            Ok(Answer {
                status,
                body: body.as_bytes().to_vec(),
            })
        });
        let found = found_at(&site("git.example.org"), &asker);
        assert_eq!(found, Err(Refusal::Unknown), "{status} {body}");
    }
    let asker: Asker = Arc::new(|_: &Request| Err(SystemError::Untrusted));
    let found = found_at(&site("git.example.org"), &asker);
    assert_eq!(found, Err(Refusal::Silent(SystemError::Untrusted)));
}

#[test]
fn a_server_says_who_the_user_is_and_what_it_is_itself() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[("/user", 200, r#"{"login":"mara"}"#)],
    );
    let facts = github.facts().expect("it answers");
    assert_eq!(
        (&*facts.name, facts.version, facts.shell),
        ("mara", None, None)
    );
    assert_eq!(asked.lock().expect("no panic")[..], ["api.github.com/user"]);
    let (gitlab, asked) = account(
        Service::GitLab,
        "example.org/git",
        &[
            ("/git/api/v4/user", 200, r#"{"username":"mlund"}"#),
            (
                "/git/api/v4/personal_access_tokens/self",
                200,
                r#"{"scopes":["read_user","api"],"expires_at":"2027-03-12"}"#,
            ),
            ("/git/api/v4/version", 200, r#"{"version":"17.6.1-ee"}"#),
            (
                "/git/api/v4/projects",
                200,
                r#"[{"ssh_url_to_repo":"ssh://git@code.example.org:2222/sea/tides.git"}]"#,
            ),
        ],
    );
    let expected = Facts {
        name: "mlund".to_owned(),
        version: Some("17.6".to_owned()),
        last_day: Some("2027-03-12".to_owned()),
        shell: Some("code.example.org".to_owned()),
    };
    assert_eq!(gitlab.facts(), Ok(expected));
    assert_eq!(asked.lock().expect("no panic").len(), 4);
    // An older one knows the user and says nothing of the rest.
    let (gitlab, _) = account(
        Service::GitLab,
        "git.example.org",
        &[
            ("/api/v4/user", 200, r#"{"username":"mlund"}"#),
            ("/", 404, ""),
        ],
    );
    let facts = gitlab.facts().expect("it answers");
    assert_eq!(
        (facts.last_day, facts.version, facts.shell),
        (None, None, None)
    );
    // A token for the files alone is told apart before anything is asked for with it.
    let (gitlab, _) = account(
        Service::GitLab,
        "gitlab.com",
        &[
            ("/api/v4/user", 200, r#"{"username":"mlund"}"#),
            (
                "/api/v4/personal",
                200,
                r#"{"scopes":["read_user","write_repository"]}"#,
            ),
        ],
    );
    assert_eq!(gitlab.facts(), Err(Refusal::Reach));
}

#[test]
fn what_a_server_says_of_itself_is_looked_at() {
    let read = |text: &str| Json::read(text).expect("JSON");
    for (text, day) in [
        (r#"{"expires_at":"2027-03-12"}"#, Some("2027-03-12")),
        (
            r#"{"expires_at":"2027-03-12T00:00:00Z"}"#,
            Some("2027-03-12"),
        ),
        (r#"{"expires_at":null}"#, None),
        (r#"{"expires_at":"soon"}"#, None),
        (r#"{"expires_at":"2027-3-012"}"#, None),
        (r#"{"expires_at":"20a7-03-12"}"#, None),
        (
            r#"{"expires_at":"\u00e4\u00e4\u00e4\u00e4\u00e4\u00e4"}"#,
            None,
        ),
    ] {
        assert_eq!(gitlab::last_day(&read(text)).as_deref(), day, "{text}");
    }
    for (text, version) in [
        (r#"{"version":"17.6.1-ee"}"#, Some("17.6")),
        (r#"{"version":"18.10"}"#, Some("18.10")),
        (r#"{"version":"17"}"#, None),
        (r#"{"version":"1a.6.1"}"#, None),
        (r#"{"version":"12345.6.1"}"#, None),
        (r"{}", None),
    ] {
        assert_eq!(gitlab::version(&read(text)).as_deref(), version, "{text}");
    }
    // The host for SSH counts where it is another one, and nobody speaks for github.com.
    for (address, shell) in [
        ("git@git.example.org:a/b.git", None),
        ("git@code.example.org:a/b.git", Some("code.example.org")),
        ("git@github.com:a/b.git", None),
        ("git@gitlab:a/b.git", None),
        ("ext::sh -c a/b", None),
    ] {
        let body = format!(r#"[{{"ssh_url":"{address}"}}]"#);
        let asker: Asker = Arc::new(move |request: &Request| {
            let is_user = request.path.ends_with("/user");
            let body = if is_user { r#"{"login":"m"}"# } else { &*body };
            Ok(Answer {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        });
        let own = Account::new(Service::GitHub, site("git.example.org"), mara(), asker);
        let facts = own.facts().expect("it answers");
        assert_eq!(facts.shell.as_deref(), shell, "{address}");
    }
}

#[test]
fn a_refusal_says_why() {
    for (status, body, refusal) in [
        (200, "<html>", Refusal::Unknown),
        (302, "", Refusal::Unknown),
        (401, r#"{"message":"401 Unauthorized"}"#, Refusal::SignIn),
        (403, r#"{"error":"insufficient_scope"}"#, Refusal::Reach),
        (
            500,
            r#"{"message":"Later"}"#,
            Refusal::Said("Later".to_owned()),
        ),
        (502, "", Refusal::Said("HTTP 502".to_owned())),
    ] {
        let asker: Asker = Arc::new(move |_: &Request| {
            Ok(Answer {
                status,
                body: body.as_bytes().to_vec(),
            })
        });
        let own = Account::new(Service::GitLab, site("git.example.org"), mara(), asker);
        assert_eq!(own.facts(), Err(refusal), "{status} {body}");
    }
    let (own, _) = account(Service::GitLab, "git.example.org", &[]);
    assert_eq!(own.facts(), Err(Refusal::Silent(SystemError::Unreachable)));
}

#[test]
fn projects_come_in_several_lists_and_have_plain_paths() {
    assert_eq!(AT_ONCE, 3);
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[
            (
                "/user/repos?sort=pushed&per_page=3&page=1",
                200,
                r#"[{"full_name":"mara/tides","private":true,"clone_url":"ext::sh",
                     "pushed_at":"1970-01-01T00:01:01Z"},
                    {"full_name":"mara/../../x","private":false},
                    {"full_name":"harbor/.github","private":false}]"#,
            ),
            (
                "/user/repos?sort=pushed&per_page=3&page=2",
                200,
                r#"[{"full_name":"mara/old","private":false}]"#,
            ),
        ],
    );
    let mut expected = [
        listed("mara/tides", Visibility::Private),
        listed("harbor/.github", Visibility::Public),
        listed("mara/old", Visibility::Public),
    ];
    expected[0].at = Some(61);
    assert_eq!(github.projects(), Ok(expected.to_vec()));
    assert_eq!(asked.lock().expect("no panic").len(), 2);
    // The address is never one that the server says.
    assert_eq!(
        site("example.org/git").address_of("mara/tides"),
        "https://example.org/git/mara/tides.git"
    );
    let (gitlab, asked) = account(
        Service::GitLab,
        "git.example.org:8443",
        &[(
            "/api/v4/projects?membership=true",
            200,
            r#"[{"path_with_namespace":"sea/north/tides","visibility":"internal",
                 "last_activity_at":"1970-01-01T00:00:02.500Z"},
                {"path_with_namespace":"mara/a","visibility":"public"}]"#,
        )],
    );
    let mut expected = [
        listed("sea/north/tides", Visibility::Internal),
        listed("mara/a", Visibility::Public),
    ];
    expected[0].at = Some(2);
    assert_eq!(gitlab.projects(), Ok(expected.to_vec()));
    let asked = asked.lock().expect("no panic");
    assert!(
        asked[0].starts_with("git.example.org/api/v4/projects?"),
        "{asked:?}"
    );
    // A page for people says nothing of projects.
    let (gitlab, _) = account(
        Service::GitLab,
        "git.example.org",
        &[("/api/v4/projects", 200, "<html>Sign in first</html>")],
    );
    assert_eq!(gitlab.projects(), Err(Refusal::Unknown));
}

#[test]
fn a_path_of_a_project_has_plain_signs() {
    for path in ["a/b", "a/b-c.d_e", "a/b/c", "a/.b", "A1/b"] {
        assert!(is_path(path), "{path}");
    }
    for path in [
        "", "a", "a/", "/a", "a//b", "-a/b", "../a", "a/..", "a/b c", "a/b?c", "a\\b/c", "a:b/c",
    ] {
        assert!(!is_path(path), "{path}");
    }
}

#[test]
fn a_new_project_is_private_or_public_as_asked() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[(
            "/user/repos",
            201,
            r#"{"full_name":"mara/two-seas","private":true}"#,
        )],
    );
    assert_eq!(
        github.create(&new("two seas", Visibility::Private)),
        Ok(listed("mara/two-seas", Visibility::Private))
    );
    assert_eq!(
        asked.lock().expect("no panic")[..],
        [r#"api.github.com/user/repos {"name":"two seas","private":true}"#]
    );
    let (gitlab, asked) = account(
        Service::GitLab,
        "gitlab.com",
        &[(
            "/api/v4/projects",
            201,
            r#"{"path_with_namespace":"mara/tides","visibility":"public"}"#,
        )],
    );
    assert_eq!(
        gitlab.create(&new("tides", Visibility::Public)),
        Ok(listed("mara/tides", Visibility::Public))
    );
    assert_eq!(
        asked.lock().expect("no panic")[..],
        [r#"gitlab.com/api/v4/projects {"name":"tides","visibility":"public"}"#]
    );
    // What is wrong with the name is told in the words of the server.
    let (github, _) = account(
        Service::GitHub,
        "github.com",
        &[(
            "/user/repos",
            422,
            r#"{"message":"Repository creation failed.","errors":[{"resource":"Repository",
                "code":"custom","field":"name","message":"name already exists on this account"}]}"#,
        )],
    );
    let told = "Repository creation failed.\nname already exists on this account";
    assert_eq!(
        github.create(&new("tides", Visibility::Private)),
        Err(Refusal::Said(told.to_owned()))
    );
    let (gitlab, _) = account(
        Service::GitLab,
        "gitlab.com",
        &[(
            "/api/v4/projects",
            400,
            r#"{"message":{"name":["has already been taken"],"path":["is too long","is odd"],
                "limit_reached":[]}}"#,
        )],
    );
    let told = "name has already been taken\npath is too long\npath is odd";
    assert_eq!(
        gitlab.create(&new("tides", Visibility::Private)),
        Err(Refusal::Said(told.to_owned()))
    );
}

#[test]
fn a_new_project_can_belong_to_a_group_or_an_organization() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[
            (
                "/user/repos?affiliation=organization_member&sort=pushed&per_page=3&page=1",
                200,
                r#"[{"owner":{"login":"harbor","type":"Organization"}},
                    {"owner":{"login":"ole","type":"User"}},
                    {"owner":{"login":"harbor","type":"Organization"}}]"#,
            ),
            (
                "/user/repos?affiliation=organization_member&sort=pushed&per_page=3&page=2",
                200,
                r#"[{"owner":{"login":"a/../b","type":"Organization"}},
                    {"owner":{"login":"Sea-2","type":"Organization"}}]"#,
            ),
            (
                "/orgs/harbor/repos",
                201,
                r#"{"full_name":"harbor/tides","private":true}"#,
            ),
        ],
    );
    let owners = github.owners().expect("they are listed");
    let paths: Vec<&str> = owners.iter().map(|own| &*own.path).collect();
    assert_eq!(paths, ["harbor", "Sea-2"]);
    assert_eq!(owners[0], Owner::named("harbor").expect("a name"));
    let mut wanted = new("tides", Visibility::Private);
    wanted.owner = owners.into_iter().next();
    let made = github.create(&wanted).expect("it is made");
    assert_eq!(made, listed("harbor/tides", Visibility::Private));
    let last = asked.lock().expect("no panic").pop();
    let told = r#"api.github.com/orgs/harbor/repos {"name":"tides","private":true}"#;
    assert_eq!(last.as_deref(), Some(told));
    for name in ["", "a b", "a/b", "../a", "-a", "a?b", "ä"] {
        assert_eq!(Owner::named(name), None, "{name}");
    }
    // A group has a number, and one can be closed for new projects, or not public itself.
    let (gitlab, asked) = account(
        Service::GitLab,
        "git.example.org",
        &[
            (
                "/api/v4/groups?min_access_level=30&order_by=path&per_page=3&page=1",
                200,
                r#"[{"id":7,"full_path":"sea","visibility":"public","project_creation_level":"noone"},
                    {"id":8,"full_path":"sea/north","visibility":"internal"}]"#,
            ),
            (
                "/api/v4/projects",
                201,
                r#"{"path_with_namespace":"sea/north/tides","visibility":"internal"}"#,
            ),
        ],
    );
    let owners = gitlab.owners().expect("they are listed");
    let [own] = &owners[..] else {
        panic!("{owners:?}")
    };
    assert_eq!(
        (&*own.path, own.widest),
        ("sea/north", Visibility::Internal)
    );
    let mut wanted = new("tides", Visibility::Internal);
    wanted.owner = Some(own.clone());
    let made = gitlab.create(&wanted).expect("it is made");
    assert_eq!(made, listed("sea/north/tides", Visibility::Internal));
    let last = asked.lock().expect("no panic").pop();
    let told = r#"{"name":"tides","visibility":"internal","namespace_id":8}"#;
    assert!(last.is_some_and(|last| last.ends_with(told)));
}

#[test]
fn a_gitlab_finds_projects_by_a_few_letters() {
    const FOUND: &[(&str, u16, &str)] = &[(
        "/api/v4/projects?",
        200,
        r#"[{"path_with_namespace":"sea/north/tides","visibility":"internal"}]"#,
    )];
    for (host, member) in [("gitlab.com", "membership=true&"), ("git.example.org", "")] {
        let (gitlab, asked) = account(Service::GitLab, host, FOUND);
        let found = gitlab.search("the tide&x=1").expect("it finds some");
        assert_eq!(found, [listed("sea/north/tides", Visibility::Internal)]);
        let asked = asked.lock().expect("no panic");
        let path = format!("{host}/api/v4/projects?{member}search=the%20tide%26x%3D1&search_");
        assert!(asked[0].starts_with(&path), "{asked:?}");
    }
    let (github, asked) = account(Service::GitHub, "github.com", FOUND);
    assert_eq!(github.search("tide"), Ok(Vec::new()));
    assert_eq!(asked.lock().expect("no panic").len(), 0);
}

fn opened(number: u64, title: &str, branch: &str, checks: Checks) -> Opened {
    Opened {
        number,
        title: title.to_owned(),
        author: "mara".to_owned(),
        branch: branch.to_owned(),
        is_of_fork: false,
        into: "main".to_owned(),
        is_draft: false,
        checks,
        at: None,
    }
}

#[test]
fn open_requests_have_their_checks() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[(
            "/graphql",
            200,
            r#"{"data":{"repository":{"pullRequests":{"nodes":[
                {"number":12,"title":"Tides of\u001b[31m a \u202eweek","isDraft":false,
                 "headRefName":"feature/week","isCrossRepository":false,"author":{"login":"mara"},
                 "baseRefName":"main","updatedAt":"1970-01-01T00:02:00Z",
                 "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}},
                {"number":11,"title":"Draft","isDraft":true,"headRefName":"main","baseRefName":"main",
                 "isCrossRepository":true,"author":null,
                 "commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}},
                {"number":10,"title":"Bad branch","headRefName":"--upload-pack=x","baseRefName":"main"},
                {"number":9,"title":"Bad target","headRefName":"a","baseRefName":"--x"}]}}},
                "errors":[{"type":"FORBIDDEN","message":"Resource not accessible"}]}"#,
        )],
    );
    let expected = [
        Opened {
            at: Some(120),
            ..opened(
                12,
                "Tides of a \u{202E}week",
                "feature/week",
                Checks::Passed,
            )
        },
        Opened {
            author: String::new(),
            is_of_fork: true,
            is_draft: true,
            ..opened(11, "Draft", "main", Checks::None)
        },
    ];
    assert_eq!(github.requests("mara/tides"), Ok(expected.to_vec()));
    let asked = asked.lock().expect("no panic").remove(0);
    assert!(
        asked.ends_with(r#""variables":{"owner":"mara","name":"tides"}}"#),
        "{asked}"
    );
    let (gitlab, asked) = account(
        Service::GitLab,
        "git.example.org",
        &[(
            "/api/graphql",
            200,
            r#"{"data":{"project":{"mergeRequests":{"nodes":[
                {"iid":"7","title":"One","draft":false,"sourceBranch":"one","sourceProjectId":3,
                 "targetBranch":"main",
                 "targetProjectId":3,"author":{"username":"mara"},
                 "headPipeline":{"status":"WAITING_FOR_RESOURCE"}},
                {"iid":"6","title":"Two","draft":false,"sourceBranch":"two","sourceProjectId":3,
                 "targetBranch":"main",
                 "targetProjectId":3,"author":{"username":"mara"},
                 "headPipeline":{"status":"FAILED"}}]}}}}"#,
        )],
    );
    let expected = [
        opened(7, "One", "one", Checks::Running),
        opened(6, "Two", "two", Checks::Failed),
    ];
    assert_eq!(gitlab.requests("sea/north/tides"), Ok(expected.to_vec()));
    let asked = asked.lock().expect("no panic").remove(0);
    assert!(
        asked.starts_with("git.example.org/api/graphql")
            && asked.ends_with(r#""variables":{"path":"sea/north/tides"}}"#),
        "{asked}"
    );
}

/// The checks of a request as a line each: how it stands, how long it took and its page.
fn lines_of(checks: &[Check]) -> Vec<String> {
    let line = |own: &Check| {
        let numbers = (own.took.unwrap_or(-1), own.page.unwrap_or(0));
        format!(
            "{:?} {} {} {}",
            own.standing, own.name, numbers.0, numbers.1
        )
    };
    checks.iter().map(line).collect()
}

const HEAD: &str = "7ba0e7e72dc296224caf1c3edc3059e69e34aef9";

#[test]
fn github_tells_all_of_a_request() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[
            (
                "/graphql",
                200,
                r##"{"data":{"repository":{"pullRequest":{"number":12,"title":"Tides","isDraft":false,
                "state":"MERGED","body":"# Tides\r\n\r\n- one\u001b[31m\n\ttwo",
                "headRefName":"feature/week","headRefOid":"7BA0E7E72DC296224CAF1C3EDC3059E69E34AEF9",
                "baseRefName":"main","baseRef":{"target":{"oid":"1111111111111111111111111111111111111111"}},
                "isCrossRepository":false,"author":{"login":"mara"},
                "latestReviews":{"nodes":[{"state":"APPROVED","author":{"login":"ole"}},
                    {"state":"CHANGES_REQUESTED","author":{"login":"svea"}},
                    {"state":"COMMENTED","author":{"login":"jan"}},
                    {"state":"DISMISSED","author":{"login":"kim"}},
                    {"state":"APPROVED","author":null}]},
                "reviewRequests":{"nodes":[
                    {"requestedReviewer":{"__typename":"User","login":"svea"}},
                    {"requestedReviewer":{"__typename":"Team"}},{"requestedReviewer":{}},
                    {"requestedReviewer":{"__typename":"Team"}}]},
                "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE",
                    "contexts":{"nodes":[
                    {"__typename":"CheckRun","databaseId":5,"name":"build","status":"COMPLETED",
                     "conclusion":"SUCCESS","startedAt":"2026-12-29T10:00:00Z",
                     "completedAt":"2026-12-29T10:01:12Z"},
                    {"__typename":"CheckRun","databaseId":6,"name":"lint","status":"COMPLETED",
                     "conclusion":"NEUTRAL"},
                    {"__typename":"CheckRun","databaseId":7,"name":"test","status":"COMPLETED",
                     "conclusion":"TIMED_OUT"},
                    {"__typename":"CheckRun","databaseId":8,"name":"pack","status":"QUEUED"},
                    {"__typename":"CheckRun","databaseId":9,"name":"docs","status":"IN_PROGRESS"},
                    {"__typename":"CheckRun","name":"old","status":"COMPLETED",
                     "conclusion":"CANCELLED"},
                    {"__typename":"StatusContext","context":"ci/other","state":"SUCCESS"},
                    {"__typename":"StatusContext","context":"ci/late","state":"PENDING"}
                    ]}}}}]}}}}}"##,
            ),
            (
                "/repos/mara/tides/pulls/12/requested_reviewers",
                200,
                r#"{"users":[{"login":"svea"}],"teams":[{"name":"pilots","slug":"p"},{"slug":"q"}]}"#,
            ),
        ],
    );
    let own = github.request("mara/tides", 12).expect("it is told");
    assert_eq!(
        own.opened,
        opened(12, "Tides", "feature/week", Checks::Failed)
    );
    assert_eq!((own.stage, &*own.head), (Stage::Merged, HEAD));
    assert_eq!(own.base, "1".repeat(40));
    assert_eq!(own.text, "# Tides\n\n- one\n\ttwo\n");
    // What needs somebody comes first.
    assert_eq!(
        lines_of(&own.checks),
        [
            "Failed test -1 7",
            "Running docs -1 9",
            "Running ci/late -1 0",
            "Waiting pack -1 8",
            "Passed build 72 5",
            "Skipped lint -1 6",
            "Canceled old -1 0",
            "Passed ci/other -1 0",
        ]
    );
    let reviews = own.reviews.iter();
    let reviews: Vec<_> = reviews.map(|own| (&*own.who, own.opinion)).collect();
    assert_eq!(
        reviews,
        [
            ("ole", Opinion::Approved),
            ("jan", Opinion::Commented),
            ("svea", Opinion::Asked),
            ("pilots", Opinion::Asked),
            // The server says of the other team no more than that it is one.
            ("Team", Opinion::Asked),
        ]
    );
    let asked = std::mem::take(&mut *asked.lock().expect("no panic"));
    let told = r#""variables":{"owner":"mara","name":"tides","number":12}}"#;
    assert!(asked[0].ends_with(told), "{asked:?}");
    let teams = "api.github.com/repos/mara/tides/pulls/12/requested_reviewers";
    assert_eq!(asked[1..], [teams]);
}

/// Without a permission for organizations, which the editor does not ask for, GitHub refuses
/// a whole question that wants the name of a team or of an organization.
#[test]
fn github_is_asked_for_nothing_that_takes_another_permission() {
    let (github, asked) = account(
        Service::GitHub,
        "github.com",
        &[("/graphql", 200, r#"{"data":{"repository":null}}"#)],
    );
    assert_eq!(github.request("mara/tides", 12), Err(Refusal::Unknown));
    assert_eq!(github.requests("mara/tides"), Err(Refusal::Unknown));
    let asked = asked.lock().expect("no panic");
    assert_eq!(asked.len(), 2);
    for question in &*asked {
        for word in [
            "on Team",
            "on Organization",
            "organization",
            "teams",
            "slug",
        ] {
            assert!(!question.contains(word), "{word}: {question}");
        }
    }
}

/// Whatever a server sends, the editor keeps no more of it than it asked for and can show.
#[test]
fn a_server_cannot_fill_the_lists_without_end() {
    let long = "x".repeat(50_000);
    let projects: Vec<String> = (0..5_000)
        .map(|number| format!(r#"{{"full_name":"mara/p-{number}"}}"#))
        .collect();
    let projects = format!("[{}]", projects.join(","));
    let request = format!(
        r#"{{"number":1,"title":"{long}","headRefName":"a","baseRefName":"main",
            "author":{{"login":"{long}"}}}}"#
    );
    let requests = vec![request; 300].join(",");
    let requests =
        format!(r#"{{"data":{{"repository":{{"pullRequests":{{"nodes":[{requests}]}}}}}}}}"#);
    let user = format!(r#"{{"login":"{long}"}}"#);
    let asker: Asker = Arc::new(move |request: &Request| {
        let body = match &*request.path {
            "/graphql" => &requests,
            "/user" => &user,
            _ => &projects,
        };
        Ok(Answer {
            status: 200,
            body: body.as_bytes().to_vec(),
        })
    });
    let github = Account::new(Service::GitHub, site("github.com"), mara(), asker);
    assert_eq!(github.projects().expect("a list").len(), 5 * 100);
    let requests = github.requests("mara/tides").expect("a list");
    assert_eq!(requests.len(), 100);
    let own = &requests[0];
    assert_eq!((own.title.len(), own.author.len()), (1_000, 1_000));
    assert_eq!(github.facts().expect("a user").name.len(), 1_000);
}

#[test]
fn gitlab_tells_all_of_a_request() {
    let (gitlab, _) = account(
        Service::GitLab,
        "git.example.org",
        &[(
            "/api/graphql",
            200,
            r#"{"data":{"project":{"mergeRequest":{"iid":"7","title":"One","draft":false,
                "state":"opened","description":null,"sourceBranch":"one","targetBranch":"main",
                "diffHeadSha":"7ba0e7e72dc296224caf1c3edc3059e69e34aef9",
                "diffRefs":{"baseSha":"2222222222222222222222222222222222222222"},
                "sourceProjectId":3,"targetProjectId":3,"author":{"username":"mara"},
                "approvedBy":{"nodes":[{"username":"ole"},{"username":"jan"}]},
                "reviewers":{"nodes":[
                    {"username":"ole","mergeRequestInteraction":{"reviewState":"UNREVIEWED"}},
                    {"username":"svea","mergeRequestInteraction":{"reviewState":"REQUESTED_CHANGES"}},
                    {"username":"kim","mergeRequestInteraction":null}]},
                "headPipeline":{"status":"RUNNING","jobs":{"nodes":[
                    {"id":"gid://gitlab/Ci::Build/31","name":"build","status":"SUCCESS",
                     "duration":72,"allowFailure":false},
                    {"id":"gid://gitlab/Ci::Build/32","name":"lint","status":"FAILED",
                     "duration":4,"allowFailure":true},
                    {"id":"gid://gitlab/Ci::Bridge/33","name":"other","status":"CREATED",
                     "duration":null,"allowFailure":false},
                    {"id":"gid://gitlab/Ci::Build/34","name":"ship","status":"MANUAL"},
                    {"id":"gid://gitlab/Ci::Build/35","name":"test","status":"FAILED"}]}}}}}}"#,
        )],
    );
    let own = gitlab.request("sea/tides", 7).expect("it is told");
    assert_eq!(own.opened, opened(7, "One", "one", Checks::Running));
    assert_eq!((own.stage, &*own.head, &*own.text), (Stage::Open, HEAD, ""));
    assert_eq!(own.base, "2".repeat(40));
    assert_eq!(
        lines_of(&own.checks),
        [
            "Failed test -1 35",
            "Waiting other -1 0",
            "Manual ship -1 34",
            "Passed build 72 31",
            "Allowed lint 4 32",
        ]
    );
    let reviews = own.reviews.iter();
    let reviews: Vec<_> = reviews.map(|own| (&*own.who, own.opinion)).collect();
    assert_eq!(
        reviews,
        [
            ("ole", Opinion::Approved),
            ("svea", Opinion::Refused),
            ("kim", Opinion::Asked),
            ("jan", Opinion::Approved),
        ]
    );
}

/// A server of a few years ago does not know all of what is asked for, and refuses the
/// whole question then.
#[test]
fn an_older_gitlab_is_asked_for_less() {
    let asked = Asked::default();
    let told = Arc::clone(&asked);
    let asker: Asker = Arc::new(move |request: &Request| {
        let body = request.body.clone().unwrap_or_default();
        let is_whole = body.contains("reviewers");
        told.lock().expect("no panic").push(body);
        let answer = if is_whole {
            r#"{"errors":[{"message":"Field 'reviewers' doesn't exist on type 'MergeRequest'"}]}"#
        } else {
            r#"{"data":{"project":{"mergeRequest":{"iid":"7","title":"One","draft":false,
                "state":"closed","description":"Text","sourceBranch":"one","targetBranch":"main",
                "diffHeadSha":"--upload-pack=x","sourceProjectId":3,"targetProjectId":3,
                "author":{"username":"mara"},"headPipeline":null}}}}"#
        };
        Ok(Answer {
            status: 200,
            body: answer.as_bytes().to_vec(),
        })
    });
    let gitlab = Account::new(Service::GitLab, site("git.example.org"), mara(), asker);
    let own = gitlab.request("sea/tides", 7).expect("it is told");
    assert_eq!(
        (own.stage, &*own.head, &*own.text),
        (Stage::Closed, "", "Text\n")
    );
    assert!(own.checks.is_empty() && own.reviews.is_empty());
    assert_eq!(asked.lock().expect("no panic").len(), 2);
}

#[test]
fn a_project_that_the_server_does_not_know_is_told_apart() {
    for (body, refusal) in [
        (
            r#"{"data":{"repository":null},"errors":[{"type":"NOT_FOUND","path":["repository"],
                "message":"Could not resolve to a Repository with the name 'a/b'."}]}"#,
            Refusal::Unknown,
        ),
        (r#"{"data":{"project":null}}"#, Refusal::Unknown),
        (
            r#"{"errors":[{"message":"Something went wrong"}]}"#,
            Refusal::Said("Something went wrong".to_owned()),
        ),
    ] {
        let asker: Asker = Arc::new(move |_: &Request| {
            Ok(Answer {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        });
        let own = Account::new(Service::GitHub, site("github.com"), mara(), asker);
        assert_eq!(own.requests("a/b"), Err(refusal), "{body}");
    }
}

/// A server can send any number of words of any length.
#[test]
fn a_few_words_of_a_server_are_enough() {
    let read = |text: &str| Json::read(text).expect("JSON");
    let answer = read(r#"{"message":{"name":["is taken","is taken"],"path":["is wrong"]}}"#);
    assert_eq!(words_in(&answer), ["name is taken", "path is wrong"]);
    let answer = read(r#"{"message":"Bad","errors":[{"message":"One"},"Two",{"other":"x"}]}"#);
    assert_eq!(words_in(&answer), ["Bad", "One", "Two"]);
    let many: Vec<String> = (0..40_000)
        .map(|number| format!("{{\"message\":\"{number}\"}}"))
        .collect();
    let words = words_in(&read(&format!("{{\"errors\":[{}]}}", many.join(","))));
    assert_eq!(words, ["0", "1", "2", "3", "4", "5", "6", "7"]);
    let mut nested = format!("\"{}\"", "\u{E4}".repeat(9_000));
    for _ in 0..30 {
        nested = format!("{{\"message\":{{\"{}\":{nested}}}}}", "f".repeat(500));
    }
    let words = words_in(&read(&nested));
    assert!(words.len() == 1 && words[0].chars().count() == 200);
}

/// A server can say what it wants: no list counts beyond what was asked for, and nothing in
/// a text steers what shows it.
#[test]
fn an_answer_has_its_bounds() {
    let read = |text: &str| Json::read(text).expect("JSON");
    let many = vec!["{}"; 150].join(",");
    let node = read(&format!(r#"{{"checks":{{"nodes":[{many}]}},"none":{{}}}}"#));
    assert_eq!(requests::nodes(&node, "checks").len(), 100);
    assert_eq!(requests::nodes(&node, "none").len(), 0);
    let node = read(r#"{"body":"a\u0007\tb\r\n\u001b[31mred\u009b\n"}"#);
    assert_eq!(requests::description(&node, "body"), "a\tb\nred\n");
}

/// A server that the user has signed in to can say anything.
#[test]
fn a_damaged_answer_is_taken_soon() {
    const GITHUB: &str = r##"{"login":"mara","installed_version":"3.15","data":{"repository":{
        "pullRequests":{"nodes":[{"number":12,"title":"Tides","isDraft":false,"headRefName":"a",
        "baseRefName":"main","updatedAt":"1970-01-01T00:02:00Z","author":{"login":"mara"}}]},
        "pullRequest":{"number":12,"title":"Tides","isDraft":false,"state":"MERGED","body":"# T\n",
        "headRefName":"a","headRefOid":"7BA0E7E72DC296224CAF1C3EDC3059E69E34AEF9","baseRefName":"main",
        "baseRef":{"target":{"oid":"1111111111111111111111111111111111111111"}},
        "latestReviews":{"nodes":[{"state":"APPROVED","author":{"login":"ole"}}]},
        "reviewRequests":{"nodes":[{"requestedReviewer":{"__typename":"Team"}}]},
        "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE","contexts":{"nodes":[
        {"__typename":"CheckRun","databaseId":5,"name":"build","status":"COMPLETED","conclusion":
        "SUCCESS","startedAt":"2026-12-29T10:00:00Z","completedAt":"2026-12-29T10:01:12Z"}]}}}}]}}}}}"##;
    const GITLAB: &str = r#"{"username":"mlund","version":"17.6.1-ee","scopes":["api"],"expires_at":
        "2027-03-12","data":{"project":{"mergeRequests":{"nodes":[{"iid":"7","title":"One","draft":
        false,"sourceBranch":"one","sourceProjectId":3,"targetProjectId":3,"targetBranch":"main"}]},
        "mergeRequest":{"iid":"7","title":"One","draft":false,"state":"opened","description":"x",
        "sourceBranch":"one","sourceProjectId":3,"targetProjectId":3,"targetBranch":"main",
        "diffRefs":{"headSha":"7ba0e7e72dc296224caf1c3edc3059e69e34aef9","startSha":"11"},
        "approvedBy":{"nodes":[{"username":"ole"}]},"reviewers":{"nodes":[{"username":"svea"}]},
        "headPipeline":{"status":"FAILED","jobs":{"nodes":[{"id":"gid://gitlab/Ci::Build/5","name":
        "build","status":"SUCCESS","duration":72,"allowFailure":false}]}}}}}}"#;
    for (service, host, sample) in [
        (Service::GitHub, "github.example.org", GITHUB),
        (Service::GitLab, "git.example.org", GITLAB),
    ] {
        crate::testing::outlives(&[sample], 0x5E2, |text| {
            let body = text.to_vec();
            let asker: Asker = Arc::new(move |_: &Request| {
                let body = body.clone();
                Ok(Answer { status: 200, body })
            });
            let _ = found_at(&site(host), &asker);
            let own = Account::new(service, site(host), mara(), asker);
            let _ = (own.facts(), own.projects(), own.owners());
            let _ = (own.requests("mara/tides"), own.request("mara/tides", 12));
        });
    }
}
