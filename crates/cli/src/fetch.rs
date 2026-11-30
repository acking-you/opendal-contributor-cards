use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use cards_github::{Client, Progress, fetch_activity, fetch_history};
use cards_ledger::{Inputs, Ledger};
use cards_project::Project;
use cards_source::{Activity, History};

use crate::now;

pub fn run(project: &Project, cache: &Path, history: bool, activity: bool) -> Result<()> {
    let token = cards_github::token().context("a GitHub token")?;
    let client = Client::new(token, project.owner, project.repo)
        .on_retry(|e, wait| eprintln!("\n{e:#}; trying again in {:.1}s", wait.as_secs_f32()));
    let progress = |p: Progress| {
        match p {
            Progress::History { read, total } => eprint!("\rhistory: {read} / {total}"),
            Progress::Activity { collection, read } => eprint!("\r{collection}: {read}        "),
            Progress::BudgetLow { remaining } => {
                eprint!("\nAPI budget low ({remaining} left); stopping, the next run starts over")
            }
        }
        let _ = std::io::stderr().flush();
    };

    if history {
        let file = cache.join("history.json");
        let cached: History = cards_store::load_json(&file)?;
        let (fresh, new) = fetch_history(&client, &cached, now(), progress)
            .context("fetching the commit history")?;
        cards_store::save_json(&file, &fresh)?;
        eprintln!(
            "\n{new} new, {} cached -> {}",
            fresh.commits.len(),
            file.display()
        );
    }
    if activity {
        let file = cache.join("activity.json");
        let cached: Activity = cards_store::load_json(&file)?;
        let run = fetch_activity(&client, cached, now(), progress);
        cards_store::save_json(&file, &run.activity)?;
        let a = &run.activity;
        eprintln!(
            "\n{} pull requests, {} issues, {} discussions -> {} ({})",
            a.prs.len(),
            a.issues.len(),
            a.discussions.len(),
            file.display(),
            if a.complete {
                "complete"
            } else {
                "incomplete; the build leaves it out"
            }
        );
        if let Some(e) = run.stopped {
            return Err(e).context("fetching the activity");
        }
    }
    Ok(())
}

/// The ledger from the caches and the clone.
pub fn ledger(project: &Project, cache: &Path, repo: &Path) -> Result<Ledger> {
    let history: History = cards_store::load_json(&cache.join("history.json"))?;
    if history.commits.is_empty() {
        anyhow::bail!(
            "no commit history in {}; run `cards fetch` first",
            cache.display()
        );
    }
    let activity: Activity = cards_store::load_json(&cache.join("activity.json"))?;
    let activity = activity.complete.then_some(&activity);
    if activity.is_none() {
        eprintln!("no finished activity fetch; leaving reviews, issues and discussions out");
    }
    let facts = cards_git::read(repo, |t| project.is_release(t))
        .with_context(|| format!("reading {}", repo.display()))?;
    Ok(cards_ledger::build(&Inputs {
        project,
        repo: &facts,
        history: &history,
        activity,
        now: now(),
    }))
}
