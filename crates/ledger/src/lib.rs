//! The ledger: from the commit history GitHub knows, the activity that is not
//! commits, and what a clone says about releases, to everyone's card.
//!
//! - Releases: a commit is credited to the first release, in version order,
//!   that contains it. A tag cut long after the version that follows it is
//!   not a release of this line; left in, it would swallow everything since.
//! - Identities: GitHub ties most authors to an account. For the rest, a
//!   noreply address names its account; a name only one account also commits
//!   under is that account's; anyone else is kept, by name, without one.
//! - Order: everyone is numbered by their first contribution of any kind (a
//!   commit, a review, an issue, a discussion); ties go to commit order, then
//!   to the order of authors on the commit. Numbers are given before anyone
//!   is left out on request, so they never shift.
//! - Titles: from what someone did, never a rank.

mod commit;
mod people;
mod releases;

use cards_model::{Detail, World};
use cards_project::Project;
use cards_source::{Activity, History, RepoFacts};

pub use commit::{Headline, parse_headline};
pub use releases::{Releases, credit_naively};

pub struct Inputs<'a> {
    pub project: &'a Project,
    pub repo: &'a RepoFacts,
    pub history: &'a History,
    /// The activity, when a fetch of it has finished.
    pub activity: Option<&'a Activity>,
    /// When this build runs, unix seconds.
    pub now: i64,
}

/// Everyone's card, and what goes with them.
#[derive(Debug, Clone)]
pub struct Ledger {
    pub world: World,
    /// One per card, in the same order.
    pub details: Vec<Detail>,
    /// Where each card's picture comes from, in the same order.
    pub avatar_urls: Vec<Option<String>>,
    /// How many were left out on request.
    pub excluded: usize,
}

pub fn build(inputs: &Inputs<'_>) -> Ledger {
    let releases = Releases::read(inputs.project, inputs.repo);
    people::cards(inputs, &releases)
}
