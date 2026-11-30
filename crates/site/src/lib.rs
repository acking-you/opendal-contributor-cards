//! The static site, written into one directory:
//!
//! ```text
//! index.html            the world, and everyone as a list beneath it
//! c/<id>/index.html     a page per card: its own title, description and
//!                       preview for sharing; it opens the world on that card
//! data/world.bin        every card (postcard), fetched once by every page
//! data/c/<id>.bin       a card's whole record, fetched when it is opened
//! assets/               the stylesheet, the WebAssembly and its loader
//! avatars/              the pictures and their atlas (written by cards-avatars)
//! ```
//!
//! Every page names its assets by a hash of their contents, so a rebuild is
//! never served stale. Links are relative, so the site works under any path
//! (GitHub Pages serves it under `/<repo>/`).

mod pages;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cards_model::{Detail, World};

pub use pages::Copy;

#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    #[error("could not write {path}")]
    Write { path: PathBuf, source: io::Error },
    #[error("could not read {path}")]
    Read { path: PathBuf, source: io::Error },
    #[error("no browser build in {0}; run `cargo xtask web` first")]
    NoWeb(PathBuf),
    #[error("could not encode the data")]
    Encode(#[source] cards_model::EncodeError),
}

/// Where the site will be served from, for the absolute links previews
/// need, and what the front page says.
pub struct Options<'a> {
    /// The site's public address, ending in `/`.
    pub base_url: &'a str,
    pub copy: Copy<'a>,
    /// The cards' own repository, and where to ask for a card's removal.
    pub cards_repo: &'a str,
    /// The browser build (`cards_web.js`, `cards_web_bg.wasm`).
    pub web: &'a Path,
}

/// What was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub pages: usize,
    pub bytes: u64,
}

const WEB_FILES: [&str; 2] = ["cards_web.js", "cards_web_bg.wasm"];
const CSS: &str = include_str!("../assets/app.css");
const ICON: &str = include_str!("../assets/icon.svg");

fn write(path: &Path, bytes: &[u8], total: &mut u64) -> Result<(), SiteError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|source| SiteError::Write {
            path: dir.to_owned(),
            source,
        })?;
    }
    fs::write(path, bytes).map_err(|source| SiteError::Write {
        path: path.to_owned(),
        source,
    })?;
    *total += bytes.len() as u64;
    Ok(())
}

/// Writes the site into `out` (which may already hold `avatars/`).
pub fn write_site(
    out: &Path,
    world: &World,
    details: &[Detail],
    opts: &Options<'_>,
) -> Result<Written, SiteError> {
    let mut total = 0;
    let mut web = Vec::new();
    for f in WEB_FILES {
        let p = opts.web.join(f);
        if !p.is_file() {
            return Err(SiteError::NoWeb(opts.web.to_owned()));
        }
        web.push(fs::read(&p).map_err(|source| SiteError::Read { path: p, source })?);
    }
    let data = world.encode().map_err(SiteError::Encode)?;
    let mut h = sha1_smol::Sha1::new();
    h.update(CSS.as_bytes());
    for w in &web {
        h.update(w);
    }
    h.update(&data);
    let version = h
        .digest()
        .to_string()
        .get(..10)
        .unwrap_or_default()
        .to_owned();

    write(&out.join("data/world.bin"), &data, &mut total)?;
    for d in details {
        let bytes = d.encode().map_err(SiteError::Encode)?;
        write(
            &out.join("data/c").join(format!("{}.bin", d.id)),
            &bytes,
            &mut total,
        )?;
    }
    write(&out.join("assets/app.css"), CSS.as_bytes(), &mut total)?;
    write(&out.join("assets/icon.svg"), ICON.as_bytes(), &mut total)?;
    for (name, bytes) in WEB_FILES.iter().zip(&web) {
        write(&out.join("assets").join(name), bytes, &mut total)?;
    }
    write(&out.join(".nojekyll"), b"", &mut total)?;

    let page = pages::Pages {
        world,
        opts,
        version: &version,
    };
    write(&out.join("index.html"), page.index().as_bytes(), &mut total)?;
    write(&out.join("404.html"), page.missing().as_bytes(), &mut total)?;
    write(
        &out.join("manifest.webmanifest"),
        page.manifest().as_bytes(),
        &mut total,
    )?;
    let mut pages = 2;
    for (c, d) in world.cards.iter().zip(details) {
        write(
            &out.join("c").join(c.id.as_str()).join("index.html"),
            page.card(c, d).as_bytes(),
            &mut total,
        )?;
        pages += 1;
    }
    Ok(Written {
        pages,
        bytes: total,
    })
}
