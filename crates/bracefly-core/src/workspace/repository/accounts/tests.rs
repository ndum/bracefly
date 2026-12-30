//! Tests of what a window does at the servers of the user, which the test plays
//! ([`super::played`]).

use super::played::signed_in;
use super::{address_in, shown};
use crate::git::sites::Site;
use crate::ui::Event;

#[test]
fn what_is_typed_stands_for_an_address() {
    for (typed, address) in [
        ("https://a.ch/b.git", Some("https://a.ch/b.git")),
        (" git@example.org:b/c ", Some("git@example.org:b/c")),
        ("../b.git", Some("../b.git")),
        ("mara/tides", Some("https://github.com/mara/tides.git")),
        ("mara/tides/x", None),
        ("mara/", None),
        ("mara/ti des", None),
        ("mara/.git", None),
        ("tides", None),
        ("", None),
    ] {
        assert_eq!(address_in(typed).as_deref(), address, "{typed}");
    }
}

#[test]
fn a_long_name_of_a_server_shows_whose_it_is() {
    let shown = |place: &str| shown(&Site::read(place).expect("a server"));
    for place in [
        "github.com",
        "git.example.org:8443",
        "example.org/gitlab",
        "http://localhost:3000/git",
    ] {
        assert_eq!(shown(place), place);
    }
    let long = "github.com.login.settings.security.check.example.org";
    let cut = shown(long);
    assert!(
        cut.starts_with('\u{2026}') && cut.ends_with("check.example.org"),
        "{cut}"
    );
    assert_eq!(cut.chars().count(), 41);
    // A path behind it takes no room from the host.
    let cut = shown("evil.example.org/github.com/login/device/settings");
    assert_eq!(cut, "evil.example.org/github.com/login/device\u{2026}");
    let cut = shown(&format!("{long}/github.com/login"));
    assert!(cut.ends_with("check.example.org/github.com/login"), "{cut}");
}

#[test]
fn a_sign_out_forgets_it_in_git_as_well() {
    let Some((trial, mut driven, _)) = signed_in("sign-out") else {
        return;
    };
    driven.platform.cancels = true;
    assert!(!driven.workspace.sign_out(0, &mut driven.platform));
    assert_eq!(driven.workspace.known_servers().len(), 1);
    driven.platform.cancels = false;
    assert!(driven.workspace.sign_out(0, &mut driven.platform));
    driven.send(&Event::Tick);
    assert!(driven.workspace.known_servers().is_empty());
    let store = std::fs::read_to_string(trial.place.join("store")).expect("the store");
    assert_eq!(store, "");
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("Sign out of github.com?"),
        "{question}"
    );
    assert_eq!(action, "Sign Out");
}
