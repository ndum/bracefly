//! The open requests of a project, and what the server tells of one of them: its
//! description, its checks one by one, and what the reviewers think. GitHub calls them
//! pull requests, and GitLab merge requests.

use super::{Account, MOST, Refusal, github, gitlab, is_path, words_in};
use crate::git::branches;
use crate::git::hosts::Service;
use crate::json::Json;

/// The longest description, in bytes: far more than both services take.
const LONGEST: usize = 1 << 20;

/// What the checks of a request say together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Checks {
    /// It has none, or they were called off.
    None,
    Running,
    Passed,
    Failed,
}

/// A request to take over a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Opened {
    pub(crate) number: u64,
    pub(crate) title: String,
    pub(crate) author: String,
    /// The name of the branch where it comes from, and whether another project has it.
    pub(crate) branch: String,
    pub(crate) is_of_fork: bool,
    /// The branch that is to take it over.
    pub(crate) into: String,
    pub(crate) is_draft: bool,
    pub(crate) checks: Checks,
    /// When something changed in it last, in seconds from the start of 1970.
    pub(crate) at: Option<i64>,
}

/// What became of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Open,
    Merged,
    Closed,
}

/// How a check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Standing {
    Failed,
    Running,
    Waiting,
    /// Somebody has to start it.
    Manual,
    /// It failed, which does not count.
    Allowed,
    Passed,
    Canceled,
    Skipped,
}

/// A check of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Check {
    pub(crate) name: String,
    pub(crate) standing: Standing,
    /// How long it took, in seconds.
    pub(crate) took: Option<i64>,
    /// The number of its page on the server, where it has one.
    pub(crate) page: Option<u64>,
}

/// What a reviewer thinks of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opinion {
    /// They were asked and said nothing yet.
    Asked,
    Commented,
    Approved,
    /// They want something else first.
    Refused,
}

/// A reviewer of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Review {
    pub(crate) who: String,
    pub(crate) opinion: Opinion,
}

/// What the server tells of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Details {
    pub(crate) opened: Opened,
    pub(crate) stage: Stage,
    /// The number of its last commit, and of the one that its changes are counted from: the
    /// last one of the branch that is to take it over, or the one where it left that. The
    /// second is empty where the server does not say it.
    pub(crate) head: String,
    pub(crate) base: String,
    /// Its description, in Markdown.
    pub(crate) text: String,
    /// The ones that need somebody first.
    pub(crate) checks: Vec<Check>,
    pub(crate) reviews: Vec<Review>,
}

/// A question in the language of GraphQL, and in which field its answer has the project.
pub(super) struct Query {
    pub(super) text: &'static str,
    pub(super) variables: Json,
    pub(super) project: &'static str,
}

/// What the list in the field `name` of `node` has, but not more than it was asked for.
pub(super) fn nodes<'a>(node: &'a Json, name: &str) -> &'a [Json] {
    let nodes = node.get(name).get("nodes").items();
    &nodes[..nodes.len().min(MOST)]
}

/// The description in the field `name` of `node`, line by line.
pub(super) fn description(node: &Json, name: &str) -> String {
    let text = node.get(name).as_text().unwrap_or_default();
    let mut told = String::with_capacity(text.len().min(LONGEST));
    for line in crate::streams::without_sequences(text).lines() {
        if told.len() + line.len() > LONGEST {
            break;
        }
        told.extend(
            line.chars()
                .filter(|sign| *sign == '\t' || !sign.is_control()),
        );
        told.push('\n');
    }
    told
}

/// The number of a commit in the field `name` of `node`; nothing where that is none.
pub(super) fn commit(node: &Json, name: &str) -> String {
    let id = node.get(name).as_text().unwrap_or_default();
    let is_id = matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_id {
        id.to_lowercase()
    } else {
        String::new()
    }
}

/// Whether `git` can be asked for the branches of `own`.
fn has_names(own: &Opened) -> bool {
    branches::is_name(&own.branch) && branches::is_name(&own.into)
}

impl Account {
    /// What the server says of a project, asked with `query`.
    fn ask_of_project(&self, query: Query) -> Result<Json, Refusal> {
        let asked = [
            ("query", Json::from(query.text)),
            ("variables", query.variables),
        ];
        let answer = self.ask("/graphql", Some(&Json::object(asked)))?;
        // A sign-in that may not see the checks gets all of the rest, with an error.
        let project = answer.get("data").get(query.project);
        if *project != Json::Null {
            return Ok(project.clone());
        }
        let words = words_in(answer.get("errors"));
        let is_missing = words.is_empty() || words[0].contains("Could not resolve");
        Err(if is_missing {
            Refusal::Unknown
        } else {
            Refusal::Said(words.join("\n"))
        })
    }

    /// The open requests of the project at `path`, such as `owner/name`, the ones that
    /// changed last first.
    ///
    /// # Errors
    ///
    /// Why the server does not list them.
    pub(crate) fn requests(&self, path: &str) -> Result<Vec<Opened>, Refusal> {
        let (query, list) = match self.service {
            Service::GitHub => (github::requests(path), "pullRequests"),
            Service::GitLab => (Some(gitlab::requests(path)), "mergeRequests"),
        };
        let project = self.ask_of_project(query.ok_or(Refusal::Unknown)?)?;
        let opened = nodes(&project, list).iter();
        let opened = opened.filter_map(|node| match self.service {
            Service::GitHub => github::opened(node),
            Service::GitLab => gitlab::opened(node),
        });
        Ok(opened.filter(has_names).collect())
    }

    /// The `count` teams that a GitHub asks for a review of the request `number`. One whose
    /// name the user may not see is a team all the same.
    fn teams(&self, path: &str, number: u64, count: usize) -> impl Iterator<Item = Review> {
        // The path came with the repository, and here it is a part of an address.
        let is_asked = count > 0 && is_path(path);
        let asked = is_asked.then(|| self.ask(&github::reviewers(path, number), None));
        let answer = asked.and_then(Result::ok).unwrap_or(Json::Null);
        let names = github::names_of_teams(&answer).into_iter().map(Some);
        let names = names.chain(std::iter::repeat(None)).take(count);
        names.map(|name| Review {
            who: name.unwrap_or_else(|| "Team".to_owned()),
            opinion: Opinion::Asked,
        })
    }

    /// What the server tells of the request `number` of the project at `path`.
    ///
    /// # Errors
    ///
    /// Why it tells nothing.
    pub(crate) fn request(&self, path: &str, number: u64) -> Result<Details, Refusal> {
        let details = match self.service {
            Service::GitHub => {
                let query = github::request_of(path, number).ok_or(Refusal::Unknown)?;
                let project = self.ask_of_project(query)?;
                let node = project.get("pullRequest");
                let mut details = github::details(node);
                if let Some(details) = &mut details {
                    let teams = self.teams(path, number, github::teams(node));
                    details.reviews.extend(teams);
                }
                details
            }
            Service::GitLab => {
                let ask =
                    |is_whole| self.ask_of_project(gitlab::request_of(path, number, is_whole));
                // An older one does not know all of what is asked for, and says nothing then.
                let project = match ask(true) {
                    Err(Refusal::Said(words)) if words.contains("doesn't exist on type") => {
                        ask(false)?
                    }
                    project => project?,
                };
                gitlab::details(project.get("mergeRequest"))
            }
        };
        let details = details.filter(|own| has_names(&own.opened));
        let mut details = details.ok_or(Refusal::Unknown)?;
        // What needs somebody comes first, and the rest stays in the order of the server.
        details
            .checks
            .sort_by_key(|check| check.standing.min(Standing::Allowed));
        Ok(details)
    }
}
