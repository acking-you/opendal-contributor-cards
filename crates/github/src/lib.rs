//! GitHub's GraphQL API: the default branch's history with every commit's
//! authors resolved to accounts ([`fetch_history`]), and the contributions
//! that are not commits ([`fetch_activity`]). Both are incremental: a re-run
//! reads only what changed since the last one.

mod activity;
mod client;
mod history;

pub use activity::{ActivityRun, fetch_activity};
pub use client::{ApiError, Client, Problem, Retry, TokenError, TransportKind, token};
pub use history::fetch_history;

/// What a fetch reports as it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Commits read so far, of how many the branch has.
    History { read: usize, total: u64 },
    /// Items of a collection ("prs", "issues", "discussions") read so far.
    Activity {
        collection: &'static str,
        read: usize,
    },
    /// The API budget is nearly spent; the fetch stops here.
    BudgetLow { remaining: u64 },
}
