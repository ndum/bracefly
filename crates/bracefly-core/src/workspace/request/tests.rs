//! Tests of the open requests: their list in the view of the changes, when their server
//! is asked for them, and the page of one. The test plays the server, and `git` reaches
//! its repository on the disk.

use std::rc::Rc;

use super::super::Keys;
use super::super::changes::Target as Part;
use super::super::describing_tests::described;
use super::super::driven::{Driven, whole_window, window};
use super::super::pointer::Spot;
use super::super::repository::accounts::Server;
use super::super::repository::accounts::played::{Played, on_server, settle, with_store};
use super::super::sides::Side;
use super::Target;
use crate::access::Role;
use crate::git::sites::Site;
use crate::testing::Trial;
use crate::ui::{App, Command, Event, Key, MenuEntry};

const GRAPHQL: &str = "api.github.com/graphql";

/// A request as the server lists it, from a branch of the same project, whose checks passed.
fn listed(number: u64, title: &str, branch: &str) -> String {
    let passed = r#""commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS"}}}]}"#;
    format!(
        r#"{{"number":{number},"title":"{title}","isDraft":false,"headRefName":"{branch}",
            "baseRefName":"main","isCrossRepository":false,"author":{{"login":"mara"}},{passed}}}"#
    )
}

/// The same from another project.
fn of_fork(request: &str) -> String {
    request.replace(
        r#""isCrossRepository":false"#,
        r#""isCrossRepository":true"#,
    )
}

/// The answer to the question for all of them.
fn all(requests: &[String]) -> String {
    let all = requests.join(",");
    format!(r#"{{"data":{{"repository":{{"pullRequests":{{"nodes":[{all}]}}}}}}}}"#)
}

/// The checks `runs` of a request, which are in `state` together.
fn checks(state: &str, runs: &[String]) -> String {
    let runs = runs.join(",");
    format!(r#""statusCheckRollup":{{"state":"{state}","contexts":{{"nodes":[{runs}]}}}}"#)
}

/// The answer to the question for one, whose last commit is `head`, while the branch that is
/// to take it over has `base`.
fn one(request: &str, [head, base]: [&str; 2], text: &str) -> String {
    let own = request.trim_end().strip_suffix('}').expect("an object");
    let text = crate::json::Json::from(text);
    format!(
        r#"{{"data":{{"repository":{{"pullRequest":{own},"state":"OPEN","headRefOid":"{head}",
            "baseRef":{{"target":{{"oid":"{base}"}}}},"body":{text},"latestReviews":{{"nodes":[
                {{"state":"APPROVED","author":{{"login":"ole"}}}}]}},
            "reviewRequests":{{"nodes":[{{"requestedReviewer":{{"login":"svea"}}}}]}}}}}}}}}}"#
    )
}

/// A window with a repository whose server has two open requests: number 12 of a branch of
/// the same project with two files, and number 7 of another project. The user is signed in
/// if `is_known`.
fn with_requests(test: &str, is_known: bool) -> Option<(Trial, Driven, Played)> {
    let (trial, mut driven, played) = with_store(test)?;
    let server = on_server(&trial, "mara/tides");
    trial.act(&["push", &server, "main"]);
    trial.act(&["switch", "--create", "week"]);
    trial.write("a.txt", "one\ntwo\n");
    trial.write("src/week.txt", "new\n");
    trial.commit("Week");
    for to in ["refs/heads/feature/week", "refs/pull/12/head"] {
        trial.act(&["push", &server, &format!("week:{to}")]);
    }
    trial.act(&["switch", "--create", "harbors", "main"]);
    trial.write("harbors.txt", "new\n");
    trial.commit("Harbors");
    trial.act(&["push", &server, "harbors:refs/pull/7/head"]);
    trial.act(&["switch", "main"]);
    trial.act(&["branch", "-D", "week", "harbors"]);
    let address = "https://github.com/mara/tides.git";
    trial.act(&["remote", "add", "origin", address]);
    let fork = of_fork(&listed(7, "Harbors", "main"));
    let both = [
        listed(12, "Tides of a week", "feature/week"),
        fork.replace(r#""isDraft":false"#, r#""isDraft":true"#),
    ];
    played.says_to((GRAPHQL, "pullRequests("), 200, &all(&both));
    if is_known {
        let server = Server::read("GitHub github.com mara").expect("a server");
        driven.workspace.editor.borrow_mut().signed_in(server);
    }
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    Some((trial, driven, played))
}

/// The number of the commit that the server has for the reference `name`.
fn commit_of(trial: &Trial, name: &str) -> String {
    let server = on_server(trial, "mara/tides");
    let all = trial.act(&["ls-remote", &server, name]);
    all.split('\t').next().expect("a commit").to_owned()
}

/// That of the request `number`.
fn head_of(trial: &Trial, number: u64) -> String {
    commit_of(trial, &format!("refs/pull/{number}/head"))
}

/// That one and the one of the branch `main`.
fn ends_of(trial: &Trial, number: u64) -> [String; 2] {
    [head_of(trial, number), commit_of(trial, "refs/heads/main")]
}

/// Has the server tell of the request 12 with this description; returns what it says.
fn tells_of_12(trial: &Trial, played: &Played, text: &str) -> String {
    let own = listed(12, "Tides of a week", "feature/week");
    let answer = one(&own, ends_of(trial, 12).each_ref().map(|id| &**id), text);
    played.says_to((GRAPHQL, r#""number":12"#), 200, &answer);
    answer
}

/// The list below the message, a line for each item, the chosen one with a star.
fn list(driven: &mut Driven) -> Vec<String> {
    let told = described(&mut driven.workspace, &whole_window());
    let mut nodes = told.nodes().iter();
    let is_it = |role: Role, name: &str| role == Role::List && name.ends_with("Requests");
    let list = nodes.find(|node| is_it(node.part.role, &node.part.name));
    let rows = told.parts_of(list.expect("no list")).map(|node| {
        let part = &node.part;
        let star = if part.state.has_keys { "*" } else { "" };
        match (part.role, part.about.is_empty()) {
            (Role::Heading, _) => format!("= {} {}", part.name, part.about),
            (Role::Label, _) => format!("({})", part.name),
            (_, true) => format!("{star}{}", part.name),
            (_, false) => format!("{star}{}, {}", part.name, part.about),
        }
    });
    rows.map(|row| row.trim_end().to_owned()).collect()
}

/// What the page says, a line for each part of its left side and for the description.
fn page(driven: &mut Driven) -> Vec<String> {
    let island = driven.workspace.active_island(&whole_window());
    let (area, _) = driven.workspace.area_below_bars(&island);
    let told = described(&mut driven.workspace, &whole_window());
    let mut lines = Vec::new();
    for node in told.nodes() {
        let part = &node.part;
        let is_page =
            part.rect.x >= area.x && (area.y..area.y + area.height).contains(&part.rect.y);
        let star = if part.state.has_keys { "*" } else { "" };
        let about = if part.about.is_empty() {
            String::new()
        } else {
            format!(", {}", part.about)
        };
        match part.role {
            _ if !is_page => {}
            Role::Heading => lines.push(format!("= {}{about}", part.name)),
            Role::Label => lines.push(part.name.clone()),
            Role::ListItem => lines.push(format!("{star}- {}{about}", part.name)),
            Role::Button if part.state.is_disabled => lines.push(format!("({})", part.name)),
            Role::Button => lines.push(format!("[{}]", part.name)),
            _ => {}
        }
    }
    lines
}

/// Presses a part of the view of the changes.
fn press(driven: &mut Driven, target: Part) {
    let area = whole_window().area();
    let is_there = |at: &(f32, f32)| {
        let own = driven.workspace.changes_target_at(*at, &whole_window());
        own == Some(target)
    };
    let mut places = (0..200).flat_map(|row| (0..120).map(move |cell| (row, cell)));
    let place = places.find_map(|(row, cell)| {
        #[expect(clippy::cast_precision_loss, reason = "a few steps")]
        let at = (cell as f32 * 5.0, row as f32 * 5.0);
        (at.1 < area.height && is_there(&at)).then_some(at)
    });
    let (x, y) = place.unwrap_or_else(|| panic!("{target:?} is not there"));
    driven.click(x + 2.0, y + 2.0);
}

/// Presses a part of the page.
fn press_page(driven: &mut Driven, target: Target) {
    let island = driven.workspace.active_island(&window());
    let (area, view) = driven.workspace.area_below_bars(&island);
    let page = driven.workspace.request_on(island.side).expect("a page");
    let (place, _) = driven.workspace.place_beside(page, Some(target), &view);
    let place = place.unwrap_or_else(|| panic!("{target:?} is not there"));
    driven.click(
        area.x + place.x + place.width / 2.0,
        area.y + place.y + place.height / 2.0,
    );
}

/// A server that nobody is signed in at is asked for nothing, and one at which the user
/// is signed in when the view opens.
#[test]
fn a_server_is_asked_by_itself_where_the_user_is_signed_in() {
    let Some((_trial, mut driven, played)) = with_requests("asked", false) else {
        return;
    };
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    press(&mut driven, Part::Requests);
    settle(&mut driven);
    assert_eq!(list(&mut driven), ["*Sign In to github.com"]);
    assert_eq!((played.asked(), played.asked_by_nobody()), (vec![], vec![]));
    driven.run(Command::ToggleChanges);
    // Signing in alone asks for no requests while the view is closed.
    let server = Server::read("GitHub github.com mara").expect("a server");
    driven.workspace.editor.borrow_mut().signed_in(server);
    settle(&mut driven);
    assert_eq!(played.asked(), [""; 0]);
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    assert_eq!(played.asked(), ["first api.github.com/graphql"]);
    assert_eq!(
        list(&mut driven),
        [
            "= Open 2",
            "*Tides of a week, #12 \u{B7} mara, checks passed",
            "Harbors, #7 \u{B7} mara \u{B7} Draft, checks passed",
        ]
    );
    // It is asked again after five minutes, for which the window wakes up.
    settle(&mut driven);
    assert_eq!(played.asked(), [""; 0]);
    let wait = driven.workspace.repository_wait(std::time::Instant::now());
    let wait = wait.expect("a wait").as_secs();
    assert!((290..=300).contains(&wait), "{wait}");
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert_eq!(played.asked().len(), 1);
    // Not while the view is closed, and at once when it opens then.
    driven.run(Command::ToggleChanges);
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert_eq!(
        driven.workspace.requests_wait(std::time::Instant::now()),
        None
    );
    assert_eq!(played.asked(), [""; 0]);
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    assert_eq!(played.asked().len(), 1);
    // Whoever closes and opens it at once asks nobody again.
    driven.run(Command::ToggleChanges);
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    assert_eq!(played.asked(), [""; 0]);
    // What goes to the server or comes from there can change them.
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(played.asked().len(), 1);
}

#[test]
fn a_project_elsewhere_has_no_requests() {
    let Some((trial, mut driven, played)) = with_requests("elsewhere", true) else {
        return;
    };
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    played.asked();
    let address = "https://code.example.org/mara/tides.git";
    trial.act(&["remote", "set-url", "origin", address]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    assert!(!driven.workspace.can_have_requests());
    assert!(driven.workspace.requests().is_none());
    assert_eq!(
        driven.workspace.requests_wait(std::time::Instant::now()),
        None
    );
    assert_eq!((played.asked(), played.asked_by_nobody()), (vec![], vec![]));
}

/// The request of the branch comes first, and without one it can begin there.
#[test]
fn the_request_of_the_branch_stands_first() {
    let Some((trial, mut driven, played)) = with_requests("own", true) else {
        return;
    };
    trial.act(&["switch", "--create", "feature/week"]);
    driven.run(Command::ShowRequests);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    assert_eq!(
        list(&mut driven),
        [
            "= This Branch",
            "*Tides of a week, #12 \u{B7} mara, checks passed",
            "= Open 1",
            "Harbors, #7 \u{B7} mara \u{B7} Draft, checks passed",
        ]
    );
    trial.act(&["switch", "--create", "pr-7"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    assert!(list(&mut driven)[1].contains("Harbors"));
    trial.act(&["switch", "--create", "other"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    let own = list(&mut driven);
    assert_eq!(
        own[..3],
        ["= This Branch", "*Create Pull Request", "= Open 2"]
    );
    // It opens the page in the browser that makes one, once the commits are there.
    driven.platform.cancels = true;
    press(&mut driven, Part::NewRequest);
    let (question, _) = driven.platform.questions.pop().expect("a question");
    assert!(
        question.starts_with("Push this branch first?"),
        "{question}"
    );
    // Nobody wants to take over the branch into which all others go.
    trial.act(&["switch", "main"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    assert_eq!(list(&mut driven)[0], "= Open 2");
    let words = [r"[]", r#"{"message":"No"}"#];
    played.says_to((GRAPHQL, "pullRequests("), 200, &all(&[]));
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert_eq!(list(&mut driven), ["= Open", "(No open Pull Requests)"]);
    played.says_to((GRAPHQL, "pullRequests("), 500, words[1]);
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert_eq!(list(&mut driven), ["(github.com: No)"]);
    played.says_to((GRAPHQL, "pullRequests("), 401, "{}");
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert_eq!(list(&mut driven), ["*Sign In to github.com Again"]);
    // The sign-in leads back to the list, which is read anew.
    press(&mut driven, Part::SignIn);
    assert!(driven.workspace.dialog.is_some());
    played.says_to((GRAPHQL, "pullRequests("), 200, &all(&[]));
    driven.key(Key::Enter);
    settle(&mut driven);
    assert!(driven.workspace.dialog.is_none());
    assert_eq!(list(&mut driven), ["= Open", "(No open Pull Requests)"]);
    assert_eq!(driven.errors(), [""; 0]);
}

#[test]
fn the_keys_go_through_the_requests() {
    let Some((trial, mut driven, played)) = with_requests("keys", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    driven.run(Command::ToggleChanges);
    settle(&mut driven);
    // From the files over the message to the list, whose words the arrows change.
    driven.key(Key::Tab);
    driven.key(Key::Tab);
    assert!(!driven.workspace.shows_requests());
    driven.key(Key::Right);
    assert!(driven.workspace.shows_requests());
    assert!(!driven.key(Key::Right));
    let chosen = |driven: &mut Driven| {
        let own = list(driven);
        own.iter()
            .position(|row| row.starts_with('*'))
            .expect("one")
    };
    assert_eq!(chosen(&mut driven), 1);
    let mut at = |key: Key| {
        driven.key(key);
        chosen(&mut driven)
    };
    let keys = [Key::Down, Key::Down, Key::Up, Key::End, Key::Home];
    assert_eq!(keys.map(&mut at), [2, 2, 1, 2, 1]);
    // The commands are about the chosen one.
    assert!(driven.workspace.can_run(Command::CheckOutRequest));
    driven.run(Command::OpenOnServer);
    let page = "https://github.com/mara/tides/pull/12";
    assert_eq!(driven.platform.addresses, [page]);
    driven.send(&Event::ContextMenu(None));
    let menu = driven.platform.menus.pop().expect("a menu");
    let names = menu.0.iter().map(|entry| match entry {
        MenuEntry::Command { name, .. } => name.as_str(),
        _ => "-",
    });
    assert_eq!(
        names.collect::<Vec<_>>(),
        [
            "Check Out Pull or Merge Request",
            "Open on GitHub or GitLab"
        ]
    );
    driven.key(Key::Enter);
    settle(&mut driven);
    assert_eq!(driven.workspace.request_that_shows(), Some(12));
    assert_eq!(driven.workspace.keys, Keys::Text);
    // Its page has the name of the request, and the same request has no second one.
    let tabs = driven.workspace.tabs.len();
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    assert_eq!(driven.workspace.tabs.len(), tabs);
    let name = driven.workspace.tabs.active().expect("a tab");
    assert_eq!(name.name(driven.workspace.language), "#12");
}

/// The heading has the exchange with the server, and how much waits for that.
#[test]
fn the_heading_has_fetch_pull_and_push() {
    let Some((trial, mut driven, _)) = with_requests("head", true) else {
        return;
    };
    driven.run(Command::Push);
    settle(&mut driven);
    trial.write("a.txt", "one\nmore\n");
    trial.commit("Second");
    trial.write("a.txt", "one\nmore\nstill\n");
    trial.commit("Third");
    driven.run(Command::ToggleChanges);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    let buttons = |driven: &mut Driven| {
        let told = described(&mut driven.workspace, &whole_window());
        let nodes = told.nodes().iter().filter(|node| node.part.is_unnamed);
        let own = nodes.map(|node| {
            let is_off = node.part.state.is_disabled;
            let name = &node.part.name;
            if is_off {
                format!("({name})")
            } else {
                name.clone()
            }
        });
        let is_it = |name: &String| {
            ["Push", "Pull", "Fetch"]
                .iter()
                .any(|own| name.contains(own))
        };
        own.filter(is_it).collect::<Vec<_>>()
    };
    assert_eq!(buttons(&mut driven), ["Fetch", "Pull", "Push 2 commits"]);
    press(&mut driven, Part::Push);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(buttons(&mut driven), ["Fetch", "Pull", "Push"]);
    // Somebody else goes on: here the last commit is not known any more.
    trial.act(&["reset", "--hard", "HEAD~1"]);
    trial.act(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    assert_eq!(buttons(&mut driven), ["Fetch", "Pull 1 commit", "Push"]);
    press(&mut driven, Part::Pull);
    settle(&mut driven);
    assert_eq!(buttons(&mut driven), ["Fetch", "Pull", "Push"]);
    // While one goes on none of them can be pressed.
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Part::Fetch);
    assert_eq!(buttons(&mut driven), ["(Fetch)", "(Pull)", "(Push)"]);
    for task in driven.platform.held.take().expect("the tasks") {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    settle(&mut driven);
    // Without a server there is only the way to one.
    trial.act(&["remote", "remove", "origin"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    assert_eq!(buttons(&mut driven), ["Push"]);
    press(&mut driven, Part::Push);
    assert!(driven.workspace.dialog.is_some());
}

#[test]
fn a_request_shows_what_its_server_and_git_say() {
    let Some((trial, mut driven, played)) = with_requests("page", true) else {
        return;
    };
    let runs = [
        r#"{"databaseId":5,"name":"build","status":"COMPLETED","conclusion":"SUCCESS",
            "startedAt":"2026-12-29T10:00:00Z","completedAt":"2026-12-29T10:01:12Z"}"#,
        r#"{"databaseId":6,"name":"test","status":"COMPLETED","conclusion":"FAILURE"}"#,
    ];
    let answer = tells_of_12(&trial, &played, "Shows **seven** days.\n");
    let own = checks("FAILURE", &runs.map(str::to_owned));
    let answer = answer.replace(r#""statusCheckRollup":{"state":"SUCCESS"}"#, &own);
    played.says_to((GRAPHQL, r#""number":12"#), 200, &answer);
    let references = trial.act(&["for-each-ref"]);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    played.asked();
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    assert_eq!(played.asked(), ["first api.github.com/graphql"]);
    assert_eq!(driven.errors(), [""; 0]);
    assert_eq!(
        page(&mut driven),
        [
            "= Tides of a week",
            "#12 \u{B7} mara",
            "feature/week \u{2192} main",
            "[Check Out]",
            "[Open in Browser]",
            "= Checks, failed",
            "- test, failed",
            "- build, 1:12",
            "= Reviews",
            "- ole, approved",
            "- svea, requested",
            "= Files 2, +2",
            "*- Description",
            "- a.txt, modified",
            "- week.txt, new, src",
            "Shows seven days.",
        ]
    );
    // The description shows at the right as Markdown does.
    let shown = driven.workspace.frame(&whole_window());
    let told = described(&mut driven.workspace, &whole_window());
    let text = told
        .nodes()
        .iter()
        .find(|node| node.part.name == "Description");
    assert!(text.is_some() && !shown.layers.is_empty());
    // Its files show beside what was before, under the names of the branches.
    driven.key(Key::Down);
    settle(&mut driven);
    let heads = page(&mut driven);
    assert!(
        heads.contains(&"*- a.txt, modified".to_owned()),
        "{heads:?}"
    );
    assert!(heads.contains(&"1 difference".to_owned()), "{heads:?}");
    assert!(
        heads.contains(&"main".to_owned()) && heads.contains(&"feature/week".to_owned()),
        "{heads:?}"
    );
    driven.key(Key::Down);
    assert!(!driven.key(Key::Down));
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"*- week.txt, new, src".to_owned()), "{own:?}");
    // Nothing comes back into a file from here.
    assert!(!driven.key(Key::Enter));
    press_page(&mut driven, Target::Text);
    assert!(page(&mut driven).contains(&"*- Description".to_owned()));
    // No branch came or moved, and the pages of the server open on a press alone.
    assert_eq!(trial.act(&["for-each-ref"]), references);
    assert!(driven.platform.addresses.is_empty());
    press_page(&mut driven, Target::Check(0));
    press_page(&mut driven, Target::Browser);
    assert_eq!(
        driven.platform.addresses,
        [
            "https://github.com/mara/tides/runs/6",
            "https://github.com/mara/tides/pull/12"
        ]
    );
}

/// The server and Git are asked again when there can be something new.
#[test]
fn a_request_that_goes_on_is_followed() {
    let Some((trial, mut driven, played)) = with_requests("goes-on", true) else {
        return;
    };
    tells_of_12(&trial, &played, "First\n");
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    played.asked();
    let week = head_of(&trial, 12);
    let server = on_server(&trial, "mara/tides");
    trial.act(&["fetch", &server, "refs/pull/12/head"]);
    trial.act(&["switch", "--detach", "FETCH_HEAD"]);
    trial.write("c.txt", "more\n");
    trial.commit("More");
    trial.act(&["push", &server, "HEAD:refs/pull/12/head"]);
    trial.act(&["switch", "main"]);
    // The words of the server say that it is merged by now.
    let answer = tells_of_12(&trial, &played, "Second\n");
    let answer = answer.replace(r#""state":"OPEN""#, r#""state":"MERGED""#);
    played.says_to((GRAPHQL, r#""number":12"#), 200, &answer);
    settle(&mut driven);
    assert!(page(&mut driven).contains(&"= Files 2, +2".to_owned()));
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 3, +3".to_owned()), "{own:?}");
    assert_eq!(own[1], "#12 \u{B7} mara \u{B7} Merged");
    // The list and the page were asked for once each.
    assert_eq!(played.asked().len(), 2);
    // It is to go into another branch now, which has its first commit already.
    let base = "week-1";
    trial.act(&["push", &server, &format!("{week}:refs/heads/{base}")]);
    let into = answer.replace(
        r#""baseRefName":"main""#,
        &format!(r#""baseRefName":"{base}""#),
    );
    let into = into.replace(&commit_of(&trial, "refs/heads/main"), &week);
    assert_ne!(into, answer);
    played.says_to((GRAPHQL, r#""number":12"#), 200, &into);
    let text = |driven: &Driven| {
        let page = driven.workspace.request_on(Side::Left).expect("a page");
        Rc::clone(page.shown_text().expect("a description"))
    };
    let before = text(&driven);
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 1, +1".to_owned()), "{own:?}");
    // The same description stays where it is scrolled.
    assert!(Rc::ptr_eq(&before, &text(&driven)));
    played.says_to((GRAPHQL, r#""number":12"#), 200, &answer);
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    // Without a word of the server what is known stays.
    played.says_to((GRAPHQL, r#""number":12"#), 500, r#"{"message":"Busy"}"#);
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"github.com: Busy".to_owned()), "{own:?}");
    assert!(own.contains(&"= Files 3, +3".to_owned()), "{own:?}");
}

#[test]
fn requests_are_checked_out() {
    let Some((trial, mut driven, played)) = with_requests("check-out", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    let own = of_fork(&listed(7, "Harbors", "main"));
    let answer = one(&own, ends_of(&trial, 7).each_ref().map(|id| &**id), "");
    played.says_to((GRAPHQL, r#""number":7"#), 200, &answer);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    assert!(page(&mut driven).contains(&"[Check Out]".to_owned()));
    press_page(&mut driven, Target::CheckOut);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    let branch = |driven: &Driven| driven.workspace.branch_text();
    assert_eq!(branch(&driven).as_deref(), Some("feature/week"));
    let upstream = ["rev-parse", "--abbrev-ref", "@{upstream}"];
    assert_eq!(trial.act(&upstream).trim(), "origin/feature/week");
    assert!(page(&mut driven).contains(&"(Checked Out)".to_owned()));
    // The commits of another project get a branch of their own, which goes with none of the
    // server.
    press(&mut driven, Part::Request(7));
    settle(&mut driven);
    driven.run(Command::CheckOutRequest);
    settle(&mut driven);
    assert_eq!(branch(&driven).as_deref(), Some("pr-7"));
    assert!(trial.root().join("harbors.txt").is_file());
    assert!(trial.try_to(&upstream).is_err());
    // The commits of the user on it stay when the other project has others by now.
    trial.write("own.txt", "my own\n");
    trial.commit("My own");
    let own = trial.act(&["rev-parse", "pr-7"]);
    let server = on_server(&trial, "mara/tides");
    trial.act(&["switch", "--create", "more", "main"]);
    trial.write("more.txt", "more\n");
    trial.commit("More");
    trial.act(&["push", "--force", &server, "more:refs/pull/7/head"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    driven.run(Command::CheckOutRequest);
    settle(&mut driven);
    let errors = driven.errors();
    assert!(
        errors.len() == 1 && errors[0].contains("Check Out failed"),
        "{errors:?}"
    );
    assert_eq!(trial.act(&["rev-parse", "pr-7"]), own);
}

/// A branch that was here before goes on to the commits of the request, but no further than
/// that goes without losing something.
#[test]
fn a_branch_that_was_here_before_goes_forwards() {
    let Some((trial, mut driven, played)) = with_requests("check-out-again", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    let week = head_of(&trial, 12);
    let own = |trial: &Trial| trial.act(&["rev-parse", "refs/heads/feature/week"]);
    let check_out = |trial: &Trial, driven: &mut Driven| {
        trial.act(&["switch", "main"]);
        driven.send(&Event::RepositoryChanged);
        settle(driven);
        driven.run(Command::CheckOutRequest);
        settle(driven);
        assert_eq!(
            driven.workspace.branch_text().as_deref(),
            Some("feature/week")
        );
        driven.errors()
    };
    // It is where the request began.
    trial.act(&["branch", "feature/week", "main"]);
    assert_eq!(check_out(&trial, &mut driven), [""; 0]);
    assert_eq!(own(&trial).trim(), week);
    assert!(trial.root().join("src/week.txt").is_file());
    // A commit of one's own stays, whether the request has others besides or not.
    trial.write("own.txt", "my own\n");
    trial.commit("My own");
    let mine = own(&trial);
    assert_eq!(check_out(&trial, &mut driven), [""; 0]);
    assert_eq!(own(&trial), mine);
    let server = on_server(&trial, "mara/tides");
    trial.act(&["switch", "--detach", &week]);
    trial.write("more.txt", "more\n");
    trial.commit("More");
    trial.act(&["push", &server, "HEAD:refs/heads/feature/week"]);
    assert_eq!(check_out(&trial, &mut driven), [""; 0]);
    assert_eq!(own(&trial), mine);
    // Work that is not committed yet stays too, and the user hears of it.
    trial.act(&["switch", "main"]);
    trial.act(&["branch", "--force", "feature/week", "main"]);
    trial.write("src/week.txt", "my own\n");
    let errors = check_out(&trial, &mut driven);
    assert!(
        errors.len() == 1 && errors[0].contains("src/week.txt"),
        "{errors:?}"
    );
    let text = std::fs::read_to_string(trial.root().join("src/week.txt"));
    assert_eq!(text.expect("a file"), "my own\n");
}

/// What comes to a request of another project later comes with Pull, as for any branch.
#[test]
fn pull_goes_on_with_the_request_of_another_project() {
    let Some((trial, mut driven, played)) = with_requests("check-out-pull", true) else {
        return;
    };
    let own = of_fork(&listed(7, "Harbors", "main"));
    let answer = one(&own, ends_of(&trial, 7).each_ref().map(|id| &**id), "");
    played.says_to((GRAPHQL, r#""number":7"#), 200, &answer);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(7));
    settle(&mut driven);
    driven.run(Command::CheckOutRequest);
    settle(&mut driven);
    assert_eq!(driven.workspace.branch_text().as_deref(), Some("pr-7"));
    let server = on_server(&trial, "mara/tides");
    trial.act(&["switch", "--detach"]);
    trial.write("more.txt", "more\n");
    trial.commit("More");
    trial.act(&["push", &server, "HEAD:refs/pull/7/head"]);
    trial.act(&["switch", "pr-7"]);
    assert!(!trial.root().join("more.txt").exists());
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    driven.run(Command::Pull);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    assert!(trial.root().join("more.txt").is_file());
}

/// Whatever happens while a server takes its time, it is asked once at a time, and once more
/// for all of that.
#[test]
fn a_slow_server_is_asked_once_at_a_time() {
    let Some((trial, mut driven, played)) = with_requests("slow", true) else {
        return;
    };
    tells_of_12(&trial, &played, "First\n");
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    played.asked();
    driven.platform.held = Some(Vec::new());
    press(&mut driven, Part::Request(12));
    for _ in 0..3 {
        driven.workspace.requests_changed();
        driven.send(&Event::Tick);
    }
    // One for the list and one for the page.
    let held = driven.platform.held.take().expect("the tasks");
    assert_eq!(held.len(), 2);
    for task in held {
        if let Some(event) = task() {
            driven.send(&event);
        }
    }
    settle(&mut driven);
    assert_eq!(played.asked().len(), 4);
}

/// The branch in the window can go with another server than the one that has the request.
#[test]
fn a_page_keeps_to_the_project_of_its_request() {
    let Some((trial, mut driven, played)) = with_requests("two-servers", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    let other = "https://github.com/ole/tides.git";
    trial.act(&["remote", "add", "other", other]);
    trial.act(&["update-ref", "refs/remotes/other/main", "HEAD"]);
    trial.act(&["branch", "--set-upstream-to", "other/main", "main"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    let (project, _) = driven.workspace.project().expect("a project");
    assert_eq!(project.path, "ole/tides");
    let requests = driven.workspace.requests().expect("a list");
    assert_eq!(requests.project.path, "ole/tides");
    // In the list are the ones of the other project, and the page shows its own.
    press_page(&mut driven, Target::Text);
    driven.run(Command::OpenOnServer);
    let addresses = std::mem::take(&mut driven.platform.addresses);
    assert_eq!(addresses, ["https://github.com/mara/tides/pull/12"]);
    press_page(&mut driven, Target::CheckOut);
    settle(&mut driven);
    assert_eq!(driven.errors(), [""; 0]);
    let upstream = ["rev-parse", "--abbrev-ref", "@{upstream}"];
    assert_eq!(trial.act(&upstream).trim(), "origin/feature/week");
}

/// It is about the repository of the folder and goes with it.
#[test]
fn a_page_closes_with_the_folder() {
    let Some((trial, mut driven, played)) = with_requests("folder", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    assert_eq!(driven.workspace.tab_count(), 1);
    driven.run(Command::CloseFolder);
    settle(&mut driven);
    assert_eq!(driven.workspace.tab_count(), 0);
    assert!(driven.workspace.requests().is_none());
    assert!(!driven.workspace.can_run(Command::ShowRequests));
}

/// The description is a text of somebody else, who gets nothing of this computer by it: no
/// file is read for a picture, and no way leads to one.
#[test]
fn a_description_reaches_nothing_of_the_computer() {
    let Some((trial, mut driven, played)) = with_requests("foreign", true) else {
        return;
    };
    let gif = [&b"GIF89a"[..], &[140, 0, 70, 0]].concat();
    std::fs::write(trial.root().join("a.gif"), gif).expect("a picture");
    let root = trial.root().to_string_lossy().replace('\\', "/");
    let text = format!(
        "![one](a.gif) ![two](<{root}/a.gif>)\n\n[file](a.txt)\n\n[page](https://example.org/x)\n\n\
         [run](file:///C:/a.exe)\n"
    );
    tells_of_12(&trial, &played, &text);
    driven.platform.decoder =
        Some(|_, _, _, (width, height)| Some(vec![7; 4 * width as usize * height as usize]));
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    driven.send(&Event::FilesChanged);
    settle(&mut driven);
    let frame = driven.workspace.frame(&whole_window());
    let mut prints = frame.layers.iter().flat_map(|layer| &layer.prints);
    assert!(prints.next().is_none());
    let tab = driven.workspace.tabs.active().expect("a tab");
    assert!(!tab.preview.looked_for_pictures());
    // The links in the order of the text.
    let mut follow = || {
        driven.key(Key::Tab);
        driven.key(Key::Enter);
        settle(&mut driven);
        let addresses = std::mem::take(&mut driven.platform.addresses);
        (addresses, driven.errors(), driven.workspace.tabs.len())
    };
    let (addresses, errors, tabs) = follow();
    assert_eq!((addresses, errors), (vec![], vec![]));
    let (addresses, errors, _) = follow();
    assert_eq!(addresses, ["https://example.org/x"]);
    assert_eq!(errors, [""; 0]);
    let (addresses, errors, after) = follow();
    assert!(addresses.is_empty() && errors.len() == 1 && after == tabs);
}

/// What Git could run for a repository runs only once the user agreed, here as everywhere.
#[test]
fn the_commits_are_fetched_only_with_the_word_of_the_user() {
    let Some((trial, mut driven, played)) = with_requests("trust", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    trial.act(&["config", "remote.origin.uploadpack", "git-upload-pack"]);
    driven.send(&Event::RepositoryChanged);
    settle(&mut driven);
    driven.platform.questions.clear();
    driven.platform.cancels = true;
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    assert_eq!(driven.platform.questions.len(), 1);
    let (question, action) = driven.platform.questions.pop().expect("a question");
    assert!(question.contains("uploadpack"), "{question}");
    assert_eq!(action, "Allow");
    // The page says why its files are not there, and nobody is asked again for that.
    let own = page(&mut driven);
    assert!(own.contains(&"= Files".to_owned()), "{own:?}");
    let why = "The configuration of this repository can make Git run programs or contact";
    assert!(own.iter().any(|text| text.starts_with(why)), "{own:?}");
    settle(&mut driven);
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    assert!(driven.platform.questions.is_empty());
    // Not even when somebody adds a commit to it, or it is to go into another branch.
    let server = on_server(&trial, "mara/tides");
    trial.act(&["push", "--force", &server, "main:refs/pull/12/head"]);
    trial.act(&["push", &server, "main:refs/heads/other"]);
    let answer = tells_of_12(&trial, &played, "");
    let answer = answer.replace(r#""baseRefName":"main""#, r#""baseRefName":"other""#);
    played.says_to((GRAPHQL, r#""number":12"#), 200, &answer);
    driven.workspace.requests_have_rested();
    settle(&mut driven);
    let own = page(&mut driven);
    assert_eq!(own[2], "feature/week \u{2192} other");
    assert!(own.iter().any(|text| text.starts_with(why)), "{own:?}");
    assert!(driven.platform.questions.is_empty());
    let week = commit_of(&trial, "refs/heads/feature/week");
    trial.act(&["fetch", &server, "refs/heads/feature/week"]);
    trial.act(&[
        "push",
        "--force",
        &server,
        &format!("{week}:refs/pull/12/head"),
    ]);
    tells_of_12(&trial, &played, "");
    press_page(&mut driven, Target::Again);
    settle(&mut driven);
    assert_eq!(driven.platform.questions.len(), 1);
    // Whoever agrees to it for something else has agreed to this as well.
    driven.platform.cancels = false;
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    assert_eq!(driven.platform.questions.len(), 2);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 2, +2".to_owned()), "{own:?}");
}

/// Whatever is missing on the page can be asked for once more, and where nobody is signed in
/// any more the page leads to that.
#[test]
fn a_page_has_a_way_out_of_every_gap() {
    let Some((trial, mut driven, played)) = with_requests("gaps", true) else {
        return;
    };
    tells_of_12(&trial, &played, "");
    played.says_to((GRAPHQL, r#""number":12"#), 500, r#"{"message":"Busy"}"#);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    press(&mut driven, Part::Request(12));
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"github.com: Busy".to_owned()), "{own:?}");
    assert!(own.contains(&"[Try Again]".to_owned()), "{own:?}");
    // The server answers, but does not hand out the commits.
    let server = on_server(&trial, "mara/tides");
    let head = head_of(&trial, 12);
    tells_of_12(&trial, &played, "");
    trial.act(&["push", &server, ":refs/pull/12/head"]);
    press_page(&mut driven, Target::Again);
    settle(&mut driven);
    let own = page(&mut driven);
    let is_told = |text: &String| text.contains("refs/pull/12/head");
    assert!(own.iter().any(is_told), "{own:?}");
    trial.act(&["push", &server, &format!("{head}:refs/pull/12/head")]);
    press_page(&mut driven, Target::Again);
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 2, +2".to_owned()), "{own:?}");
    assert!(!own.contains(&"[Try Again]".to_owned()), "{own:?}");
    // Fetch does the same.
    let harbors = of_fork(&listed(7, "Harbors", "main"));
    let [head, base] = ends_of(&trial, 7);
    let answer = one(&harbors, [&head, &base], "");
    played.says_to((GRAPHQL, r#""number":7"#), 200, &answer);
    trial.act(&["push", &server, ":refs/pull/7/head"]);
    press(&mut driven, Part::Request(7));
    settle(&mut driven);
    assert!(page(&mut driven).contains(&"[Try Again]".to_owned()));
    trial.act(&["push", &server, &format!("{head}:refs/pull/7/head")]);
    press(&mut driven, Part::Fetch);
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 1, +1".to_owned()), "{own:?}");
    // Signed out, what is known stays.
    let site = Site::of("github.com").expect("a server");
    driven.workspace.editor.borrow_mut().signed_out(&site);
    settle(&mut driven);
    let own = page(&mut driven);
    assert!(own.contains(&"= Files 1, +1".to_owned()), "{own:?}");
    assert!(own.contains(&"[Sign In]".to_owned()), "{own:?}");
    press_page(&mut driven, Target::SignIn);
    assert!(driven.workspace.dialog.is_some());
}

#[test]
fn a_high_page_and_a_long_list_scroll() {
    let Some((trial, mut driven, played)) = with_requests("scroll", true) else {
        return;
    };
    let many: Vec<String> = (20..50)
        .map(|number| listed(number, &format!("Request {number}"), "x"))
        .collect();
    played.says_to((GRAPHQL, "pullRequests("), 200, &all(&many));
    let runs: Vec<String> = (0..40)
        .map(|number| format!(r#"{{"name":"c-{number}","status":"COMPLETED"}}"#))
        .collect();
    let answer = one(&many[0], ends_of(&trial, 12).each_ref().map(|id| &**id), "");
    let own = checks("FAILURE", &runs);
    let answer = answer.replace(r#""statusCheckRollup":{"state":"SUCCESS"}"#, &own);
    played.says_to((GRAPHQL, r#""number":20"#), 200, &answer);
    let server = on_server(&trial, "mara/tides");
    trial.act(&["fetch", &server, "refs/pull/12/head"]);
    trial.act(&["push", &server, "FETCH_HEAD:refs/pull/20/head"]);
    driven.run(Command::ShowRequests);
    settle(&mut driven);
    let list = driven.workspace.changes_list(true, &window());
    assert!(list.is_some_and(|list| list.extent.is_some()));
    driven.key(Key::End);
    assert_eq!(driven.workspace.request_in_list(), Some(49));
    let own = self::list(&mut driven);
    assert!(own.last().is_some_and(|row| row.starts_with("*Request 49")));
    driven.key(Key::Home);
    driven.key(Key::Enter);
    settle(&mut driven);
    // The last file comes into sight with the keys, although it lies far below.
    driven.key(Key::Down);
    driven.key(Key::Down);
    let island = driven.workspace.active_island(&window());
    let (area, view) = driven.workspace.area_below_bars(&island);
    let page = driven.workspace.request_on(island.side).expect("a page");
    let (place, height) = driven
        .workspace
        .place_beside(page, Some(Target::File(1)), &view);
    let place = place.expect("a file");
    assert!(height > area.height && page.scrolled() > 0.0);
    assert!(
        place.y > 0.0 && place.y + place.height <= area.height,
        "{place:?}"
    );
    // The wheel scrolls the left side, and the pointer is on what lies there then.
    let (x, y) = (area.x + place.x + 20.0, area.y + 20.0);
    driven.send(&Event::Pointer(Some((x, y))));
    let before = page_scroll(&driven);
    driven.send(&Event::Scroll {
        wheel: crate::ui::Wheel {
            down: -10.0,
            right: 0.0,
            unit: crate::ui::WheelUnit::Notches(3.0),
        },
        x,
        y,
    });
    assert!(page_scroll(&driven) < before);
    let spot = driven.workspace.pointer.spot();
    assert!(!matches!(spot, Some(Spot::Changes(_))), "{spot:?}");
}

/// How far the left side of the page is scrolled.
fn page_scroll(driven: &Driven) -> f32 {
    let island = driven.workspace.active_island(&window());
    let page = driven.workspace.request_on(island.side).expect("a page");
    page.scrolled()
}
