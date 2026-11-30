use cards_source::{
    Activity, Answer, Discussion, Issue, Number, PullRequest, Review, Unknown, Who, time,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::history::PageInfo;
use crate::{ApiError, Client, Progress};

/// Below this many points left, a fetch stops and saves what it has.
const BUDGET_FLOOR: u64 = 30;
/// A re-run reads back this far before the last finished one.
const OVERLAP_SECS: i64 = 2 * 86_400;

const WHO: &str = "login avatarUrl ... on User { name }";

#[derive(Serialize)]
struct Vars<'a> {
    owner: &'a str,
    name: &'a str,
    cursor: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data<N> {
    repository: Option<Collection<N>>,
    rate_limit: Option<RateLimit>,
}

#[derive(Deserialize)]
struct Collection<N> {
    c: Conn<N>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conn<N> {
    page_info: PageInfo,
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<N>>,
}

#[derive(Deserialize)]
struct List<N> {
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<N>>,
}

#[derive(Deserialize)]
struct RateLimit {
    remaining: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WhoNode {
    login: String,
    avatar_url: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

impl From<WhoNode> for Who {
    fn from(w: WhoNode) -> Self {
        Who {
            login: w.login,
            name: w.name.filter(|n| !n.is_empty()),
            avatar: w.avatar_url,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrNode {
    number: u32,
    title: String,
    updated_at: String,
    merged_at: Option<String>,
    merge_commit: Option<Oid>,
    author: Option<Login>,
    latest_reviews: Option<List<ReviewNode>>,
}

#[derive(Deserialize)]
struct Oid {
    oid: String,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewNode {
    state: String,
    submitted_at: Option<String>,
    author: Option<WhoNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueNode {
    number: u32,
    title: String,
    updated_at: String,
    created_at: String,
    state: String,
    state_reason: Option<String>,
    author: Option<WhoNode>,
    labels: Option<List<Name>>,
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscussionNode {
    number: u32,
    title: String,
    updated_at: String,
    created_at: String,
    category: Option<Name>,
    author: Option<WhoNode>,
    answer: Option<AnswerNode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnswerNode {
    created_at: String,
    author: Option<WhoNode>,
}

/// How a fetch of the activity ended.
#[derive(Debug)]
pub struct ActivityRun {
    /// Everything known, this run's reads included; worth saving either way.
    pub activity: Activity,
    /// Why it stopped early, if it did. The cache is then marked incomplete,
    /// and the next run reads everything again.
    pub stopped: Option<ApiError>,
}

/// Reads reviews on merged pull requests, issues and discussions, each
/// newest-updated first, stopping at what the last finished run saw (with
/// two days' overlap).
pub fn fetch_activity(
    client: &Client,
    mut cache: Activity,
    now: i64,
    mut on: impl FnMut(Progress),
) -> ActivityRun {
    // only trust the last run's cut-off if that run finished
    let since = match (
        cache.complete,
        cache.fetched_at.as_deref().and_then(time::parse_rfc3339),
    ) {
        (true, Some(t)) => t - OVERLAP_SECS,
        _ => i64::MIN,
    };
    let mut run = Run {
        client,
        since,
        on: &mut on,
        budget_low: false,
    };

    let field = "pullRequests(states: MERGED, first: 50, after: $cursor, orderBy: {field: UPDATED_AT, direction: DESC})";
    let node = format!(
        "number title updatedAt mergedAt mergeCommit {{ oid }} author {{ login }} latestReviews(first: 10) {{ nodes {{ state submittedAt author {{ {WHO} }} }} }}"
    );
    let result = run.collect("prs", field, &node, |n: PrNode| {
        let pr = PullRequest {
            title: n.title,
            merged: n.merged_at,
            merge: n.merge_commit.map(|m| m.oid),
            author: n.author.map(|a| a.login),
            reviews: n
                .latest_reviews
                .map(|l| l.nodes)
                .unwrap_or_default()
                .into_iter()
                .flatten()
                .filter(|r| r.state != "PENDING")
                .filter_map(|r| {
                    Some(Review {
                        at: r.submitted_at,
                        state: r.state,
                        who: r.author?.into(),
                    })
                })
                .collect(),
            unknown: Unknown::new(),
        };
        (n.number, n.updated_at, pr)
    });
    let result = result.and_then(|prs| {
        merge(&mut cache.prs, prs);
        let field = "issues(first: 100, after: $cursor, orderBy: {field: UPDATED_AT, direction: DESC})";
        let node = format!(
            "number title updatedAt createdAt state stateReason author {{ {WHO} }} labels(first: 10) {{ nodes {{ name }} }}"
        );
        run.collect("issues", field, &node, |n: IssueNode| {
            let issue = Issue {
                title: n.title,
                at: n.created_at,
                state: n.state,
                reason: n.state_reason,
                labels: n.labels.map(|l| l.nodes).unwrap_or_default().into_iter().flatten().map(|l| l.name.to_lowercase()).collect(),
                who: n.author.map(Into::into),
                unknown: Unknown::new(),
            };
            (n.number, n.updated_at, issue)
        })
    });
    let result = result.and_then(|issues| {
        merge(&mut cache.issues, issues);
        let field = "discussions(first: 100, after: $cursor, orderBy: {field: UPDATED_AT, direction: DESC})";
        let node = format!(
            "number title updatedAt createdAt category {{ name }} author {{ {WHO} }} answer {{ createdAt author {{ {WHO} }} }}"
        );
        run.collect("discussions", field, &node, |n: DiscussionNode| {
            let d = Discussion {
                title: n.title,
                at: n.created_at,
                category: n.category.map(|c| c.name),
                who: n.author.map(Into::into),
                answer: n.answer.and_then(|a| Some(Answer { at: a.created_at, who: a.author?.into() })),
                unknown: Unknown::new(),
            };
            (n.number, n.updated_at, d)
        })
    });
    let stopped = match result {
        Ok(discussions) => {
            merge(&mut cache.discussions, discussions);
            None
        }
        Err(e) => Some(e),
    };
    let complete = stopped.is_none() && !run.budget_low;
    cache.complete = complete;
    if complete {
        cache.fetched_at = Some(time::format_rfc3339(now));
    }
    ActivityRun {
        activity: cache,
        stopped,
    }
}

fn merge<T>(store: &mut std::collections::BTreeMap<Number, T>, fresh: Vec<(u32, T)>) {
    for (n, item) in fresh {
        store.insert(Number(n), item);
    }
}

struct Run<'a, F> {
    client: &'a Client,
    since: i64,
    on: &'a mut F,
    budget_low: bool,
}

impl<F: FnMut(Progress)> Run<'_, F> {
    /// Reads one collection newest-updated first until it reaches what the
    /// last run saw, the end, or the end of the budget.
    fn collect<N: DeserializeOwned, T>(
        &mut self,
        name: &'static str,
        field: &str,
        node: &str,
        keep: impl Fn(N) -> (u32, String, T),
    ) -> Result<Vec<(u32, T)>, ApiError> {
        let mut out = Vec::new();
        if self.budget_low {
            return Ok(out);
        }
        let query = format!(
            "query($owner: String!, $name: String!, $cursor: String) {{ repository(owner: $owner, name: $name) {{ c: {field} {{ pageInfo {{ hasNextPage endCursor }} nodes {{ {node} }} }} }} rateLimit {{ remaining }} }}"
        );
        let mut cursor: Option<String> = None;
        loop {
            let vars = Vars {
                owner: &self.client.owner,
                name: &self.client.repo,
                cursor: cursor.as_deref(),
            };
            let data: Data<N> = self.client.graphql(&query, &vars)?;
            let page = data.repository.ok_or(ApiError::Empty)?.c;
            let mut older = false;
            for n in page.nodes.into_iter().flatten() {
                let (number, updated, item) = keep(n);
                if time::parse_rfc3339(&updated).is_some_and(|t| t < self.since) {
                    older = true;
                    break;
                }
                out.push((number, item));
            }
            (self.on)(Progress::Activity {
                collection: name,
                read: out.len(),
            });
            if older || !page.page_info.has_next_page {
                return Ok(out);
            }
            if let Some(remaining) = data
                .rate_limit
                .map(|r| r.remaining)
                .filter(|&r| r < BUDGET_FLOOR)
            {
                (self.on)(Progress::BudgetLow { remaining });
                self.budget_low = true;
                return Ok(out);
            }
            cursor = page.page_info.end_cursor;
            if cursor.is_none() {
                return Ok(out);
            }
        }
    }
}
