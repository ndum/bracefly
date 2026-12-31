//! Tests of the dialog for signing in.

use super::super::super::describing_tests::described;
use super::super::super::driven::{Driven, whole_window, window};
use super::super::super::repository::accounts::played::{on_server, settle, stored, with_store};
use super::super::super::repository::accounts::{Server, Then};
use super::super::super::repository::acting::Plan;
use super::super::super::session::read_session;
use super::super::{Kind, Target, Why};
use super::{at_keys, back, let_go, press, said, says};
use crate::access::Span;
use crate::git::acts::Act;
use crate::git::hosts::Service;
use crate::git::sites::Site;
use crate::system_error::SystemError;
use crate::ui::{App, Command, Event, Key, PointerShape};

const DOTS: &str = "\u{2022}";

#[test]
fn a_sign_in_comes_from_the_store_of_git_and_stays_there() {
    let Some((_trial, mut driven, played)) = with_store("store") else {
        return;
    };
    driven.run(Command::SignIn);
    assert_eq!(
        said(&mut driven),
        [
            "Sign In",
            "Clone and create your own repositories, and view pull and merge requests.",
            "Service: GitHub",
            ">Server: github.com",
            "For GitHub Enterprise Server enter its address.",
            "[Use Access Token]",
            "[Cancel]",
            "[Sign In with Browser]",
        ]
    );
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(played.asked(), ["first api.github.com/user"]);
    assert_eq!(
        said(&mut driven),
        [
            "Sign In",
            "Signed in to github.com as mara.",
            "[Clone Repository]",
            ">[Done]",
        ]
    );
    let expected = Server::read("GitHub github.com mara").expect("a server");
    assert_eq!(
        driven.workspace.known_servers(),
        std::slice::from_ref(&expected)
    );
    let session = driven.workspace.editor.borrow().session_text();
    assert!(!session.contains("first"), "{session}");
    let session = read_session(&session).expect("a session");
    assert_eq!(session.servers, [expected]);
    driven.key(Key::Enter);
    assert!(driven.workspace.dialog.is_none());
    // The next one is for a server at which the user is not signed in.
    driven.run(Command::SignIn);
    let own = said(&mut driven);
    assert_eq!(own[2..4], ["Service: GitLab", "Server: gitlab.com"]);
    assert_eq!(own[5], ">Access Token: ");
    // Nothing went to a box of the system.
    assert_eq!((driven.errors().len(), driven.platform.infos.len()), (0, 0));
}

#[test]
fn the_keys_go_round_the_dialog_and_escape_gives_it_up() {
    let Some((_trial, mut driven, _)) = with_store("keys") else {
        return;
    };
    driven.run(Command::SignIn);
    let mut round = Vec::new();
    for _ in 0..5 {
        driven.key(Key::Tab);
        round.push(at_keys(&mut driven));
    }
    assert_eq!(
        round,
        [
            "[Use Access Token]",
            "[Cancel]",
            "[Sign In with Browser]",
            "Service: GitHub",
            "Server: github.com",
        ]
    );
    // An arrow goes to the other word, whose server stands in the field then.
    back(&mut driven);
    driven.key(Key::Left);
    assert_eq!(at_keys(&mut driven), "Service: GitHub");
    driven.key(Key::Right);
    assert_eq!(at_keys(&mut driven), "Service: GitLab");
    assert!(says(&mut driven, "Server: gitlab.com"));
    press(&mut driven, Target::Service(Service::GitHub));
    // The pointer tells the fields from the rest.
    let shape = |driven: &Driven, target: Target| {
        let place = driven.workspace.dialog_place(target, &window());
        let place = place.expect("a part");
        driven
            .workspace
            .pointer_shape(place.x + 20.0, place.y + 8.0, &window())
    };
    let shapes = [Target::Server, Target::Link, Target::Main, Target::Card];
    assert_eq!(
        shapes.map(|target| shape(&driven, target)),
        [
            PointerShape::Text,
            PointerShape::Link,
            PointerShape::Arrow,
            PointerShape::Arrow
        ]
    );
    // A space presses a button, and so does Enter; the text at the left leads to another
    // way to sign in.
    press(&mut driven, Target::Server);
    driven.key(Key::Tab);
    assert_eq!(at_keys(&mut driven), "[Use Access Token]");
    driven.key(Key::Enter);
    assert_eq!(at_keys(&mut driven), "Access Token: ");
    assert!(says(&mut driven, "Required scopes: repo, workflow."));
    press(&mut driven, Target::Link);
    assert_eq!(at_keys(&mut driven), "[Sign In with Browser]");
    back(&mut driven);
    driven.typed(" ");
    assert!(driven.workspace.dialog.is_none(), "Cancel was pressed");
    driven.run(Command::SignIn);
    driven.key(Key::Escape);
    assert!(driven.workspace.dialog.is_none());
    // A press beside it does nothing, and another command closes it and runs.
    driven.run(Command::SignIn);
    driven.click(3.0, 3.0);
    assert!(driven.workspace.dialog.is_some());
    driven.run(Command::CommandPalette);
    assert!(driven.workspace.dialog.is_none() && driven.workspace.chooser.is_some());
    driven.run(Command::SignIn);
    assert!(driven.workspace.dialog.is_some() && driven.workspace.chooser.is_none());
}

#[test]
fn a_token_is_typed_where_git_has_no_sign_in() {
    let Some((trial, mut driven, played)) = with_store("token") else {
        return;
    };
    played.says("git.example.org/tools/api/v4/user", 401, "{}");
    played.says("git.example.org/tools/api/v4/version", 401, "{}");
    driven.run(Command::SignIn);
    press(&mut driven, Target::Service(Service::GitLab));
    press(&mut driven, Target::Server);
    driven.run(Command::SelectAll);
    driven.typed("https://Git.Example.org/tools/sea");
    // The page where one is made is that of the server, which is asked for it.
    press(&mut driven, Target::MakeToken);
    assert_eq!(
        driven.platform.addresses,
        [
            "https://git.example.org/tools/-/user_settings/personal_access_tokens?name=Bracefly&scopes=api"
        ]
    );
    let asked = played.asked_by_nobody();
    let last = asked.last().map(String::as_str);
    let place = "git.example.org/tools/api/v4/version";
    assert_eq!((asked.len(), last), (3, Some(place)));
    assert!(says(&mut driven, "GitLab found at git.example.org/tools."));
    // Without a token the store is asked, in silence.
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(played.asked(), [""; 0]);
    let own = said(&mut driven);
    assert_eq!(
        own[5..8],
        [
            ">Access Token:  (wrong)",
            "[Create Token]",
            "Enter an access token. (wrong)"
        ]
    );
    // What was typed for one service is not for the other.
    driven.typed("glpat");
    press(&mut driven, Target::Service(Service::GitHub));
    press(&mut driven, Target::Service(Service::GitLab));
    press(&mut driven, Target::Token);
    assert_eq!(at_keys(&mut driven), "Access Token: ");
    // What is typed shows nowhere, and nobody gets it from the clipboard.
    driven.typed("wrong");
    let own = said(&mut driven);
    assert_eq!(own[5], format!(">Access Token: {}", DOTS.repeat(5)));
    let told = described(&mut driven.workspace, &whole_window());
    assert!(told.focus().part.state.is_secret);
    driven.send(&Event::Select(Span { start: 3, end: 9 }));
    driven.typed("i");
    let field = |driven: &mut Driven| {
        let field = driven.workspace.field_of_the_keys();
        field.expect("a field").text()
    };
    assert_eq!(field(&mut driven), "wing");
    driven.run(Command::Undo);
    driven.run(Command::SelectAll);
    driven.platform.clipboard = None;
    driven.run(Command::Copy);
    driven.run(Command::Cut);
    assert_eq!(driven.platform.clipboard, None);
    assert_eq!(field(&mut driven), "wrong");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, "The server rejected the token."));
    assert_eq!(played.asked(), ["wrong git.example.org/tools/api/v4/user"]);
    // One from the clipboard comes without the end of its line.
    played.says(
        "git.example.org/tools/api/v4/user",
        200,
        r#"{"username":"mara"}"#,
    );
    driven.run(Command::SelectAll);
    driven.platform.clipboard = Some(" right \n".to_owned());
    driven.run(Command::Paste);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(
        &mut driven,
        "Signed in to git.example.org/tools as mara."
    ));
    let dialog = driven.workspace.dialog.as_ref().expect("the dialog");
    assert!(matches!(&dialog.kind, Kind::SignIn(own) if !own.holds_token()));
    let store = std::fs::read_to_string(trial.place.join("store")).expect("the store");
    assert!(
        store.contains("https://mara:right@git.example.org"),
        "{store}"
    );
    let known = &driven.workspace.known_servers()[0];
    assert_eq!(known.service, Service::GitLab);
    assert_eq!(known.site.shown(), "git.example.org/tools");
}

/// What the programs of Git get from a GitLab reaches the files alone, so they are not to
/// ask the user for it before the token is asked for.
#[test]
fn nobody_is_asked_twice_at_a_gitlab() {
    let Some((trial, mut driven, played)) = with_store("silent") else {
        return;
    };
    let said = trial.place.join("said");
    let helper =
        "#!/bin/sh\necho \"$1 ${GCM_INTERACTIVE:-may ask}\" >> \"$(dirname \"$0\")/said\"\n";
    trial.script("../helper", &said);
    trial.write("../helper", helper);
    let helper = trial.place.join("helper");
    let helper = helper.to_string_lossy().replace('\\', "/");
    let helper = format!("!'{helper}'");
    trial.act(&["config", "--global", "credential.helper", &helper]);
    for (host, service, path) in [
        ("code.example.org", Service::GitHub, "api/v3/meta"),
        ("git.example.org", Service::GitLab, "api/v4/version"),
    ] {
        played.says(&format!("{host}/{path}"), 401, "{}");
        driven.run(Command::SignIn);
        press(&mut driven, Target::Service(service));
        press(&mut driven, Target::Server);
        driven.run(Command::SelectAll);
        driven.typed(host);
        driven.key(Key::Enter);
        settle(&mut driven);
        assert!(says(&mut driven, ">Access Token: "), "{host}");
        // With the field for a token nobody is asked in a window of their own any more.
        if service == Service::GitHub {
            driven.key(Key::Enter);
            settle(&mut driven);
        }
        driven.key(Key::Escape);
    }
    let said = std::fs::read_to_string(said).expect("it was asked");
    assert_eq!(said, "get may ask\nget never\nget never\n");
}

#[test]
fn the_server_is_looked_at_once_its_field_is_left() {
    let Some((_trial, mut driven, played)) = with_store("look") else {
        return;
    };
    played.says("git.example.org/api/v4/version", 401, "{}");
    driven.run(Command::SignIn);
    press(&mut driven, Target::Service(Service::GitLab));
    press(&mut driven, Target::Server);
    driven.run(Command::SelectAll);
    driven.typed("git.example.org");
    assert_eq!(played.asked_by_nobody(), [""; 0]);
    driven.key(Key::Tab);
    assert_eq!(played.asked_by_nobody(), ["git.example.org/api/v4/version"]);
    assert!(says(&mut driven, "GitLab found at git.example.org."));
    assert_eq!(played.asked(), [""; 0]);
}

#[test]
fn a_git_without_a_store_says_how_to_get_one() {
    let Some((trial, mut driven, _)) = with_store("no-store") else {
        return;
    };
    trial.act(&["config", "--global", "--unset", "credential.helper"]);
    driven.run(Command::SignIn);
    driven.key(Key::Enter);
    settle(&mut driven);
    // There is no browser to sign in with, so it takes a token.
    assert!(says(&mut driven, ">Access Token: "));
    driven.typed("first");
    driven.key(Key::Enter);
    settle(&mut driven);
    let own = said(&mut driven).join("\n");
    assert!(
        own.contains("git config --global credential.helper"),
        "{own}"
    );
    assert!(driven.workspace.known_servers().is_empty());
}

/// A sign-in that the server does not take makes place for another one, and one without
/// the permission is told apart.
#[test]
fn a_sign_in_that_is_of_no_use_leads_to_a_token() {
    let Some((trial, mut driven, played)) = with_store("refused") else {
        return;
    };
    let store = || std::fs::read_to_string(trial.place.join("store")).expect("the store");
    // The credential manager has a name of its own for the user of GitLab.
    trial.place.write("store", stored("oauth2", "first"));
    played.says("api.github.com/user", 403, "{}");
    driven.run(Command::SignIn);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(
        &mut driven,
        "The stored credentials are not sufficient."
    ));
    assert_eq!(store(), stored("oauth2", "first"));
    // One that is not taken goes out of the store, as Git does it, and the store is asked
    // for another one.
    press(&mut driven, Target::Link);
    played.says("api.github.com/user", 401, "{}");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(store(), "");
    assert!(says(&mut driven, "Enter an access token."));
    trial.place.write("store", stored("oauth2", "first"));
    // The token takes the place of what the store had.
    played.says("api.github.com/user", 200, r#"{"login":"mara"}"#);
    driven.typed("second");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, "Signed in to github.com as mara."));
    assert_eq!(store(), stored("mara", "second"));
    assert_eq!(driven.errors(), [""; 0]);
}

/// A server that is not there, one that nobody can trust, and a name that is none.
#[test]
fn the_dialog_says_beside_the_field_what_is_wrong() {
    let Some((_trial, mut driven, played)) = with_store("wrong") else {
        return;
    };
    driven.run(Command::SignIn);
    press(&mut driven, Target::Service(Service::GitLab));
    let tries = |driven: &mut Driven, server: &str| {
        press(driven, Target::Server);
        driven.run(Command::SelectAll);
        driven.typed(server);
        driven.key(Key::Enter);
        settle(driven);
        said(driven)[3..].join("\n")
    };
    let own = tries(&mut driven, "nobody.example.org");
    assert!(
        own.starts_with(
            ">Server: nobody.example.org (wrong)\nnobody.example.org: the network or the server is \
             not reachable. (wrong)"
        ),
        "{own}"
    );
    played.says("shop.example.org/index", 200, "<html>");
    let own = tries(&mut driven, "shop.example.org");
    assert!(
        own.contains("No GitHub or GitLab server was found at shop.example.org. (wrong)"),
        "{own}"
    );
    for name in ["", "a b", "mara@example.org"] {
        let own = tries(&mut driven, name);
        assert!(own.starts_with(&format!(">Server: {name}")), "{own}");
        assert!(!driven.workspace.is_signing_in());
    }
    *played.trouble.lock().expect("no panic") = Some(SystemError::Untrusted);
    let own = tries(&mut driven, "git.example.org");
    let told = "does not trust the certificate of this server. (wrong)";
    assert!(own.contains(told), "{own}");
    assert!(own.contains("must be installed as trusted in"), "{own}");
    // Typing takes the trouble away.
    driven.typed("x");
    let own = said(&mut driven).join("\n");
    assert!(!own.contains("(wrong)"), "{own}");
}

/// Without encryption everybody on the way can read the token, so the user has to allow
/// it for a server that they typed.
#[test]
fn a_server_without_encryption_needs_a_tick() {
    let Some((trial, mut driven, played)) = with_store("plain") else {
        return;
    };
    played.says("git.example.org/api/v4/version", 401, "{}");
    played.says("git.example.org/api/v4/user", 200, r#"{"username":"mara"}"#);
    driven.run(Command::SignIn);
    press(&mut driven, Target::Service(Service::GitLab));
    press(&mut driven, Target::Server);
    driven.run(Command::SelectAll);
    driven.typed("http://git.example.org");
    press(&mut driven, Target::Token);
    driven.typed("secret");
    assert!(says(
        &mut driven,
        "The connection to this server is not encrypted."
    ));
    // The main button and the page for a token wait for it.
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, ">[ ] Allow unencrypted connection"));
    press(&mut driven, Target::MakeToken);
    assert!(says(&mut driven, ">[ ] Allow unencrypted connection"));
    assert_eq!(
        (played.asked().len(), driven.platform.addresses.len()),
        (0, 0)
    );
    driven.typed(" ");
    assert!(says(&mut driven, ">[x] Allow unencrypted connection"));
    press(&mut driven, Target::Main);
    settle(&mut driven);
    assert!(says(
        &mut driven,
        "Signed in to http://git.example.org as mara."
    ));
    let known = driven.workspace.known_servers();
    assert_eq!(known[0].kept(), "GitLab http://git.example.org mara");
    let store = std::fs::read_to_string(trial.place.join("store")).expect("the store");
    assert!(
        store.contains("http://mara:secret@git.example.org"),
        "{store}"
    );
    // Another server needs a tick of its own.
    driven.key(Key::Enter);
    driven.run(Command::SignIn);
    press(&mut driven, Target::Server);
    driven.run(Command::SelectAll);
    driven.typed("http://code.example.org");
    press(&mut driven, Target::Plain);
    assert!(says(&mut driven, ">[x] Allow"));
    press(&mut driven, Target::Server);
    driven.typed("x");
    assert!(says(&mut driven, "[ ] Allow"));
    // This computer needs none.
    driven.run(Command::SelectAll);
    driven.typed("http://localhost:3000");
    assert!(!says(&mut driven, "[ ] Allow"));
}

#[test]
fn a_server_that_only_the_repository_names_is_told() {
    let Some((trial, mut driven, played)) = with_store("foreign-server") else {
        return;
    };
    let host = "github.com.accounts.login.session.of.evil.example.org";
    let address = format!("http://{host}/a/b.git");
    trial.act(&["remote", "add", "origin", &address]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    // Its end shows, which says whose it is, and it is never one without encryption.
    let own = said(&mut driven).join("\n");
    assert!(own.contains(&format!("Server: {host}")), "{own}");
    let told = "s.login.session.of.evil.example.org is specified by the repository";
    assert!(own.contains(told), "{own}");
    assert!(!own.contains("Allow unencrypted"), "{own}");
    // Not even what runs there is asked before the user does something, and to go to the next
    // field is not enough.
    for _ in 0..6 {
        driven.key(Key::Tab);
    }
    press(&mut driven, Target::Server);
    press(&mut driven, Target::Card);
    let nobody = (Vec::<String>::new(), Vec::<String>::new());
    assert_eq!((played.asked(), played.asked_by_nobody()), nobody);
    driven.key(Key::Escape);
    assert_eq!((played.asked(), played.asked_by_nobody()), nobody);
    // A button asks it, and so does a name that the user typed once its field is left.
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Target::Link);
    press(&mut driven, Target::MakeToken);
    assert!(played.asked_by_nobody()[0].starts_with(host));
    press(&mut driven, Target::Server);
    driven.run(Command::SelectAll);
    driven.typed("git.example.org");
    let own = said(&mut driven).join("\n");
    assert!(!own.contains("is specified by the repository"), "{own}");
    driven.key(Key::Tab);
    assert!(played.asked_by_nobody()[0].starts_with("git.example.org"));
}

/// Whichever server `git` names, the dialog says so unless the user knows that one: another
/// one of the repository can belong to anybody.
#[test]
fn a_server_that_git_names_is_told_unless_the_user_knows_it() {
    let Some((trial, mut driven, played)) = with_store("foreign-other") else {
        return;
    };
    let address = "https://github.com/mara/tides.git";
    trial.act(&["remote", "add", "origin", address]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    // The trial has that one over SSH, where only the server itself can say such a thing.
    let said_there = "could not read Username for 'https://github.com/a/b': no";
    let known = driven.workspace.known_repository().expect("a repository");
    let act = Then::Act(Box::new((known, Plan::of(Act::Fetch))));
    assert!(!driven.workspace.offers_sign_in(said_there, act));
    let clone = Then::Clone("git@github.com:a/b.git".into(), trial.place.join("x"));
    assert!(!driven.workspace.offers_sign_in(said_there, clone));
    trial.act(&["remote", "add", "web", "https://git.example.org/a/b.git"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    let own = Server::read("GitLab git.example.org mara").expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(own);
    let own = Server::read("GitLab http://plain.example.org mara").expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(own);
    let act = || {
        let known = driven.workspace.known_repository().expect("a repository");
        Then::Act(Box::new((known, Plan::of(Act::Fetch))))
    };
    let act = act();
    let clone = |address: &str| Then::Clone(address.into(), trial.place.join("x"));
    let evil = "https://github.evil.example/a/b";
    for (address, then, is_told) in [
        ("https://github.com/a/b", &act, false),
        ("https://git.example.org/a/b", &act, false),
        ("http://plain.example.org/a/b", &act, false),
        (evil, &act, true),
        // The user typed the address of a clone, but not to where that leads.
        (evil, &clone(evil), false),
        (evil, &clone("https://github.com/a/b"), true),
    ] {
        let text = format!("could not read Username for '{address}': terminal prompts disabled");
        assert!(driven.workspace.offers_sign_in(&text, then.clone()));
        let own = said(&mut driven).join("\n");
        let note = "is specified by the repository or its server.";
        assert_eq!(own.contains(note), is_told, "{address}: {own}");
        assert!(own.contains("Git could not sign in."), "{own}");
        // One without encryption is there only if the user once typed it so, and is to be
        // allowed again.
        let is_plain = address.starts_with("http:");
        assert_eq!(own.contains("[ ] Allow unencrypted"), is_plain, "{own}");
        driven.key(Key::Escape);
    }
    // Nothing is offered for one without encryption that the user does not know so: a
    // sign-in at the same server with encryption would not help `git`.
    for address in ["http://github.evil.example", "http://git.example.org/a/b"] {
        let text = format!("could not read Username for '{address}': no");
        assert!(!driven.workspace.offers_sign_in(&text, act.clone()));
    }
    assert_eq!((played.asked(), played.asked_by_nobody()), (vec![], vec![]));
}

/// A server without encryption stays so for a new token.
#[test]
fn a_server_keeps_its_address_for_a_new_token() {
    let Some((_trial, mut driven, _)) = with_store("plain-again") else {
        return;
    };
    let line = "GitLab http://git.example.org:8080/tools mara\tlast_day=2020-01-31";
    let own = Server::read(line).expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(own);
    assert!(driven.workspace.sign_in_anew(0));
    let own = said(&mut driven);
    let server = "Server: http://git.example.org:8080/tools";
    assert!(own.contains(&server.to_owned()), "{own:?}");
    let own = own.join("\n");
    assert!(own.contains("[ ] Allow unencrypted connection"), "{own}");
    assert!(!own.contains("by the repository"), "{own}");
}

/// What the store has for another account goes only once the user knows of it.
#[test]
fn the_credentials_of_another_account_go_with_the_word_of_the_user() {
    let Some((trial, mut driven, played)) = with_store("another") else {
        return;
    };
    let store = || std::fs::read_to_string(trial.place.join("store")).expect("the store");
    trial.place.write("store", stored("ole", "first"));
    played.says("api.github.com/user", 200, r#"{"login":"mara"}"#);
    driven.run(Command::SignIn);
    press(&mut driven, Target::Link);
    driven.typed("second");
    driven.key(Key::Enter);
    settle(&mut driven);
    let told = "Git has stored credentials for the account ole on github.com.";
    assert!(says(&mut driven, told));
    assert_eq!(at_keys(&mut driven), "[Replace and Sign In]");
    assert_eq!(store(), stored("ole", "first"));
    assert!(driven.workspace.known_servers().is_empty());
    // Another token begins anew.
    press(&mut driven, Target::Token);
    driven.typed("x");
    assert!(!says(&mut driven, told));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, told));
    assert_eq!(store(), stored("ole", "first"));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, "Signed in to github.com as mara."));
    assert_eq!(store(), stored("mara", "secondx"));
    driven.key(Key::Enter);
    // A new one of the same account takes the place of the old one at once.
    driven.workspace.ask_for_sign_in(
        Some((Service::GitHub, Site::of("github.com").expect("a server"))),
        Why::Asked,
        Then::Told,
    );
    press(&mut driven, Target::Link);
    driven.typed("third");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, "Signed in to github.com as mara."));
    assert_eq!(store(), stored("mara", "third"));
}

/// What lacked a sign-in over HTTPS is done again after it, and a server of another kind
/// is left to the terminal.
#[test]
fn what_lacked_a_sign_in_goes_on_after_it() {
    let Some((trial, mut driven, _)) = with_store("again") else {
        return;
    };
    let server = on_server(&trial, "mara/tides");
    trial.act(&["push", &server, "main"]);
    let folder = trial.place.join("tides");
    let address = "https://github.com/mara/tides.git";
    let then = || Then::Clone(address.into(), folder.clone());
    let text = |host: &str| {
        format!("could not read Username for 'https://{host}': terminal prompts disabled")
    };
    let other = text("git.example.org");
    assert!(!driven.workspace.offers_sign_in(&other, then()));
    assert!(driven.workspace.dialog.is_none());
    assert!(driven.workspace.offers_sign_in(&text("github.com"), then()));
    assert!(says(
        &mut driven,
        "Git could not sign in. The operation continues"
    ));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.workspace.dialog.is_none());
    assert!(folder.join("a.txt").is_file());
}

/// What follows an act follows it after the sign-in as well.
#[test]
fn what_follows_an_act_comes_after_the_sign_in() {
    let Some((trial, mut driven, _)) = with_store("again-next") else {
        return;
    };
    on_server(&trial, "mara/tides");
    let address = "https://github.com/mara/tides.git";
    trial.act(&["remote", "add", "origin", address]);
    trial.act(&["remote", "add", "web", "https://git.example.org/a/b.git"]);
    trial.act(&["switch", "--create", "week"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    // The server knows nobody at first.
    let path = trial.place.join("ssh.sh");
    let script = std::fs::read_to_string(&path).expect("the script");
    let lacking =
        "echo \"fatal: could not read Username for 'https://github.com': no\" >&2\nexit 1\n";
    trial.place.write("ssh.sh", lacking);
    driven.run(Command::NewRequest);
    settle(&mut driven);
    assert!(says(&mut driven, "Git could not sign in."));
    assert_eq!(driven.platform.addresses, [""; 0]);
    trial.place.write("ssh.sh", &script);
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.workspace.dialog.is_none());
    let pages = std::mem::take(&mut driven.platform.addresses);
    assert!(
        pages.len() == 1 && pages[0].contains("/mara/tides/compare/week"),
        "{pages:?}"
    );
}

#[test]
fn a_sign_in_that_goes_on_can_be_given_up() {
    let Some((_trial, mut driven, played)) = with_store("stopped") else {
        return;
    };
    driven.run(Command::SignIn);
    driven.platform.held = Some(Vec::new());
    driven.key(Key::Enter);
    let own = said(&mut driven);
    assert_eq!(own[own.len() - 2..], ["[Cancel]", ">(Signing In)"]);
    assert!(
        own.iter()
            .any(|line| line.starts_with("Complete the sign-in in the browser"))
    );
    // Enter does not begin a second one.
    driven.key(Key::Enter);
    press(&mut driven, Target::Main);
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    press(&mut driven, Target::Cancel);
    assert!(driven.workspace.dialog.is_none() && !driven.workspace.is_signing_in());
    let_go(&mut driven);
    settle(&mut driven);
    // It asked nobody, and nothing follows.
    assert_eq!(played.asked(), [""; 0]);
    assert!(driven.workspace.known_servers().is_empty());
    assert!(driven.workspace.dialog.is_none());
}
