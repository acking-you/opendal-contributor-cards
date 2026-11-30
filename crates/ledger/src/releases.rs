use std::cmp::Ordering;
use std::collections::HashMap;

use cards_model::{Release, Shipped};
use cards_project::Project;
use cards_source::{GraphCommit, RepoFacts};

/// A tag dated more than this after the version that follows it was cut
/// long after its line moved on.
const LATE_TAG_SECS: i64 = 3 * 86_400;

/// The releases, in version order, and which one each commit shipped in.
#[derive(Debug, Clone, Default)]
pub struct Releases {
    pub list: Vec<Release>,
    /// The first release containing each commit.
    shipped: HashMap<String, u16>,
    /// The default branch's commits, by oid, to their position (oldest 0).
    pub order: HashMap<String, usize>,
}

fn version(tag: &str) -> Vec<u64> {
    tag.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

fn by_version(a: &str, b: &str) -> Ordering {
    let (x, y) = (version(a), version(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (
            x.get(i).copied().unwrap_or(0),
            y.get(i).copied().unwrap_or(0),
        );
        if p != q {
            return p.cmp(&q);
        }
    }
    Ordering::Equal
}

impl Releases {
    pub fn read(project: &Project, repo: &RepoFacts) -> Self {
        let mut tags: Vec<_> = repo
            .tags
            .iter()
            .filter(|t| project.is_release(&t.name))
            .collect();
        tags.sort_by(|a, b| by_version(&a.name, &b.name));
        let kept: Vec<_> = tags
            .iter()
            .enumerate()
            .filter(|&(i, t)| {
                tags.get(i + 1)
                    .is_none_or(|next| t.at <= next.at + LATE_TAG_SECS)
            })
            .map(|(_, t)| *t)
            .collect();
        let heads: Vec<&str> = kept.iter().map(|t| t.commit.as_str()).collect();
        let shipped = credit(&repo.graph, &heads);
        Self {
            list: kept
                .iter()
                .map(|t| Release {
                    tag: t.name.clone(),
                    at: t.at,
                })
                .collect(),
            shipped,
            order: repo
                .head
                .iter()
                .enumerate()
                .map(|(i, oid)| (oid.clone(), i))
                .collect(),
        }
    }

    /// Where a commit shipped: a release, or `Next` when it is on the
    /// default branch but in none yet.
    pub fn of(&self, oid: &str) -> Option<u16> {
        self.shipped.get(oid).copied()
    }

    /// Where a merge commit's change shipped, for a review.
    pub fn shipped(&self, oid: Option<&str>) -> Shipped {
        match oid {
            Some(oid) => match self.of(oid) {
                Some(i) => Shipped::In(i),
                None if self.order.contains_key(oid) => Shipped::Next,
                None => Shipped::Nowhere,
            },
            None => Shipped::Nowhere,
        }
    }
}

/// Credits every commit to the first of `releases` (heads in version order)
/// whose history contains it, in one walk of the graph: a release's walk
/// stops at commits an earlier release took, since all their ancestors were
/// taken with them.
fn credit(graph: &[GraphCommit], releases: &[&str]) -> HashMap<String, u16> {
    let index: HashMap<&str, usize> = graph
        .iter()
        .enumerate()
        .map(|(i, c)| (c.oid.as_str(), i))
        .collect();
    let parents: Vec<Vec<usize>> = graph
        .iter()
        .map(|c| {
            c.parents
                .iter()
                .filter_map(|p| index.get(p.as_str()).copied())
                .collect()
        })
        .collect();
    let mut taken: Vec<Option<u16>> = vec![None; graph.len()];
    let mut stack = Vec::new();
    for (r, head) in releases.iter().enumerate() {
        let Ok(r) = u16::try_from(r) else { break };
        let Some(&start) = index.get(head) else {
            continue;
        };
        stack.push(start);
        while let Some(c) = stack.pop() {
            let Some(slot) = taken.get_mut(c) else {
                continue;
            };
            if slot.is_some() {
                continue;
            }
            *slot = Some(r);
            if let Some(ps) = parents.get(c) {
                stack.extend(
                    ps.iter()
                        .copied()
                        .filter(|&p| taken.get(p).is_some_and(Option::is_none)),
                );
            }
        }
    }
    graph
        .iter()
        .zip(taken)
        .filter_map(|(c, r)| Some((c.oid.clone(), r?)))
        .collect()
}

/// The same crediting the slow way, one full history per release, for
/// checking [`Releases`] against.
pub fn credit_naively(graph: &[GraphCommit], releases: &[&str]) -> HashMap<String, u16> {
    let by_oid: HashMap<&str, &GraphCommit> = graph.iter().map(|c| (c.oid.as_str(), c)).collect();
    let mut out = HashMap::new();
    for (r, head) in releases.iter().enumerate() {
        let Ok(r) = u16::try_from(r) else { break };
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![*head];
        while let Some(oid) = stack.pop() {
            if !seen.insert(oid) || !by_oid.contains_key(oid) {
                continue;
            }
            out.entry(oid.to_owned()).or_insert(r);
            if let Some(c) = by_oid.get(oid) {
                stack.extend(c.parents.iter().map(String::as_str));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic random DAG: each commit has one to three parents
    /// among the commits before it.
    fn dag(n: usize, seed: u64) -> Vec<GraphCommit> {
        let mut s = seed;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        (0..n)
            .map(|i| {
                let parents = if i == 0 {
                    vec![]
                } else {
                    let k = 1 + (next() % 3) as usize;
                    let mut ps: Vec<String> = (0..k)
                        .map(|_| format!("c{}", next() as usize % i))
                        .collect();
                    ps.dedup();
                    ps
                };
                GraphCommit {
                    oid: format!("c{i}"),
                    parents,
                }
            })
            .rev()
            .collect()
    }

    #[test]
    fn one_walk_credits_as_the_full_histories_do() {
        for seed in 1..40u64 {
            let graph = dag(300, seed * 7919);
            let mut heads: Vec<String> = (0..12)
                .map(|k| format!("c{}", (k * 37 + seed as usize * 11) % 300))
                .collect();
            heads.push("c299".into());
            let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
            assert_eq!(
                credit(&graph, &heads),
                credit_naively(&graph, &heads),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn versions_order_numerically() {
        let mut tags = vec!["v0.10.0", "v0.9.1", "v0.9.10", "v1.0.0", "v0.9.2"];
        tags.sort_by(|a, b| by_version(a, b));
        assert_eq!(
            tags,
            vec!["v0.9.1", "v0.9.2", "v0.9.10", "v0.10.0", "v1.0.0"]
        );
    }
}
