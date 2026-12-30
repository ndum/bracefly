//! What GitLab is asked for, and what its answers say.

use super::requests::{
    Check, Checks, Details, Opened, Opinion, Query, Review, Stage, Standing, commit, description,
    nodes,
};
use super::{Listed, NewProject, Owner, Visibility, is_owner, moment_of, path_of, text};
use crate::git::hosts::escaped;
use crate::git::sites::Site;
use crate::json::Json;
use crate::web::Request;

/// The open requests of a project, the ones that changed last first.
const REQUESTS: &str = "query($path:ID!){project(fullPath:$path){mergeRequests(state:opened,\
    first:100,sort:UPDATED_DESC){nodes{iid title draft sourceBranch targetBranch sourceProjectId \
    targetProjectId updatedAt author{username} headPipeline{status}}}}}";

/// One of them with its description, its jobs and its reviews; and the same without what an
/// older server does not know.
const REQUEST: [&str; 2] = [
    "query($path:ID!,$iid:String!){project(fullPath:$path){mergeRequest(iid:$iid){iid title \
     draft state description sourceBranch targetBranch diffHeadSha diffRefs{baseSha} \
     sourceProjectId targetProjectId updatedAt author{username} approvedBy{nodes{username}} \
     reviewers{nodes{username mergeRequestInteraction{reviewState}}} headPipeline{status \
     jobs(first:100){nodes{id name status duration allowFailure}}}}}}",
    "query($path:ID!,$iid:String!){project(fullPath:$path){mergeRequest(iid:$iid){iid title \
     draft state description sourceBranch targetBranch diffHeadSha sourceProjectId \
     targetProjectId updatedAt author{username} headPipeline{status}}}}",
];

/// The scopes with which a token reaches the projects and their requests.
const SCOPES: [&str; 2] = ["api", "read_api"];

/// A request for `path` of the interface at `site`.
pub(super) fn request(site: &Site, path: &str) -> Option<Request> {
    let request = if path == "/graphql" {
        site.request("/api/graphql")?
    } else {
        site.request(&format!("/api/v4{path}"))?
    };
    Some(request.with("Accept", "application/json"))
}

/// The path of the list number `page` of the projects of the user, with `count` in it.
pub(super) fn projects(page: usize, count: usize) -> String {
    format!(
        "/projects?membership=true&simple=true&order_by=last_activity_at&per_page={count}\
         &page={page}"
    )
}

/// The path of a list with `count` projects at most that have `typed` in their names or in
/// those of their groups; if `is_of_user`, only of the user.
pub(super) fn search(typed: &str, is_of_user: bool, count: usize) -> String {
    let member = if is_of_user { "membership=true&" } else { "" };
    format!(
        "/projects?{member}search={}&search_namespaces=true&simple=true\
         &order_by=last_activity_at&per_page={count}",
        escaped(typed, false)
    )
}

/// The project in `item`.
pub(super) fn listed(item: &Json) -> Option<Listed> {
    Some(Listed {
        path: path_of(item, "path_with_namespace")?,
        visibility: visibility(item),
        at: moment_of(item, "last_activity_at"),
    })
}

/// Who can see what `item` tells of.
fn visibility(item: &Json) -> Visibility {
    match item.get("visibility").as_text() {
        Some("public") => Visibility::Public,
        Some("internal") => Visibility::Internal,
        _ => Visibility::Private,
    }
}

/// The path of the list number `page` of the groups in which the user can work, with
/// `count` in it.
pub(super) fn groups(page: usize, count: usize) -> String {
    // The role of a developer is the least one with which a group can let one make projects.
    format!("/groups?min_access_level=30&order_by=path&per_page={count}&page={page}")
}

/// The group in `item`, unless nobody can make projects in it.
pub(super) fn owner(item: &Json) -> Option<Owner> {
    let path = text(item, "full_path");
    let is_open = item.get("project_creation_level").as_text() != Some("noone");
    let number = item.get("id").as_integer()?;
    (is_open && is_owner(&path)).then(|| Owner {
        number: Some(number),
        path,
        widest: visibility(item),
    })
}

/// Where and with what the project `new` is asked for.
pub(super) fn creation(new: &NewProject) -> (String, Json) {
    let visibility = match new.visibility {
        Visibility::Private => "private",
        Visibility::Internal => "internal",
        Visibility::Public => "public",
    };
    let mut asked = Json::object([
        ("name", Json::from(&*new.name)),
        ("visibility", Json::from(visibility)),
    ]);
    if let Some(number) = new.owner.as_ref().and_then(|owner| owner.number) {
        asked.set("namespace_id", Json::from(number));
    }
    ("/projects".to_owned(), asked)
}

/// What the open requests of the project at `path` are asked for with.
pub(super) fn requests(path: &str) -> Query {
    Query {
        text: REQUESTS,
        variables: Json::object([("path", Json::from(path))]),
        project: "project",
    }
}

/// What the request `number` of the project at `path` is asked for with: `is_whole` for a
/// server that knows all of it.
pub(super) fn request_of(path: &str, number: u64, is_whole: bool) -> Query {
    let variables = [
        ("path", Json::from(path)),
        ("iid", Json::from(number.to_string())),
    ];
    Query {
        text: REQUEST[usize::from(!is_whole)],
        variables: Json::object(variables),
        project: "project",
    }
}

/// The request in `node`.
pub(super) fn opened(node: &Json) -> Option<Opened> {
    Some(Opened {
        number: node.get("iid").as_text()?.parse().ok()?,
        title: text(node, "title"),
        author: text(node.get("author"), "username"),
        branch: text(node, "sourceBranch"),
        is_of_fork: node.get("sourceProjectId") != node.get("targetProjectId"),
        into: text(node, "targetBranch"),
        is_draft: node.get("draft").is_true(),
        checks: match node.get("headPipeline").get("status").as_text() {
            Some("SUCCESS") => Checks::Passed,
            Some("FAILED") => Checks::Failed,
            Some("CANCELED" | "SKIPPED" | "MANUAL") | None => Checks::None,
            Some(_) => Checks::Running,
        },
        at: moment_of(node, "updatedAt"),
    })
}

/// All that `node` tells of the request in it.
pub(super) fn details(node: &Json) -> Option<Details> {
    let approved = nodes(node, "approvedBy").iter();
    let approved: Vec<String> = approved.map(|own| text(own, "username")).collect();
    let asked = nodes(node, "reviewers");
    let mut reviews: Vec<Review> = { asked.iter() }
        .map(|own| {
            let who = text(own, "username");
            let said = own.get("mergeRequestInteraction").get("reviewState");
            let opinion = match said.as_text() {
                _ if approved.contains(&who) => Opinion::Approved,
                Some("REQUESTED_CHANGES") => Opinion::Refused,
                Some("REVIEWED") => Opinion::Commented,
                _ => Opinion::Asked,
            };
            Review { who, opinion }
        })
        .collect();
    // Nobody has to be asked to say yes.
    let others = approved.into_iter();
    let others = others.filter(|who| asked.iter().all(|own| text(own, "username") != *who));
    reviews.extend(others.map(|who| Review {
        who,
        opinion: Opinion::Approved,
    }));
    reviews.retain(|own| !own.who.is_empty());
    let jobs = nodes(node.get("headPipeline"), "jobs");
    Some(Details {
        opened: opened(node)?,
        stage: match node.get("state").as_text() {
            Some("merged") => Stage::Merged,
            Some("closed" | "locked") => Stage::Closed,
            _ => Stage::Open,
        },
        head: commit(node, "diffHeadSha"),
        base: commit(node.get("diffRefs"), "baseSha"),
        text: description(node, "description"),
        checks: jobs.iter().map(job).collect(),
        reviews,
    })
}

/// The job in `node`.
fn job(node: &Json) -> Check {
    let standing = match node.get("status").as_text() {
        Some("SUCCESS") => Standing::Passed,
        Some("FAILED") if node.get("allowFailure").is_true() => Standing::Allowed,
        Some("FAILED") => Standing::Failed,
        Some("RUNNING" | "CANCELING") => Standing::Running,
        Some("CANCELED") => Standing::Canceled,
        Some("SKIPPED") => Standing::Skipped,
        Some("MANUAL") => Standing::Manual,
        _ => Standing::Waiting,
    };
    // `gid://gitlab/Ci::Build/123`; one that only starts another pipeline has no page.
    let id = node.get("id").as_text().unwrap_or_default();
    let number = id.strip_prefix("gid://gitlab/Ci::Build/");
    Check {
        name: text(node, "name"),
        standing,
        took: node.get("duration").as_integer().filter(|took| *took >= 0),
        page: number.and_then(|number| number.parse().ok()),
    }
}

/// Whether the token that `answer` describes reaches the projects and their requests. An
/// older server or a sign-in of another kind says nothing of it.
pub(super) fn reaches(answer: &Json) -> bool {
    let mut scopes = answer.get("scopes").items().iter().peekable();
    let is_one = |scope: &Json| scope.as_text().is_some_and(|scope| SCOPES.contains(&scope));
    scopes.peek().is_none() || scopes.any(is_one)
}

/// The last day of the token that `answer` describes, as `2027-03-12`.
pub(super) fn last_day(answer: &Json) -> Option<String> {
    let day = answer.get("expires_at").as_text()?.get(..10)?;
    let mut parts = day.split('-').map(|part| (part.len(), part.parse::<u32>()));
    let is_day = [4, 2, 2]
        .iter()
        .all(|length| matches!(parts.next(), Some((own, Ok(_))) if own == *length));
    (is_day && parts.next().is_none()).then(|| day.to_owned())
}

/// The version in `answer`, such as `17.6`: what stands before its second dot.
pub(super) fn version(answer: &Json) -> Option<String> {
    let version = answer.get("version").as_text()?;
    let numbers: Vec<&str> = version.splitn(3, '.').take(2).collect();
    let is_number = |part: &&str| {
        (1..=4).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    (numbers.len() == 2 && numbers.iter().all(is_number)).then(|| numbers.join("."))
}
