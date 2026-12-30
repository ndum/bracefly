//! What GitHub is asked for, and what its answers say.

use super::requests::{
    Check, Checks, Details, Opened, Opinion, Query, Review, Stage, Standing, commit, description,
    nodes,
};
use super::{Listed, NewProject, Owner, Visibility, moment_of, path_of, text};
use crate::git::sites::Site;
use crate::json::Json;
use crate::web::Request;

/// The open requests of a project, the ones that changed last first.
const REQUESTS: &str = "query($owner:String!,$name:String!){repository(owner:$owner,name:$name)\
    {pullRequests(states:OPEN,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number \
    title isDraft headRefName baseRefName isCrossRepository updatedAt author{login} \
    commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}}}";

/// One of them with its description, its checks and its reviews. GitHub refuses all of it to a
/// token without a permission for organizations as soon as the name of a team is asked for,
/// whether a team is there or not, so that one has a question of its own.
const REQUEST: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,\
    name:$name){pullRequest(number:$number){number title isDraft state body headRefName \
    headRefOid baseRefName baseRef{target{oid}} isCrossRepository updatedAt author{login} \
    latestReviews(first:50){nodes{state author{login}}} \
    reviewRequests(first:50){nodes{requestedReviewer{__typename ...on Actor{login}}}} \
    commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:100){nodes{__typename \
    ...on CheckRun{databaseId name status conclusion startedAt completedAt} \
    ...on StatusContext{context state}}}}}}}}}}";

/// A request for `path` of the interface at `site`, which GitHub has at a host of its own.
pub(super) fn request(site: &Site, path: &str) -> Option<Request> {
    let request = if site.shown() == "github.com" {
        Site::of("api.github.com")?.request(path)?
    } else if path == "/graphql" {
        site.request("/api/graphql")?
    } else {
        site.request(&format!("/api/v3{path}"))?
    };
    let request = request.with("Accept", "application/vnd.github+json");
    Some(request.with("X-GitHub-Api-Version", "2022-11-28"))
}

/// The path of the list number `page` of the projects of the user, with `count` in it.
pub(super) fn projects(page: usize, count: usize) -> String {
    format!("/user/repos?sort=pushed&per_page={count}&page={page}")
}

/// The project in `item`.
pub(super) fn listed(item: &Json) -> Option<Listed> {
    Some(Listed {
        path: path_of(item, "full_name")?,
        visibility: if item.get("private").is_true() {
            Visibility::Private
        } else {
            Visibility::Public
        },
        at: moment_of(item, "pushed_at"),
    })
}

/// The path of the list number `page` of the projects in the organizations of the user,
/// with `count` in it.
pub(super) fn projects_of_owners(page: usize, count: usize) -> String {
    format!("/user/repos?affiliation=organization_member&sort=pushed&per_page={count}&page={page}")
}

/// The organization to which the project in `item` belongs.
pub(super) fn owner(item: &Json) -> Option<Owner> {
    let owner = item.get("owner");
    let is_organization = owner.get("type").as_text() == Some("Organization");
    Owner::named(&text(owner, "login")).filter(|_| is_organization)
}

/// Where and with what the project `new` is asked for.
pub(super) fn creation(new: &NewProject) -> (String, Json) {
    let asked = [
        ("name", Json::from(&*new.name)),
        ("private", Json::from(new.visibility != Visibility::Public)),
    ];
    let path = new.owner.as_ref().map_or_else(
        || "/user/repos".to_owned(),
        |owner| format!("/orgs/{}/repos", owner.path),
    );
    (path, Json::object(asked))
}

/// What the open requests of the project at `path` are asked for with.
pub(super) fn requests(path: &str) -> Option<Query> {
    let (owner, name) = path.split_once('/')?;
    let variables = [("owner", Json::from(owner)), ("name", Json::from(name))];
    Some(Query {
        text: REQUESTS,
        variables: Json::object(variables),
        project: "repository",
    })
}

/// What the request `number` of the project at `path` is asked for with.
pub(super) fn request_of(path: &str, number: u64) -> Option<Query> {
    let (owner, name) = path.split_once('/')?;
    let variables = [
        ("owner", Json::from(owner)),
        ("name", Json::from(name)),
        ("number", Json::from(i64::try_from(number).ok()?)),
    ];
    Some(Query {
        text: REQUEST,
        variables: Json::object(variables),
        project: "repository",
    })
}

/// The request in `node`.
pub(super) fn opened(node: &Json) -> Option<Opened> {
    let checks = rollup(node).get("state");
    Some(Opened {
        number: u64::try_from(node.get("number").as_integer()?).ok()?,
        title: text(node, "title"),
        author: text(node.get("author"), "login"),
        branch: text(node, "headRefName"),
        is_of_fork: node.get("isCrossRepository").is_true(),
        into: text(node, "baseRefName"),
        is_draft: node.get("isDraft").is_true(),
        checks: match checks.as_text() {
            Some("SUCCESS") => Checks::Passed,
            Some("FAILURE" | "ERROR") => Checks::Failed,
            Some(_) => Checks::Running,
            None => Checks::None,
        },
        at: moment_of(node, "updatedAt"),
    })
}

/// What the checks of the request in `node` say together, and each of them.
fn rollup(node: &Json) -> &Json {
    nodes(node, "commits").first().map_or(&Json::Null, |own| {
        own.get("commit").get("statusCheckRollup")
    })
}

/// All that `node` tells of the request in it.
pub(super) fn details(node: &Json) -> Option<Details> {
    let mut reviews: Vec<Review> = { nodes(node, "latestReviews").iter() }
        .filter_map(|own| {
            let opinion = match own.get("state").as_text()? {
                "APPROVED" => Opinion::Approved,
                "CHANGES_REQUESTED" => Opinion::Refused,
                "COMMENTED" => Opinion::Commented,
                _ => return None,
            };
            let who = text(own.get("author"), "login");
            Some(Review { who, opinion })
        })
        .collect();
    // Who is asked once more has said something before.
    for own in nodes(node, "reviewRequests") {
        let who = text(own.get("requestedReviewer"), "login");
        reviews.retain(|own| own.who != who);
        reviews.push(Review {
            who,
            opinion: Opinion::Asked,
        });
    }
    reviews.retain(|own| !own.who.is_empty());
    let checks = nodes(rollup(node), "contexts");
    Some(Details {
        opened: opened(node)?,
        stage: match node.get("state").as_text() {
            Some("MERGED") => Stage::Merged,
            Some("CLOSED") => Stage::Closed,
            _ => Stage::Open,
        },
        head: commit(node, "headRefOid"),
        base: commit(node.get("baseRef").get("target"), "oid"),
        text: description(node, "body"),
        checks: checks.iter().map(check).collect(),
        reviews,
    })
}

/// How many teams are asked for a review of the request in `node`.
pub(super) fn teams(node: &Json) -> usize {
    let asked = nodes(node, "reviewRequests").iter();
    let kinds = asked.map(|own| own.get("requestedReviewer").get("__typename").as_text());
    kinds.filter(|kind| *kind == Some("Team")).count()
}

/// The path of the list of those who are asked for a review of the request `number` of the
/// project at `path`.
pub(super) fn reviewers(path: &str, number: u64) -> String {
    format!("/repos/{path}/pulls/{number}/requested_reviewers")
}

/// The names of the teams in such a list, as far as the server tells them.
pub(super) fn names_of_teams(answer: &Json) -> Vec<String> {
    let teams = answer.get("teams").items().iter();
    let names = teams.map(|team| text(team, "name"));
    names.filter(|name| !name.is_empty()).collect()
}

/// The check in `node`: a run of a program of GitHub, or what another one reported.
fn check(node: &Json) -> Check {
    if let Some(state) = node.get("state").as_text() {
        return Check {
            name: text(node, "context"),
            standing: match state {
                "SUCCESS" => Standing::Passed,
                "FAILURE" | "ERROR" => Standing::Failed,
                _ => Standing::Running,
            },
            took: None,
            page: None,
        };
    }
    let standing = match (
        node.get("status").as_text(),
        node.get("conclusion").as_text(),
    ) {
        (Some("COMPLETED"), conclusion) => match conclusion {
            Some("SUCCESS") => Standing::Passed,
            Some("NEUTRAL" | "SKIPPED" | "STALE") => Standing::Skipped,
            Some("CANCELLED") => Standing::Canceled,
            _ => Standing::Failed,
        },
        (Some("IN_PROGRESS"), _) => Standing::Running,
        _ => Standing::Waiting,
    };
    let times = ["startedAt", "completedAt"].map(|name| moment_of(node, name));
    let number = node.get("databaseId").as_integer();
    Check {
        name: text(node, "name"),
        standing,
        took: times[0].zip(times[1]).map(|(from, to)| (to - from).max(0)),
        page: number.and_then(|number| u64::try_from(number).ok()),
    }
}
