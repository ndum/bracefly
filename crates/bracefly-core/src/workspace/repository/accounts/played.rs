//! The servers of the user as a test plays them: what they tell a program comes from a
//! list of answers, and `git` reaches their repositories through a script in the place of
//! ssh. The sign-ins are in a store of Git's own, in a file of the test.

use std::sync::{Arc, Mutex};

use super::super::super::driven::Driven;
use super::super::super::{Keys, Workspace};
use crate::system_error::SystemError;
use crate::testing::{Trial, environment_for_git, real_starter};
use crate::ui::{Command, Event, Key};
use crate::web::{Answer, Asker, Request};

/// What a server says: to which start of a path, to what comes with it, with which number,
/// and in which words.
type Said = (String, String, u16, String);

/// The servers as the test plays them.
#[derive(Clone, Default)]
pub(in crate::workspace) struct Played {
    /// The start of a path with the host before it and what has to come with it, the number
    /// and the text of its answer.
    answers: Arc<Mutex<Vec<Said>>>,
    /// What was asked with a sign-in: the token, and the host with the path.
    asked: Arc<Mutex<Vec<String>>>,
    /// What was asked without one.
    asked_by_nobody: Arc<Mutex<Vec<String>>>,
    /// What came with that.
    sent: Arc<Mutex<Vec<String>>>,
    /// What every request meets instead of an answer.
    pub(in crate::workspace) trouble: Arc<Mutex<Option<SystemError>>>,
}

impl Played {
    pub(in crate::workspace) fn asker(&self) -> Asker {
        let own = self.clone();
        Arc::new(move |request: &Request| {
            let mut headers = request.headers.iter();
            let token = headers.find_map(|(_, value)| value.strip_prefix("Bearer "));
            let place = format!("{}{}", request.host, request.path);
            match token {
                Some(token) => {
                    let line = format!("{token} {place}");
                    own.asked.lock().expect("no panic").push(line);
                }
                None => own
                    .asked_by_nobody
                    .lock()
                    .expect("no panic")
                    .push(place.clone()),
            }
            if let Some(body) = &request.body {
                own.sent.lock().expect("no panic").push(body.clone());
            }
            if let Some(trouble) = own.trouble.lock().expect("no panic").clone() {
                return Err(trouble);
            }
            let answers = own.answers.lock().expect("no panic");
            let body = request.body.as_deref().unwrap_or_default();
            let fits = |(path, has, ..): &&Said| place.starts_with(path) && body.contains(has);
            let answer = answers.iter().find(fits);
            // A server that is there says so of what it does not have.
            let is_there = answers
                .iter()
                .any(|(path, ..)| path.starts_with(&request.host));
            let missing = is_there.then(|| (404, "<html>".to_owned()));
            let answer = answer.map(|(.., status, body)| (*status, body.clone()));
            let (status, body) = answer.or(missing).ok_or(SystemError::Unreachable)?;
            Ok(Answer {
                status,
                body: body.into_bytes(),
            })
        })
    }

    /// Has `path` answer so from now on.
    pub(in crate::workspace) fn says(&self, path: &str, status: u16, body: &str) {
        self.says_to((path, ""), status, body);
    }

    /// The same for a question in which `has` stands.
    pub(in crate::workspace) fn says_to(&self, (path, has): (&str, &str), status: u16, body: &str) {
        let answer = (path.to_owned(), has.to_owned(), status, body.to_owned());
        self.answers.lock().expect("no panic").insert(0, answer);
    }

    /// What was asked with a sign-in since the last time.
    pub(in crate::workspace) fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("no panic"))
    }

    /// What came with it.
    pub(in crate::workspace) fn sent(&self) -> Vec<String> {
        std::mem::take(&mut *self.sent.lock().expect("no panic"))
    }

    /// The same without one.
    pub(in crate::workspace) fn asked_by_nobody(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked_by_nobody.lock().expect("no panic"))
    }
}

/// The line that Git's own store has for a sign-in at `github.com`.
pub(in crate::workspace) fn stored(name: &str, secret: &str) -> String {
    let host = "github.com";
    format!("https://{name}:{secret}@{host}\n")
}

/// A window with a repository of one commit, whose Git keeps sign-ins and has one for
/// `github.com`, and the servers.
pub(in crate::workspace) fn with_store(test: &str) -> Option<(Trial, Driven, Played)> {
    let trial = Trial::new(&format!("accounts-{test}"))?;
    trial.write("a.txt", "one\n");
    trial.commit("First");
    let mut driven = Driven::of(Workspace::new());
    let mut environment = environment_for_git(&trial.place);
    let plain = |path: &str| trial.place.join(path).to_string_lossy().replace('\\', "/");
    trial.place.write(
        "ssh.sh",
        "cd \"$(dirname \"$0\")/servers\" && eval \"git $(echo \"${2#git-}\" | sed \"s#'/#'#\")\"\n",
    );
    for (name, value) in [
        ("GIT_SSH_COMMAND", format!("sh '{}'", plain("ssh.sh"))),
        ("GIT_SSH_VARIANT", "simple".to_owned()),
    ] {
        environment.variables.push((name.to_owned(), value));
    }
    driven.platform.environment = environment;
    driven.platform.real = Some(real_starter());
    let helper = format!("store --file '{}'", plain("store"));
    for (name, value) in [
        ("credential.helper", &*helper),
        ("url.ssh://github.com/.insteadOf", "https://github.com/"),
    ] {
        trial.act(&["config", "--global", name, value]);
    }
    trial.place.write("store", stored("mara", "first"));
    let played = Played::default();
    played.says("api.github.com/user", 200, r#"{"login":"mara"}"#);
    driven.platform.server = Some(played.asker());
    driven.workspace.open_folder(&trial.root());
    driven.workspace.keys = Keys::Text;
    driven.send(&Event::Tick);
    Some((trial, driven, played))
}

/// The same, once the user is signed in at `github.com`.
pub(in crate::workspace) fn signed_in(test: &str) -> Option<(Trial, Driven, Played)> {
    let (trial, mut driven, played) = with_store(test)?;
    driven.run(Command::SignIn);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(driven.workspace.known_servers().len(), 1);
    // The dialog says that it worked, and Enter closes it.
    driven.key(Key::Enter);
    assert!(driven.workspace.dialog.is_none());
    played.asked();
    Some((trial, driven, played))
}

/// Goes on until nothing is done any more.
pub(in crate::workspace) fn settle(driven: &mut Driven) {
    for _ in 0..20 {
        driven.workspace.versions.has_rested();
        driven.send(&Event::Tick);
        let workspace = &driven.workspace;
        let is_done = !workspace.is_acting() && !workspace.is_signing_in();
        if is_done && !workspace.is_cloning() && workspace.versions.is_settled() {
            return;
        }
    }
    panic!(
        "it never ends: {:?}",
        driven.workspace.name_of_what_goes_on()
    );
}

/// A bare repository on the server, at `path` of `github.com`.
pub(in crate::workspace) fn on_server(trial: &Trial, path: &str) -> String {
    let place = format!("../servers/{path}.git");
    trial.act(&["init", "--bare", &place]);
    place
}
