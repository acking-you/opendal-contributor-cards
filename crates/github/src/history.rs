use std::collections::HashSet;

use cards_source::{Author, Commit, History, Unknown, time};
use serde::{Deserialize, Serialize};

use crate::{ApiError, Client, Progress};

const QUERY: &str = r#"
query($owner: String!, $name: String!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef {
      target {
        ... on Commit {
          history(first: 100, after: $cursor) {
            totalCount
            pageInfo { hasNextPage endCursor }
            nodes {
              oid
              committedDate
              messageHeadline
              authors(first: 10) {
                nodes { name email user { login name avatarUrl twitterUsername } }
              }
            }
          }
        }
      }
    }
  }
}"#;

#[derive(Serialize)]
struct Vars<'a> {
    owner: &'a str,
    name: &'a str,
    cursor: Option<&'a str>,
}

#[derive(Deserialize)]
struct Data {
    repository: Option<Repository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    default_branch_ref: Option<BranchRef>,
}

#[derive(Deserialize)]
struct BranchRef {
    target: Option<Target>,
}

#[derive(Deserialize)]
struct Target {
    history: Option<Page>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    total_count: u64,
    page_info: PageInfo,
    #[serde(default)]
    nodes: Vec<Option<Node>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PageInfo {
    pub(crate) has_next_page: bool,
    pub(crate) end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    oid: String,
    committed_date: String,
    message_headline: String,
    authors: Authors,
}

#[derive(Deserialize)]
struct Authors {
    #[serde(default)]
    nodes: Vec<Option<AuthorNode>>,
}

#[derive(Deserialize)]
struct AuthorNode {
    name: Option<String>,
    email: Option<String>,
    user: Option<User>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    login: String,
    name: Option<String>,
    avatar_url: Option<String>,
    twitter_username: Option<String>,
}

/// The default branch's history with `cache` brought up to date: pages are
/// read newest first until one reaches a commit already cached. Returns the
/// new history and how many commits are new. On failure nothing is merged,
/// so the cache never has a gap.
pub fn fetch_history(
    client: &Client,
    cache: &History,
    now: i64,
    mut on: impl FnMut(Progress),
) -> Result<(History, usize), ApiError> {
    let known: HashSet<&str> = cache.commits.iter().map(|c| c.oid.as_str()).collect();
    let mut fresh = Vec::new();
    let mut cursor: Option<String> = None;
    let mut read = 0;
    loop {
        let vars = Vars {
            owner: &client.owner,
            name: &client.repo,
            cursor: cursor.as_deref(),
        };
        let data: Data = client.graphql(QUERY, &vars)?;
        let page = data
            .repository
            .and_then(|r| r.default_branch_ref)
            .and_then(|b| b.target)
            .and_then(|t| t.history)
            .ok_or(ApiError::Empty)?;
        let mut done = false;
        for node in page.nodes.into_iter().flatten() {
            if known.contains(node.oid.as_str()) {
                done = true;
                break;
            }
            fresh.push(commit(node));
        }
        read += 100;
        on(Progress::History {
            read: read.min(usize::try_from(page.total_count).unwrap_or(usize::MAX)),
            total: page.total_count,
        });
        if done || !page.page_info.has_next_page {
            break;
        }
        cursor = page.page_info.end_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let new = fresh.len();
    fresh.extend(cache.commits.iter().cloned());
    let history = History {
        commits: fresh,
        fetched_at: Some(time::format_rfc3339(now)),
        unknown: cache.unknown.clone(),
    };
    Ok((history, new))
}

fn commit(n: Node) -> Commit {
    Commit {
        oid: n.oid,
        date: n.committed_date,
        head: n.message_headline,
        authors: n
            .authors
            .nodes
            .into_iter()
            .flatten()
            .map(|a| {
                let (login, uname, avatar, x) = match a.user {
                    Some(u) => (Some(u.login), u.name, u.avatar_url, u.twitter_username),
                    None => (None, None, None, None),
                };
                Author {
                    name: a.name,
                    email: a.email,
                    login,
                    uname,
                    avatar,
                    x,
                    unknown: Unknown::new(),
                }
            })
            .collect(),
        unknown: Unknown::new(),
    }
}
