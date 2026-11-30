//! The raw inputs, shaped as they are fetched and cached.
//!
//! `.cache/history.json` and `.cache/activity.json` persist between runs (and
//! between versions of this tool, through the CI cache), so every field added
//! later is `#[serde(default)]` and unknown keys survive a rewrite. The
//! shapes match the JavaScript contributor cards' caches, so either tool can
//! pick up the other's.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;

pub mod time;

/// Keys this version does not know, kept as they were.
pub type Unknown = BTreeMap<String, Value>;

/// A pull request, issue or discussion number: a JSON object key, so a
/// string on the wire. (A plain `u32` key would not survive the buffering
/// `#[serde(flatten)]` does.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Number(pub u32);

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl de::Visitor<'_> for V {
            type Value = Number;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number, or a string holding one")
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Number, E> {
                u32::try_from(v)
                    .map(Number)
                    .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(v), &self))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Number, E> {
                v.parse()
                    .map(Number)
                    .map_err(|_| E::invalid_value(de::Unexpected::Str(v), &self))
            }
        }
        d.deserialize_any(V)
    }
}

/// The default branch's history, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub commits: Vec<Commit>,
    /// RFC 3339.
    #[serde(default, rename = "fetchedAt", skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub oid: String,
    /// The committed date, RFC 3339.
    pub date: String,
    /// The headline GitHub gives, which it may cut short.
    pub head: String,
    #[serde(default)]
    pub authors: Vec<Author>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// A commit author (or co-author) as the commit names them, and the GitHub
/// account GitHub ties them to, when it does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Author {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub login: Option<String>,
    /// The account's profile name.
    #[serde(default)]
    pub uname: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    /// The account's X handle.
    #[serde(default)]
    pub x: Option<String>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// Contributions that are not commits, by number.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    #[serde(default)]
    pub prs: BTreeMap<Number, PullRequest>,
    #[serde(default)]
    pub issues: BTreeMap<Number, Issue>,
    #[serde(default)]
    pub discussions: BTreeMap<Number, Discussion>,
    /// Whether the last fetch finished; only then is the data whole.
    #[serde(default)]
    pub complete: bool,
    /// When the last finished fetch started, RFC 3339.
    #[serde(default, rename = "fetchedAt", skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// Someone GitHub knows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Who {
    pub login: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullRequest {
    pub title: String,
    /// When it was merged, RFC 3339.
    #[serde(default)]
    pub merged: Option<String>,
    /// The merge commit.
    #[serde(default)]
    pub merge: Option<String>,
    /// The author's login.
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub reviews: Vec<Review>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// RFC 3339.
    #[serde(default)]
    pub at: Option<String>,
    /// GitHub's review state ("APPROVED", "COMMENTED", ...), as given.
    pub state: String,
    pub who: Who,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub title: String,
    /// When it was opened, RFC 3339.
    pub at: String,
    /// "OPEN" or "CLOSED", as given.
    #[serde(default)]
    pub state: String,
    /// Why it was closed ("COMPLETED", "NOT_PLANNED", "DUPLICATE"), as given.
    #[serde(default)]
    pub reason: Option<String>,
    /// In lower case.
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub who: Option<Who>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Discussion {
    pub title: String,
    /// When it was started, RFC 3339.
    pub at: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub who: Option<Who>,
    /// The accepted answer.
    #[serde(default)]
    pub answer: Option<Answer>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// RFC 3339.
    pub at: String,
    pub who: Who,
}

/// What a clone of the repository says: its tags, the shape of its history
/// and its commits' full subjects. Read by `cards-git`, used by the ledger.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoFacts {
    pub tags: Vec<Tag>,
    /// Every commit reachable from a tag or the default branch, each with its
    /// parents, children before parents.
    pub graph: Vec<GraphCommit>,
    /// The default branch's commits, oldest first.
    pub head: Vec<String>,
    /// Full subjects (GitHub cuts long headlines short), by commit.
    pub subjects: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    /// When the tag was made (an annotated tag's own date, else its
    /// commit's), unix seconds.
    pub at: i64,
    /// The commit it points at.
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCommit {
    pub oid: String,
    pub parents: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_javascript_caches_and_keeps_what_it_does_not_know() {
        let raw = r#"{"commits":[{"oid":"abc","date":"2022-02-01T00:00:00Z","head":"feat: x (#1)","authors":[{"name":"A","email":"a@x","login":"a","uname":null,"avatar":null,"x":null,"future":1}]}],"fetchedAt":"2026-01-01T00:00:00Z","later":true}"#;
        let h: History = serde_json::from_str(raw).expect("parses");
        assert_eq!(h.commits.len(), 1);
        assert_eq!(h.unknown.get("later"), Some(&Value::Bool(true)));
        let again: History =
            serde_json::from_str(&serde_json::to_string(&h).expect("writes")).expect("parses");
        assert_eq!(again, h);
        assert!(
            serde_json::to_string(&h)
                .expect("writes")
                .contains("\"future\":1")
        );

        let raw = r#"{"prs":{"12":{"title":"t","merged":"2022-02-01T00:00:00Z","merge":"abc","author":"a","reviews":[{"at":null,"state":"APPROVED","who":{"login":"b","name":null,"avatar":null}}]}},"issues":{},"discussions":{},"complete":true}"#;
        let a: Activity = serde_json::from_str(raw).expect("parses");
        assert_eq!(a.prs.get(&Number(12)).map(|p| p.reviews.len()), Some(1));
        assert!(a.complete);
        let again: Activity =
            serde_json::from_str(&serde_json::to_string(&a).expect("writes")).expect("parses");
        assert_eq!(again, a);
    }
}
