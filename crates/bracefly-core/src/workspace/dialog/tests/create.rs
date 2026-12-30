//! Tests of the dialog for a repository on a server.

use super::super::super::driven::Driven;
use super::super::super::repository::accounts::Server;
use super::super::super::repository::accounts::played::{
    Played, on_server, settle, signed_in, with_store,
};
use super::super::super::repository::acting::Plan;
use super::super::Target;
use super::{at_keys, let_go, listed, press, said, says};
use crate::git::acts::Act;
use crate::git::service::Visibility;
use crate::testing::Trial;
use crate::ui::{Command, Event, Key};

const HOST: &str = "git.example.org";

/// A window with a repository without a server, whose user is signed in at a GitLab of
/// their own with two groups.
fn at_gitlab(test: &str) -> Option<(Trial, Driven, Played)> {
    let (trial, driven, played) = with_store(test)?;
    let hosts = ["gitlab.com", HOST];
    let store = hosts.map(|host| format!("https://mara:own@{host}\n"));
    trial.place.write("store", store.concat());
    for host in hosts {
        let own = Server::read(&format!("GitLab {host} mara")).expect("a server");
        driven.workspace.editor.borrow_mut().signed_in(own);
        let groups = r#"[{"id":7,"full_path":"press","visibility":"public"},
            {"id":8,"full_path":"sea/north","visibility":"internal"},
            {"id":9,"full_path":"sea/vault","visibility":"private"}]"#;
        let path = format!("{host}/api/v4/groups?min_access_level=30&order_by=path&per_page=3");
        played.says(&format!("{path}&page=1"), 200, groups);
        played.says(&format!("{path}&page=2"), 200, "[]");
    }
    Some((trial, driven, played))
}

#[test]
fn a_push_without_a_server_makes_a_repository_there() {
    let Some((trial, mut driven, played)) = signed_in("push") else {
        return;
    };
    on_server(&trial, "mara/work-1");
    played.says(
        "api.github.com/user/repos",
        201,
        r#"{"full_name":"mara/work-1","private":true}"#,
    );
    driven.run(Command::Push);
    assert_eq!(
        said(&mut driven),
        [
            "New Repository",
            "This repository has no remote yet. A new one is created on the server, and the \
             branch is pushed to it.",
            "Server = github.com",
            "Owner = mara",
            ">Name: work",
            "Visibility: Private",
            "Only members and invited people have access.",
            "[Use Existing Address]",
            "[Cancel]",
            "[Create and Push]",
        ]
    );
    played.asked();
    // One that everybody can see comes only after a question, and keeps the dialog if it is
    // not wanted.
    press(&mut driven, Target::Visible(Visibility::Public));
    assert!(says(&mut driven, "The repository and all its commits are"));
    driven.platform.cancels = true;
    driven.key(Key::Enter);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.contains("is visible to everyone, including all commits"),
        "{question}"
    );
    assert_eq!((&*action, driven.platform.cares), ("Create", 1));
    assert_eq!(played.asked(), [""; 0]);
    assert!(driven.workspace.dialog.is_some());
    driven.platform.cancels = false;
    driven.key(Key::Left);
    assert!(says(&mut driven, ">Visibility: Private"));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(driven.workspace.dialog.is_none());
    assert_eq!(played.asked(), ["first api.github.com/user/repos"]);
    assert_eq!(
        trial.act(&["config", "remote.origin.url"]).trim(),
        "https://github.com/mara/work-1.git"
    );
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
}

/// A new repository can belong to a group, and no more people see it than the group lets.
#[test]
fn a_group_can_have_the_new_repository() {
    let Some((trial, mut driven, played)) = at_gitlab("group") else {
        return;
    };
    on_server(&trial, "x");
    played.says(
        &format!("{HOST}/api/v4/projects"),
        400,
        r#"{"message":{"name":["has already been taken"]}}"#,
    );
    driven.run(Command::Push);
    driven.send(&Event::Tick);
    // The server where the user signed in last comes first.
    assert!(says(&mut driven, &format!("Server = {HOST}")));
    press(&mut driven, Target::Visible(Visibility::Public));
    press(&mut driven, Target::Owner);
    assert_eq!(
        listed(&mut driven),
        ["*mara", "press", "sea/north", "sea/vault"]
    );
    // The first press opened the list where the field is now: the second one of a double
    // click takes nothing from it.
    assert_eq!(at_keys(&mut driven), "Namespace: ");
    driven.typed("nor");
    assert_eq!(listed(&mut driven), ["*sea/north"]);
    driven.key(Key::Enter);
    assert_eq!(at_keys(&mut driven), "Namespace = sea/north");
    let all = |driven: &Driven| match &driven.workspace.dialog.as_ref().expect("a dialog").kind {
        super::super::Kind::Create(own) => own.visibilities(),
        _ => panic!("another dialog"),
    };
    assert_eq!(all(&driven), [Visibility::Private, Visibility::Internal]);
    assert!(says(&mut driven, "Visibility: Private"));
    // What shows is what the server gets, though a public one was chosen before.
    played.asked();
    press(&mut driven, Target::Main);
    settle(&mut driven);
    let told = r#"{"name":"work","visibility":"private","namespace_id":8}"#;
    assert_eq!(played.sent(), [told]);
    press(&mut driven, Target::Visible(Visibility::Internal));
    assert!(says(
        &mut driven,
        "Everyone who is signed in to this server"
    ));
    played.asked();
    driven.key(Key::Enter);
    settle(&mut driven);
    let told = r#"{"name":"work","visibility":"internal","namespace_id":8}"#;
    assert_eq!(played.sent(), [told]);
    // The words of the server stand in the dialog, which stays.
    assert!(says(
        &mut driven,
        "git.example.org: name has already been taken (wrong)"
    ));
    assert_eq!(driven.errors(), [""; 0]);
    // Escape closes the list alone, and another server has its own groups.
    press(&mut driven, Target::At);
    assert_eq!(
        listed(&mut driven),
        ["*gitlab.com, mara", "git.example.org, mara"]
    );
    driven.key(Key::Escape);
    assert_eq!(at_keys(&mut driven), format!("Server = {HOST}"));
    assert!(says(&mut driven, "Namespace = sea/north"));
    driven.typed(" ");
    press(&mut driven, Target::Row(0));
    assert!(says(&mut driven, "Namespace = mara"));
    // gitlab.com has nothing between private and public.
    assert_eq!(all(&driven), [Visibility::Private, Visibility::Public]);
    assert!(says(&mut driven, "Visibility: Private"));
    driven.key(Key::Escape);
    assert!(driven.workspace.dialog.is_none());
}

/// GitHub says only of organizations where the user has a repository already, so that any
/// other one is typed.
#[test]
fn an_organization_that_is_not_listed_is_typed() {
    let Some((_trial, mut driven, played)) = signed_in("organization") else {
        return;
    };
    played.says(
        "api.github.com/user/repos?affiliation",
        200,
        r#"[{"owner":{"login":"harbor","type":"Organization"}}]"#,
    );
    played.says("api.github.com/orgs/Sea-2/repos", 404, "{}");
    driven.run(Command::Push);
    driven.send(&Event::Tick);
    press(&mut driven, Target::Owner);
    assert_eq!(listed(&mut driven), ["*mara", "harbor"]);
    // Neither the user nor one that is listed comes twice for what is typed.
    for (typed, own) in [("Harbor", "*harbor"), ("Mara", "*mara")] {
        driven.run(Command::SelectAll);
        driven.typed(typed);
        assert_eq!(listed(&mut driven), [own]);
    }
    driven.run(Command::SelectAll);
    driven.typed("no name");
    assert_eq!(listed(&mut driven), ["(No matches)"]);
    driven.key(Key::Enter);
    assert_eq!(at_keys(&mut driven), "Owner: no name");
    driven.run(Command::SelectAll);
    driven.typed("Sea-2");
    driven.key(Key::Enter);
    assert!(says(&mut driven, ">Owner = Sea-2"));
    press(&mut driven, Target::Name);
    driven.run(Command::SelectAll);
    driven.key(Key::Backspace);
    driven.key(Key::Enter);
    assert!(says(&mut driven, "Enter a name. (wrong)"));
    driven.typed("tides");
    played.asked();
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(played.asked(), ["first api.github.com/orgs/Sea-2/repos"]);
    assert!(says(
        &mut driven,
        "The repository was not found on github.com"
    ));
}

#[test]
fn a_sign_in_that_is_gone_leads_back_with_what_was_chosen() {
    let Some((_trial, mut driven, played)) = signed_in("create-again") else {
        return;
    };
    played.says("api.github.com/user/repos", 401, "{}");
    driven.run(Command::Push);
    driven.send(&Event::Tick);
    press(&mut driven, Target::Owner);
    assert_eq!(
        listed(&mut driven),
        ["*mara", "Sign In to github.com Again"]
    );
    driven.key(Key::Escape);
    press(&mut driven, Target::Name);
    driven.run(Command::SelectAll);
    driven.typed("tides");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(says(&mut driven, "Git could not sign in."));
    // Back it is, once the user is signed in with a token.
    driven.typed("second");
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(at_keys(&mut driven), "Name: tides");
}

/// Of several servers the one counts where the user signed in again, wherever it stands in the
/// list, and a group of one means nothing at another one.
#[test]
fn a_sign_in_that_is_gone_leads_back_to_its_own_server() {
    for is_other in [false, true] {
        let Some((_trial, mut driven, played)) = at_gitlab("create-own-server") else {
            return;
        };
        played.says("gitlab.com/api/v4/projects", 401, "{}");
        driven.run(Command::Push);
        driven.send(&Event::Tick);
        press(&mut driven, Target::At);
        driven.typed("gitlab.com");
        driven.key(Key::Enter);
        driven.send(&Event::Tick);
        assert!(says(&mut driven, ">Server = gitlab.com"));
        press(&mut driven, Target::Owner);
        driven.typed("press");
        driven.key(Key::Enter);
        assert_eq!(at_keys(&mut driven), "Namespace = press");
        press(&mut driven, Target::Main);
        settle(&mut driven);
        assert!(says(&mut driven, "Git could not sign in."));
        played.asked();
        let host = if is_other { HOST } else { "gitlab.com" };
        for host in ["gitlab.com", HOST] {
            played.says(
                &format!("{host}/api/v4/user"),
                200,
                r#"{"username":"mara"}"#,
            );
        }
        played.says(&format!("{HOST}/api/v4/version"), 401, "{}");
        if is_other {
            press(&mut driven, Target::Server);
            driven.run(Command::SelectAll);
            driven.typed(HOST);
            press(&mut driven, Target::Token);
        }
        driven.typed("second");
        driven.key(Key::Enter);
        settle(&mut driven);
        assert_eq!(at_keys(&mut driven), "Name: work");
        assert!(says(&mut driven, &format!("Server = {host}")));
        let owner = if is_other { "mara" } else { "press" };
        assert!(says(&mut driven, &format!("Namespace = {owner}")));
    }
}

#[test]
fn an_address_that_exists_becomes_the_server() {
    let Some((trial, mut driven, _)) = with_store("address") else {
        return;
    };
    let address = on_server(&trial, "mara/work");
    driven.run(Command::Push);
    // Without an account only an address is left, and the way to a new repository leads
    // over the sign-in.
    assert_eq!(
        said(&mut driven),
        [
            "Add Remote",
            "This repository has no remote yet.",
            ">Address: ",
            "[Create New Repository]",
            "[Cancel]",
            "[Add and Push]",
        ]
    );
    driven.key(Key::Enter);
    assert!(says(&mut driven, "Enter the address of the repository on"));
    driven.typed(&address);
    assert!(!says(&mut driven, "Enter the address of the repository on"));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(trial.act(&["config", "remote.origin.url"]).trim(), address);
    assert_eq!(
        trial.act(&["rev-parse", "origin/main"]),
        trial.act(&["rev-parse", "main"])
    );
}

#[test]
fn both_ways_to_a_server_are_there() {
    let Some((_trial, mut driven, _)) = with_store("ways") else {
        return;
    };
    driven.run(Command::Push);
    press(&mut driven, Target::Link);
    assert!(says(&mut driven, ">Server: github.com"));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(at_keys(&mut driven), "Name: work");
    press(&mut driven, Target::Link);
    assert_eq!(at_keys(&mut driven), "Address: ");
    press(&mut driven, Target::Link);
    assert_eq!(at_keys(&mut driven), "Name: work");
}

/// Whoever cancels while the server makes the repository gets no commits pushed there.
#[test]
fn nothing_follows_a_new_repository_that_is_given_up() {
    let Some((trial, mut driven, played)) = signed_in("given-up") else {
        return;
    };
    played.says(
        "api.github.com/user/repos",
        201,
        r#"{"full_name":"mara/work","private":true}"#,
    );
    driven.run(Command::Push);
    driven.send(&Event::Tick);
    driven.platform.held = Some(Vec::new());
    driven.key(Key::Enter);
    let own = said(&mut driven);
    assert_eq!(own[own.len() - 2..], ["[Cancel]", ">(Creating)"]);
    let text = driven.workspace.branch_text();
    assert_eq!(text.as_deref(), Some("Creating work on github.com\u{2026}"));
    // Nothing else can be pressed meanwhile.
    press(&mut driven, Target::Visible(Visibility::Public));
    driven.key(Key::Enter);
    assert!(says(&mut driven, "Visibility: Private"));
    assert_eq!(driven.platform.held.as_ref().map(Vec::len), Some(1));
    press(&mut driven, Target::Cancel);
    let_go(&mut driven);
    settle(&mut driven);
    assert_eq!(trial.act(&["remote"]), "");
    assert!(!driven.workspace.is_signing_in());
}

/// The server can be done before Git is with something else.
#[test]
fn a_new_repository_is_noted_once_nothing_else_goes_on() {
    let Some((trial, mut driven, played)) = signed_in("waits") else {
        return;
    };
    on_server(&trial, "mara/work");
    played.says(
        "api.github.com/user/repos",
        201,
        r#"{"full_name":"mara/work","private":true}"#,
    );
    driven.run(Command::Push);
    driven.send(&Event::Tick);
    driven.platform.held = Some(Vec::new());
    driven.key(Key::Enter);
    let other = Plan::of(Act::Create("other".to_owned()));
    driven.workspace.begin_act(other, &mut driven.platform);
    assert!(driven.workspace.is_acting());
    let mut tasks = driven.platform.held.take().expect("the tasks").into_iter();
    driven.platform.held = Some(Vec::new());
    let made = tasks.next().and_then(|task| task()).expect("an event");
    driven.send(&made);
    assert!(driven.workspace.is_signing_in());
    let later = driven.platform.held.take().unwrap_or_default();
    for task in tasks.chain(later) {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(
        trial.act(&["config", "remote.origin.url"]).trim(),
        "https://github.com/mara/work.git"
    );
}
