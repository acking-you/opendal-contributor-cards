//! The pictures links to the cards preview with, drawn on the CPU and
//! cached by what they show.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use cards_model::{Card, World};
use cards_raster::{Fonts, Picture, RENDER_VERSION};

pub struct Drawn {
    pub drawn: usize,
    pub cached: usize,
}

fn picture(avatars: &Path, c: &Card) -> Option<Picture> {
    let a = c.avatar.as_ref()?;
    let im = image::open(avatars.join(&a.file)).ok()?.to_rgba8();
    Picture::from_rgba(im.width(), im.height(), im.as_raw())
}

/// What a card's picture depends on: the card, the releases it is drawn
/// against, the renderer.
fn key(world: &World, c: &Card) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(&RENDER_VERSION.to_le_bytes());
    h.update(&world.releases.len().to_le_bytes());
    h.update(world.site.name.as_bytes());
    h.update(format!("{c:?}").as_bytes());
    h.digest()
        .to_string()
        .get(..16)
        .unwrap_or_default()
        .to_owned()
}

/// Writes `c/<id>/card.jpg` for every card and `preview.jpg` for the site,
/// into `out`, reusing the cache where a card has not changed.
pub fn draw(
    world: &World,
    title: (&str, &str),
    out: &Path,
    cache: &Path,
    workers: usize,
) -> Result<Drawn> {
    std::fs::create_dir_all(cache).with_context(|| format!("creating {}", cache.display()))?;
    let fonts = Fonts::bundled();
    let avatars = out.join("avatars");
    let next = AtomicUsize::new(0);
    let drawn = AtomicUsize::new(0);
    let failed: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(c) = world.cards.get(i) else { break };
                    let result = (|| -> Result<()> {
                        let cached = cache.join(format!("{}-{}.jpg", c.id, key(world, c)));
                        let target = out.join("c").join(c.id.as_str()).join("card.jpg");
                        if !cached.is_file() {
                            let bytes = cards_raster::preview(
                                &fonts,
                                world,
                                c,
                                picture(&avatars, c).as_ref(),
                            )?;
                            cards_store::write_atomic(&cached, &bytes)?;
                            drawn.fetch_add(1, Ordering::Relaxed);
                        }
                        if let Some(dir) = target.parent() {
                            std::fs::create_dir_all(dir)?;
                        }
                        std::fs::copy(&cached, &target)
                            .with_context(|| format!("copying {}", cached.display()))?;
                        Ok(())
                    })();
                    if let Err(e) = result
                        && let Ok(mut f) = failed.lock()
                    {
                        f.get_or_insert(e.context(format!("the picture of {}", c.id)));
                    }
                }
            });
        }
    });
    if let Some(e) = failed
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        return Err(e);
    }
    forget_stale(world, cache);
    if let Some(first) = world.cards.first() {
        let bytes = cards_raster::site_preview(
            &fonts,
            world,
            title,
            first,
            picture(&avatars, first).as_ref(),
        )?;
        std::fs::write(out.join("preview.jpg"), bytes)?;
    }
    let n = drawn.into_inner();
    Ok(Drawn {
        drawn: n,
        cached: world.cards.len() - n,
    })
}

/// Drops cached pictures no card shows any more (this tool's own files,
/// `<id>-<16 hex digits>.jpg`), so the cache does not grow without end.
fn forget_stale(world: &World, cache: &Path) {
    let keep: std::collections::HashSet<String> = world
        .cards
        .iter()
        .map(|c| format!("{}-{}.jpg", c.id, key(world, c)))
        .collect();
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name
            .strip_suffix(".jpg")
            .and_then(|stem| stem.rsplit_once('-'))
            .is_some_and(|(_, hash)| {
                hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())
            });
        if ours && !keep.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
