//! `cards`: fetch what the cards are built from, build the site, serve it.
//!
//! ```text
//! git clone --filter=blob:none --no-checkout https://github.com/apache/opendal .cache/repo
//! cards fetch            # needs $GITHUB_TOKEN or a signed-in `gh`
//! cargo xtask web        # the browser half, into target/web
//! cards build            # into dist/
//! cards serve            # http://localhost:8811
//! ```

mod build;
mod fetch;
mod previews;
mod serve;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use cards_project::Project;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "cards",
    about = "Contributor cards for Apache OpenDAL, as a 3D world"
)]
struct Cli {
    /// Where the fetched history, activity and pictures are kept.
    #[arg(long, global = true, default_value = ".cache")]
    cache: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Bring the commit history and the activity up to date from GitHub.
    Fetch {
        /// Only the commit history.
        #[arg(long, conflicts_with = "activity")]
        history: bool,
        /// Only the reviews, issues and discussions.
        #[arg(long)]
        activity: bool,
    },
    /// Print who the ledger finds, without building anything.
    Stats {
        /// The clone of the repository.
        #[arg(long, default_value = ".cache/repo")]
        repo: PathBuf,
        /// How many cards to list.
        #[arg(long, default_value_t = 12)]
        top: usize,
    },
    /// Build the site: every card, the world, the pictures.
    Build {
        /// The clone of the repository.
        #[arg(long, default_value = ".cache/repo")]
        repo: PathBuf,
        /// Where the site goes.
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        /// The browser build (`cargo xtask web`).
        #[arg(long, default_value = "target/web")]
        web: PathBuf,
        /// The site's public address, for link previews.
        #[arg(
            long,
            env = "CARDS_BASE_URL",
            default_value = "https://acking-you.github.io/opendal-contributor-cards/"
        )]
        base_url: String,
    },
    /// Serve the built site locally.
    Serve {
        #[arg(long, default_value = "dist")]
        dir: PathBuf,
        #[arg(long, default_value_t = 8811)]
        port: u16,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let project = Project::opendal(std::env::var("CARDS_MODE").is_ok_and(|m| m == "official"));
    match cli.command {
        Command::Fetch { history, activity } => {
            let (h, a) = if history || activity { (history, activity) } else { (true, true) };
            fetch::run(&project, &cli.cache, h, a)
        }
        Command::Build { repo, out, web, base_url } => {
            let base_url = if base_url.ends_with('/') { base_url } else { format!("{base_url}/") };
            build::run(&project, &cli.cache, &build::Args { repo, out, web, base_url })
        }
        Command::Serve { dir, port } => serve::run(&dir, port),
        Command::Stats { repo, top } => {
            let ledger = fetch::ledger(&project, &cli.cache, &repo)?;
            let t = ledger.world.totals;
            println!(
                "{} releases, {} commits, {} reviews, {} issues, {} discussions, {} contributors ({} without a GitHub account, {} left out)",
                t.releases,
                t.commits,
                t.reviews,
                t.issues,
                t.discussions,
                t.people,
                ledger.world.cards.iter().filter(|c| !c.github).count(),
                ledger.excluded
            );
            for c in ledger.world.cards.iter().take(top) {
                let role = ledger.world.facet(c.role).map_or("", |f| f.role.as_str());
                println!(
                    "No.{:04} {:<24} {:<22} {:>5}c {:>5}r {:>4}i {:>3} releases  {:?}",
                    c.no,
                    c.login,
                    role,
                    c.commits,
                    c.reviews,
                    c.issues,
                    c.releases.len(),
                    c.places.iter().map(|p| p.0.as_str()).collect::<Vec<_>>()
                );
            }
            Ok(())
        }
    }
    .context("cards")
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}
