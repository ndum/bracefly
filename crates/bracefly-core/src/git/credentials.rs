//! The sign-ins at servers. The editor keeps none: it asks the store of the user's own
//! Git, through the programs that the configuration of the user names for that, such as
//! the credential manager on Windows and the keychain on macOS. They can ask the user
//! themselves, in a window or in the browser. The configuration of a repository has no
//! say, because the calls run outside of any.

use std::ffi::OsString;
use std::fmt;

use super::sites::Site;
use super::{Failure, Git, Task};

/// The variables with which the programs that keep the sign-ins ask nobody.
const SILENT: [(&str, &str); 3] = [
    ("GCM_INTERACTIVE", "never"),
    ("GIT_ASKPASS", ""),
    ("SSH_ASKPASS", ""),
];

/// A sign-in at a server.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SignIn {
    name: String,
    /// The password, or the token that stands for it.
    secret: String,
}

/// The secret shows nowhere.
impl fmt::Debug for SignIn {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "SignIn({})", self.name)
    }
}

impl SignIn {
    /// One of the user `name`. Neither can hold the end of a line, which would say
    /// something else to the store.
    pub(crate) fn of(name: &str, secret: &str) -> Option<Self> {
        let is_one = |text: &str| !text.is_empty() && !text.contains(char::is_control);
        (is_one(name) && is_one(secret)).then(|| Self {
            name: name.to_owned(),
            secret: secret.to_owned(),
        })
    }

    pub(super) fn secret(&self) -> &str {
        &self.secret
    }

    /// The name that the store has for the user.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether that is the name of somebody. A server takes any beside a token, and programs
    /// that get one have words of their own for it.
    pub(crate) fn has_user(&self) -> bool {
        const WORDS: [&str; 7] = [
            "git",
            "oauth2",
            "PersonalAccessToken",
            "private-token",
            "token",
            "x-access-token",
            "x-oauth-basic",
        ];
        !WORDS
            .iter()
            .any(|word| self.name.eq_ignore_ascii_case(word))
    }
}

/// Whether `host` can be the name of a server, with its port if it has one.
pub(crate) fn is_host(host: &str) -> bool {
    let (is_name, port) = if let Some(rest) = host.strip_prefix('[') {
        // An address with colons of its own stands in brackets.
        let (address, behind) = rest.split_once(']').unwrap_or(("", rest));
        let is_sign = |sign: char| sign.is_ascii_hexdigit() || ":.".contains(sign);
        let is_address = address.contains(':') && address.chars().all(is_sign);
        let port = behind.strip_prefix(':').unwrap_or_default();
        (is_address, (!behind.is_empty()).then_some(port))
    } else {
        let (name, port) = host
            .split_once(':')
            .map_or((host, None), |(name, port)| (name, Some(port)));
        let is_sign = |sign: char| sign.is_ascii_alphanumeric() || "-._".contains(sign);
        let is_whole = !name.is_empty() && !name.starts_with(['-', '.']) && !name.ends_with('.');
        (is_whole && name.chars().all(is_sign), port)
    };
    let is_port = |port: &str| port.parse::<u16>().is_ok_and(|port| port > 0);
    is_name && port.is_none_or(|port| is_port(port) && !port.starts_with('+'))
}

/// Whether `text`, which `git` said, means that the server does not know who asks.
pub(crate) fn lacks_sign_in(text: &str) -> bool {
    let signs = [
        "terminal prompts disabled",
        "could not read Username",
        "could not read Password",
        "Authentication failed",
        "Permission denied",
        "Host key verification failed",
    ];
    signs.iter().any(|sign| text.contains(sign))
}

/// The address that `git` names in `text`, where it says that it lacks a sign-in there: that
/// of the server, or of the project on it. What a server says itself does not count, and `git`
/// marks its lines.
pub(crate) fn server_in(text: &str) -> Option<Site> {
    const WORDS: [&str; 3] = [
        "could not read Username for '",
        "could not read Password for '",
        "Authentication failed for '",
    ];
    let lines = text.lines().map(str::trim_start);
    let mut lines = lines.filter(|line| !line.starts_with("remote:"));
    lines.find_map(|line| {
        let named = WORDS.iter().find_map(|words| {
            let at = line.find(words)? + words.len();
            line[at..].split('\'').next()
        })?;
        named.contains("://").then(|| Site::read(named))?
    })
}

/// Which sign-in at a server the store is asked about.
#[derive(Clone, Copy, Debug)]
enum Whose<'a> {
    /// Whichever it has.
    Any,
    /// That of the user with this name.
    User(&'a str),
    This(&'a SignIn),
}

/// What the store is told of the server at `site`, and `whose` sign-in there it is about.
/// `git` asks it by the host alone, whatever the path of a project is.
fn described(site: &Site, whose: Whose<'_>) -> Vec<u8> {
    let scheme = if site.is_plain() { "http" } else { "https" };
    let mut text = format!("protocol={scheme}\nhost={}\n", site.host());
    match whose {
        Whose::Any => {}
        Whose::User(name) => text.push_str(&format!("username={name}\n")),
        Whose::This(SignIn { name, secret }) => {
            text.push_str(&format!("username={name}\npassword={secret}\n"));
        }
    }
    text.push('\n');
    text.into_bytes()
}

/// The sign-in in `output`, what the store says.
fn read(output: &str) -> Option<SignIn> {
    let field = |wanted: &str| {
        let mut fields = output.lines().filter_map(|line| line.split_once('='));
        fields
            .find(|(name, _)| *name == wanted)
            .map(|(_, value)| value)
    };
    SignIn::of(field("username")?, field("password")?)
}

/// Runs the command `order` of the store for the server at `site` and `whose` sign-in there,
/// with the variables `own`.
fn ask(
    git: &Git,
    order: &str,
    (site, whose): (&Site, Whose<'_>),
    own: &[(&str, &str)],
    task: &Task,
) -> Result<String, Failure> {
    let arguments = ["credential", order].map(OsString::from);
    let input = described(site, whose);
    let told = git
        .apart(own)
        .act(&std::env::temp_dir(), &arguments, input, task);
    told.map(|told| told.output)
        .map_err(|failure| match failure {
            Failure::Said(code, text) => Failure::Said(code, without_secret(&text, whose)),
            other => other,
        })
}

/// `text`, in which a store says what went wrong, without the lines that repeat what it was
/// handed or what it has: it shows in a box.
fn without_secret(text: &str, whose: Whose<'_>) -> String {
    let secret = match whose {
        Whose::This(own) => Some(own.secret.as_str()),
        _ => None,
    };
    let is_open = |line: &&str| {
        let has_secret = secret.is_some_and(|secret| line.contains(secret));
        // The words of `git` itself for one that nobody has.
        let is_lacking = line.contains("could not read Password for '");
        !has_secret && (is_lacking || !line.to_lowercase().contains("password"))
    };
    let lines: Vec<&str> = text.lines().filter(is_open).collect();
    lines.join("\n")
}

/// The sign-in that the store has for the server at `site`. With `may_ask` the programs that
/// keep it can ask the user for one. `None` when there is none, or the user gives none.
///
/// # Errors
///
/// Why `git` does not say it.
pub(crate) fn find(
    git: &Git,
    site: &Site,
    may_ask: bool,
    task: &Task,
) -> Result<Option<SignIn>, Failure> {
    fill(git, (site, Whose::Any), may_ask, task)
}

/// The sign-in that the store has for the user `name` at the server at `site`. Another one
/// counts where it has none by that name: whoever signs in with a token can give any.
///
/// # Errors
///
/// Why `git` does not say it.
pub(crate) fn find_of(
    git: &Git,
    site: &Site,
    name: &str,
    task: &Task,
) -> Result<Option<SignIn>, Failure> {
    // The end of a line in it would say something else to the store.
    if !name.is_empty() && !name.contains(char::is_control) {
        let own = fill(git, (site, Whose::User(name)), false, task)?;
        if own.is_some() {
            return Ok(own);
        }
    }
    find(git, site, false, task)
}

fn fill(
    git: &Git,
    asked: (&Site, Whose<'_>),
    may_ask: bool,
    task: &Task,
) -> Result<Option<SignIn>, Failure> {
    let own: &[(&str, &str)] = if may_ask { &[] } else { &SILENT };
    match ask(git, "fill", asked, own, task) {
        Ok(output) => Ok(read(&output)),
        // Nobody has one, and nobody could be asked for it.
        Err(Failure::Said(_, text)) if lacks_sign_in(&text) => Ok(None),
        Err(failure) => Err(failure),
    }
}

/// Gives the store `sign_in` for the server at `site`. A Git without a program that keeps
/// sign-ins takes it and forgets it.
///
/// # Errors
///
/// Why `git` does not take it.
pub(crate) fn keep(git: &Git, site: &Site, sign_in: &SignIn) -> Result<(), Failure> {
    let task = Task::default();
    let own = (site, Whose::This(sign_in));
    ask(git, "approve", own, &SILENT, &task).map(|_| ())
}

/// Has the store forget `sign_in` at the server at `site`.
///
/// # Errors
///
/// Why `git` does not do it.
pub(crate) fn forget(git: &Git, site: &Site, sign_in: &SignIn) -> Result<(), Failure> {
    let task = Task::default();
    let own = (site, Whose::This(sign_in));
    ask(git, "reject", own, &SILENT, &task).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{SignIn, Whose, find, find_of, forget, is_host, keep};
    use super::{lacks_sign_in, read, server_in, without_secret};
    use crate::git::sites::Site;
    use crate::git::{Failure, Task};
    use crate::testing::Trial;

    #[test]
    fn a_sign_in_is_two_lines_and_its_secret_shows_nowhere() {
        let own = read("protocol=https\nusername=mara\npassword=a=b\nother=c\n");
        assert_eq!(own, SignIn::of("mara", "a=b"));
        assert_eq!(format!("{own:?}"), "Some(SignIn(mara))");
        for output in ["", "username=mara\n", "username=\npassword=a\n"] {
            assert_eq!(read(output), None, "{output}");
        }
        assert_eq!(SignIn::of("mara", "a\nhost=b"), None);
        assert_eq!(SignIn::of("mara\nhost=b", "a"), None);
    }

    #[test]
    fn what_a_store_says_of_its_trouble_holds_no_secret() {
        let own = SignIn::of("mara", "a=b").expect("a sign-in");
        let text = "warning: cannot store\npassword=c\nfatal: bad line: Password a\nunknown: a=b!\n\
                    try again";
        let left = without_secret(text, Whose::This(&own));
        assert_eq!(left, "warning: cannot store\ntry again");
        for whose in [Whose::Any, Whose::User("a=b")] {
            let left = without_secret(text, whose);
            assert_eq!(left, "warning: cannot store\nunknown: a=b!\ntry again");
        }
        // That nobody has one says no secret, and it is what the sign-in begins with.
        let text = "could not read Password for 'https://mara@git.example.org': no";
        assert_eq!(without_secret(text, Whose::User("mara")), text);
        let own = SignIn::of("mara", "git.example").expect("a sign-in");
        assert_eq!(without_secret(text, Whose::This(&own)), "");
    }

    #[test]
    fn a_server_has_a_name_of_plain_signs() {
        for host in [
            "github.com",
            "git.example.org:8443",
            "localhost",
            "[::1]:3000",
        ] {
            assert!(is_host(host), "{host}");
        }
        for host in [
            "",
            "-a",
            ".a",
            "a.",
            "a:",
            ":80",
            "a b",
            "a/b",
            "a\nusername=b",
            "ä.ch",
            "ext::sh",
            "a:b",
            "a:0",
            "a:+80",
            "a:65536",
            "a:80:90",
            "::1",
            "[]",
            "[::1",
            "[::1]3000",
            "[::1]:",
            "[a.ch]",
        ] {
            assert!(!is_host(host), "{host}");
        }
    }

    #[test]
    fn a_missing_sign_in_is_told_apart() {
        let password = "could not read Username for 'https://a.ch': terminal prompts disabled";
        let key = "git@example.org: Permission denied (publickey).\nCould not read from remote \
                   repository.";
        let behind = " ! [rejected]        main -> main (fetch first)\nfailed to push some refs";
        assert_eq!(
            [password, key, behind].map(lacks_sign_in),
            [true, true, false]
        );
        let refused = "Authentication failed for 'https://mara@Git.example.org:8443/a/b.git/'";
        let named = [password, refused, key].map(server_in);
        let named = named.map(|site| site.map(|site| site.shown()));
        let expected = ["a.ch", "git.example.org:8443/a/b.git"].map(str::to_owned);
        let [server, project] = expected.map(Some);
        assert_eq!(named, [server, project, None]);
        for (text, site) in [
            (
                "warning: x\ncould not read Password for 'http://mara@git.example.org:3000': no",
                Some("http://git.example.org:3000"),
            ),
            // What the server says, and an address of which nothing is said, are none.
            (
                "remote: could not read Username for 'https://b.ch': no",
                None,
            ),
            ("see 'https://b.ch' for more", None),
            ("could not read Username for 'b.ch': no", None),
            ("could not read Username for 'ftp://b.ch': no", None),
            (
                "remote: Authentication failed for 'https://b.ch'\nAuthentication failed for \
                 'https://a.ch'",
                Some("a.ch"),
            ),
        ] {
            let named = server_in(text).map(|site| site.shown());
            assert_eq!(named.as_deref(), site, "{text}");
        }
    }

    /// The store of Git that keeps them in a file, in the place of the one of the user.
    #[test]
    fn the_store_of_git_keeps_them() {
        let Some(trial) = Trial::new("credentials") else {
            return;
        };
        let (git, task) = (&trial.git, Task::default());
        let site = &Site::of("git.example.org").expect("a server");
        assert_eq!(find(git, site, false, &task), Ok(None));
        let file = trial.place.join("store");
        let helper = format!(
            "store --file '{}'",
            file.to_string_lossy().replace('\\', "/")
        );
        trial.act(&["config", "--global", "credential.helper", &helper]);
        let own = SignIn::of("mara", "a token").expect("a sign-in");
        assert_eq!(keep(git, site, &own), Ok(()));
        assert_eq!(find(git, site, false, &task), Ok(Some(own.clone())));
        let other = Site::of("other.example.org").expect("a server");
        assert_eq!(find(git, &other, false, &task), Ok(None));
        // What lies below a path of the host has the same sign-in.
        let below = Site::read("git.example.org/tools").expect("a server");
        assert_eq!(find(git, &below, false, &task), Ok(Some(own.clone())));
        // What is for a connection without encryption is for no other one.
        let [plain, safe] = ["http://localhost:3000", "localhost:3000"]
            .map(|place| Site::read(place).expect("a server"));
        assert_eq!(keep(git, &plain, &own), Ok(()));
        assert_eq!(find(git, &plain, false, &task), Ok(Some(own.clone())));
        assert_eq!(find(git, &safe, false, &task), Ok(None));
        // A name with something else in it is none of a server.
        assert_eq!(Site::of("a\nusername=b"), None);
        assert_eq!(forget(git, site, &own), Ok(()));
        assert_eq!(find(git, site, false, &task), Ok(None));
        // One that is broken can say what it has.
        trial.script("../broken", &trial.place.join("ran"));
        let says = "#!/bin/sh\necho 'password=hidden' >&2\necho 'no room' >&2\necho quit=1\n";
        trial.write("../broken", says);
        let broken = trial.place.join("broken");
        let broken = format!("!'{}'", broken.to_string_lossy().replace('\\', "/"));
        trial.act(&["config", "--global", "credential.helper", &broken]);
        let Err(Failure::Said(_, text)) = find(git, site, false, &task) else {
            panic!("it has one");
        };
        assert!(
            text.contains("no room") && !text.contains("hidden"),
            "{text}"
        );
        // Somebody can have named the user in the configuration and no password anywhere.
        trial.act(&["config", "--global", "credential.helper", &helper]);
        let name = "credential.https://git.example.org.username";
        trial.act(&["config", "--global", name, "ole"]);
        assert_eq!(find(git, site, false, &task), Ok(None));
        trial.act(&["config", "--global", "--unset", name]);
        // What is wrong with the configuration is no missing sign-in.
        trial.act(&["config", "--global", "credential.useHttpPath", "perhaps"]);
        let wrong = find(git, site, false, &task);
        assert!(matches!(wrong, Err(Failure::Said(..))), "{wrong:?}");
    }

    /// Of two users at one server the one counts who signed in, whichever the store has first.
    #[test]
    fn a_user_is_found_by_the_name() {
        let Some(trial) = Trial::new("credentials-users") else {
            return;
        };
        let (git, task) = (&trial.git, Task::default());
        let site = &Site::of("git.example.org").expect("a server");
        let file = trial.place.join("store");
        let helper = format!(
            "store --file '{}'",
            file.to_string_lossy().replace('\\', "/")
        );
        trial.act(&["config", "--global", "credential.helper", &helper]);
        let [ole, mara] = [("ole", "one"), ("mara", "two")]
            .map(|(name, secret)| SignIn::of(name, secret).expect("a sign-in"));
        for own in [&ole, &mara] {
            assert_eq!(keep(git, site, own), Ok(()));
        }
        let first = find(git, site, false, &task)
            .expect("the store")
            .expect("one");
        for own in [&ole, &mara] {
            let found = find_of(git, site, own.name(), &task);
            assert_eq!(found.as_ref(), Ok(&Some(own.clone())));
        }
        // By a name that the store has not, or that is none, it is whichever it has, and
        // never that of another server.
        let other = Site::of("other.example.org").expect("a server");
        let svea = SignIn::of("svea", "three").expect("a sign-in");
        assert_eq!(keep(git, &other, &svea), Ok(()));
        for name in ["svea", "", "svea\nhost=other.example.org"] {
            let found = find_of(git, site, name, &task);
            assert_eq!(found.as_ref(), Ok(&Some(first.clone())), "{name}");
        }
        // Only the one goes that is meant.
        assert_eq!(forget(git, site, &first), Ok(()));
        let left = if first == ole { mara } else { ole };
        assert_eq!(find(git, site, false, &task), Ok(Some(left)));
    }

    /// A program that a repository names is not asked, wherever the call runs.
    #[test]
    fn a_repository_has_no_say_in_it() {
        let Some(trial) = Trial::new("credentials-own") else {
            return;
        };
        let mark = trial.place.join("asked");
        let order = format!("!touch '{}' #", mark.to_string_lossy().replace('\\', "/"));
        trial.act(&["config", "credential.helper", &order]);
        let arguments = ["credential", "fill"].map(std::ffi::OsString::from);
        let input = b"protocol=https\nhost=git.example.org\n\n".to_vec();
        let task = Task::default();
        // In the folder of the repository itself it would run.
        let _ = trial
            .git
            .act(&trial.root(), &arguments, input.clone(), &task);
        assert!(mark.exists());
        std::fs::remove_file(&mark).expect("removed");
        let _ = { trial.git.apart(&[]) }.act(&trial.root(), &arguments, input, &task);
        assert!(!mark.exists());
    }
}
