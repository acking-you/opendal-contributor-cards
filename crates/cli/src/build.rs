use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use cards_avatars::Wanted;
use cards_model::Avatar;
use cards_project::Project;
use cards_site::{Copy, Options};

/// Marks a directory as this tool's output, so a rebuild may replace it.
const MARK: &str = ".cards-build";

pub struct Args {
    pub repo: PathBuf,
    pub out: PathBuf,
    pub web: PathBuf,
    pub base_url: String,
}

pub fn run(project: &Project, cache: &Path, args: &Args) -> Result<()> {
    let mut ledger = crate::fetch::ledger(project, cache, &args.repo)?;
    let t = ledger.world.totals;
    println!(
        "{} releases, {} commits, {} reviews, {} issues, {} discussions, {} contributors ({} without a GitHub account{})",
        t.releases,
        t.commits,
        t.reviews,
        t.issues,
        t.discussions,
        t.people,
        ledger.world.cards.iter().filter(|c| !c.github).count(),
        if ledger.excluded > 0 {
            format!(", {} left out on request", ledger.excluded)
        } else {
            String::new()
        }
    );

    // build next to the output, then swap it in, so a failed build leaves
    // the last good one in place
    let next = sibling(&args.out, "next");
    if next.exists() {
        replaceable(&next)?;
        fs::remove_dir_all(&next).with_context(|| format!("clearing {}", next.display()))?;
    }
    fs::create_dir_all(&next)?;
    fs::write(
        next.join(MARK),
        b"built by `cards build`; replaced on every build\n",
    )?;

    let wanted: Vec<(usize, Wanted<'_>)> = ledger
        .world
        .cards
        .iter()
        .zip(&ledger.avatar_urls)
        .enumerate()
        .filter_map(|(i, (c, url))| {
            Some((
                i,
                Wanted {
                    id: c.id.as_str(),
                    url: url.as_deref()?,
                },
            ))
        })
        .collect();
    let list: Vec<Wanted<'_>> = wanted.iter().map(|w| w.1).collect();
    let pictures = cards_avatars::gather(&list, &cache.join("avatars"), &next.join("avatars"), 12)
        .context("gathering avatars")?;
    println!(
        "avatars: {} of {} ({} fetched), atlas {}×{}",
        pictures.files.iter().flatten().count(),
        list.len(),
        pictures.fetched,
        pictures.atlas_size.0,
        pictures.atlas_size.1
    );
    for (id, miss) in pictures.misses.iter().take(5) {
        eprintln!("  no picture for {id}: {miss:#}");
    }
    let placed: Vec<(usize, Option<String>, bool)> = wanted
        .iter()
        .zip(pictures.files.iter().zip(&pictures.in_atlas))
        .map(|((i, _), (file, atlas))| (*i, file.clone(), *atlas))
        .collect();
    for (tile, (i, file, in_atlas)) in placed.into_iter().enumerate() {
        if let (Some(file), true, Some(card)) = (file, in_atlas, ledger.world.cards.get_mut(i)) {
            card.avatar = Some(Avatar {
                file,
                tile: u32::try_from(tile).unwrap_or(u32::MAX),
            });
        }
    }

    let opts = Options {
        base_url: &args.base_url,
        copy: Copy {
            title: project.copy.title,
            accent: project.copy.accent,
            lede: project.copy.lede,
            contribute: project.copy.contribute,
        },
        cards_repo: project.cards,
        web: &args.web,
    };
    let written = cards_site::write_site(&next, &ledger.world, &ledger.details, &opts)
        .context("writing the site")?;
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let started = std::time::Instant::now();
    let pictures = crate::previews::draw(
        &ledger.world,
        (project.copy.title, project.copy.accent),
        &next,
        &cache.join("previews"),
        workers,
    )
    .context("drawing the link previews")?;
    println!(
        "previews: {} drawn, {} from the cache, in {:.1}s",
        pictures.drawn,
        pictures.cached,
        started.elapsed().as_secs_f32()
    );

    if args.out.exists() {
        replaceable(&args.out)?;
        let old = sibling(&args.out, "old");
        if old.exists() {
            fs::remove_dir_all(&old)?;
        }
        fs::rename(&args.out, &old)?;
        fs::rename(&next, &args.out)?;
        fs::remove_dir_all(&old)?;
    } else {
        fs::rename(&next, &args.out)?;
    }
    println!(
        "wrote {} pages ({:.1} MB) to {} ({} mode)",
        written.pages,
        written.bytes as f64 / 1e6,
        args.out.display(),
        if project.official {
            "official"
        } else {
            "community"
        }
    );
    Ok(())
}

fn sibling(dir: &Path, suffix: &str) -> PathBuf {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "dist".into());
    dir.with_file_name(format!("{name}.{suffix}"))
}

/// Refuses to touch a directory this tool did not write.
fn replaceable(dir: &Path) -> Result<()> {
    if !dir.join(MARK).is_file() {
        bail!(
            "{} exists and was not written by `cards build`; move it away or pick another --out",
            dir.display()
        );
    }
    Ok(())
}
