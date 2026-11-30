//! Pictures are kept with the site rather than fetched from GitHub by each
//! reader: no third-party requests (as ASF sites require), no CORS trouble
//! when a card is drawn into a texture, and saved images that always have
//! their faces.
//!
//! Downloads are cached in `.cache/avatars` and refetched only when the
//! source URL changes. Each picture is cropped square and served on its own
//! at [`AVATAR_SIZE`] pixels, and packed into one atlas of [`ATLAS_TILE`]
//! pixel tiles, so the whole crowd of cards is drawn from a single texture.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cards_model::{ATLAS_COLUMNS, ATLAS_TILE, AVATAR_SIZE};
use cards_store::StoreError;
use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use serde::{Deserialize, Serialize};

/// The pictures' ground where they are transparent: the card's surface.
const GROUND: [u8; 3] = [0x16, 0x1c, 0x24];
/// The size asked of GitHub, a little over what is served, to downsample.
const FETCH_SIZE: u32 = 256;
const DOWNLOAD_LIMIT: u64 = 4 << 20;
const JPEG_QUALITY: u8 = 88;

pub const ATLAS_FILE: &str = "atlas.jpg";

/// A picture to fetch for a card.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    pub id: &'a str,
    pub url: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub enum AvatarError {
    #[error("could not write {path}")]
    Write { path: PathBuf, source: io::Error },
    #[error("could not encode {path}")]
    Encode {
        path: PathBuf,
        source: image::ImageError,
    },
    #[error("the avatar cache")]
    Store(#[from] StoreError),
}

/// Why one picture is missing.
#[derive(Debug, thiserror::Error)]
pub enum Miss {
    #[error("HTTP {0}")]
    Status(u16),
    #[error("could not download it")]
    Transport(#[source] ureq::Error),
    #[error("could not decode it")]
    Decode(#[source] image::ImageError),
    #[error("could not cache it")]
    Cache(#[source] StoreError),
    #[error("could not read the cached copy")]
    Read(#[source] io::Error),
    #[error("could not write it")]
    Write(#[source] AvatarError),
}

/// What became of the pictures, in the order they were asked for.
#[derive(Debug)]
pub struct Pictures {
    /// The served file (under the output directory) for each, if any.
    pub files: Vec<Option<String>>,
    /// Whether the atlas holds each one, at the tile of its position.
    pub in_atlas: Vec<bool>,
    pub atlas_size: (u32, u32),
    pub fetched: usize,
    pub misses: Vec<(String, Miss)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Entry {
    key: String,
    file: String,
}

/// Fetches (or finds in `cache`) every picture, writes each to `out` and
/// packs them all into `out/atlas.jpg`.
pub fn gather(
    wanted: &[Wanted<'_>],
    cache: &Path,
    out: &Path,
    workers: usize,
) -> Result<Pictures, AvatarError> {
    for dir in [cache, out] {
        std::fs::create_dir_all(dir).map_err(|source| AvatarError::Write {
            path: dir.to_owned(),
            source,
        })?;
    }
    let index_file = cache.join("index.json");
    let index: HashMap<String, Entry> = cards_store::load_json(&index_file)?;
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("opendal-contributor-cards")
        .build()
        .new_agent();

    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<Result<Done, Miss>>>> =
        Mutex::new((0..wanted.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(w) = wanted.get(i) else { break };
                    let result = one(&agent, *w, index.get(w.id), cache, out);
                    if let Ok(mut d) = done.lock()
                        && let Some(slot) = d.get_mut(i)
                    {
                        *slot = Some(result);
                    }
                }
            });
        }
    });
    let done = done
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let n = u32::try_from(wanted.len()).unwrap_or(u32::MAX);
    let rows = n.div_ceil(ATLAS_COLUMNS).max(1);
    let mut atlas = RgbImage::from_pixel(
        ATLAS_COLUMNS * ATLAS_TILE,
        rows * ATLAS_TILE,
        image::Rgb(GROUND),
    );
    let mut pictures = Pictures {
        files: Vec::with_capacity(wanted.len()),
        in_atlas: Vec::with_capacity(wanted.len()),
        atlas_size: atlas.dimensions(),
        fetched: 0,
        misses: Vec::new(),
    };
    let mut new_index = HashMap::new();
    for ((i, w), result) in wanted.iter().enumerate().zip(done) {
        match result {
            Some(Ok(d)) => {
                let tile = u32::try_from(i).unwrap_or(u32::MAX);
                image::imageops::replace(
                    &mut atlas,
                    &d.tile,
                    i64::from(tile % ATLAS_COLUMNS * ATLAS_TILE),
                    i64::from(tile / ATLAS_COLUMNS * ATLAS_TILE),
                );
                pictures.fetched += usize::from(d.fetched);
                pictures.files.push(Some(d.served));
                pictures.in_atlas.push(true);
                new_index.insert(w.id.to_owned(), d.entry);
            }
            Some(Err(miss)) => {
                pictures.misses.push((w.id.to_owned(), miss));
                pictures.files.push(None);
                pictures.in_atlas.push(false);
            }
            None => {
                pictures.files.push(None);
                pictures.in_atlas.push(false);
            }
        }
    }
    // keep entries of people not built this time (left out, say), so their
    // downloads stay cached
    for (id, e) in index {
        new_index.entry(id).or_insert(e);
    }
    cards_store::save_json(&index_file, &new_index)?;
    let path = out.join(ATLAS_FILE);
    write_jpeg(&path, &atlas)?;
    Ok(pictures)
}

struct Done {
    served: String,
    tile: RgbImage,
    entry: Entry,
    fetched: bool,
}

fn one(
    agent: &ureq::Agent,
    w: Wanted<'_>,
    known: Option<&Entry>,
    cache: &Path,
    out: &Path,
) -> Result<Done, Miss> {
    let src = format!(
        "{}{}s={FETCH_SIZE}",
        w.url,
        if w.url.contains('?') { '&' } else { '?' }
    );
    let key = sha1_smol::Sha1::from(src.as_bytes())
        .digest()
        .to_string()
        .get(..12)
        .unwrap_or_default()
        .to_owned();
    let cached = known.filter(|e| e.key == key && cache.join(&e.file).is_file());
    let (bytes, entry, fetched) = match cached {
        Some(e) => (
            std::fs::read(cache.join(&e.file)).map_err(Miss::Read)?,
            e.clone(),
            false,
        ),
        None => {
            let mut resp = agent.get(&src).call().map_err(Miss::Transport)?;
            let status = resp.status().as_u16();
            if status != 200 {
                return Err(Miss::Status(status));
            }
            let bytes = resp
                .body_mut()
                .with_config()
                .limit(DOWNLOAD_LIMIT)
                .read_to_vec()
                .map_err(Miss::Transport)?;
            let file = format!("{}.{}", w.id, kind(&bytes));
            cards_store::write_atomic(&cache.join(&file), &bytes).map_err(Miss::Cache)?;
            (bytes, Entry { key, file }, true)
        }
    };
    let square = square(image::load_from_memory(&bytes).map_err(Miss::Decode)?);
    let served = format!("{}.jpg", w.id);
    let big = flatten(&square.resize_exact(AVATAR_SIZE, AVATAR_SIZE, FilterType::Lanczos3));
    write_jpeg(&out.join(&served), &big).map_err(Miss::Write)?;
    let tile = flatten(&square.resize_exact(ATLAS_TILE, ATLAS_TILE, FilterType::Lanczos3));
    Ok(Done {
        served,
        tile,
        entry,
        fetched,
    })
}

/// The middle square of a picture.
fn square(im: DynamicImage) -> DynamicImage {
    let (w, h) = (im.width(), im.height());
    let k = w.min(h);
    if w == h {
        im
    } else {
        im.crop_imm((w - k) / 2, (h - k) / 2, k, k)
    }
}

/// Onto the card's ground, where the picture is transparent.
fn flatten(im: &DynamicImage) -> RgbImage {
    let rgba = im.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(p.0[3]);
        let mix = |c: u8, g: u8| {
            u8::try_from((u16::from(c) * a + u16::from(g) * (255 - a) + 127) / 255).unwrap_or(255)
        };
        *o = image::Rgb([
            mix(p.0[0], GROUND[0]),
            mix(p.0[1], GROUND[1]),
            mix(p.0[2], GROUND[2]),
        ]);
    }
    out
}

fn write_jpeg(path: &Path, im: &RgbImage) -> Result<(), AvatarError> {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
        .encode_image(im)
        .map_err(|source| AvatarError::Encode {
            path: path.to_owned(),
            source,
        })?;
    std::fs::write(path, bytes).map_err(|source| AvatarError::Write {
        path: path.to_owned(),
        source,
    })
}

/// A file extension from a picture's first bytes.
fn kind(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', ..] => "png",
        [0xff, 0xd8, ..] => "jpg",
        [b'R', b'I', b'F', b'F', ..] => "webp",
        [b'G', b'I', b'F', ..] => "gif",
        _ => "img",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_squares_and_flattens_onto_the_ground() {
        let wide = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            30,
            10,
            image::Rgba([255, 0, 0, 0]),
        ));
        let sq = square(wide);
        assert_eq!((sq.width(), sq.height()), (10, 10));
        let flat = flatten(&sq);
        assert_eq!(flat.get_pixel(0, 0).0, GROUND);
        assert_eq!(kind(&[0x89, b'P', b'N', b'G']), "png");
        assert_eq!(kind(b"GIF89a"), "gif");
    }

    #[test]
    fn packs_cached_pictures_without_the_network() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let (cache, out) = (dir.path().join("cache"), dir.path().join("out"));
        std::fs::create_dir_all(&cache).expect("creates");
        let mut png = Vec::new();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, image::Rgb([9, 99, 199])))
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encodes");
        std::fs::write(cache.join("a.png"), &png).expect("writes");
        let url = "https://avatars.invalid/a";
        let key = sha1_smol::Sha1::from(format!("{url}?s={FETCH_SIZE}").as_bytes())
            .digest()
            .to_string()[..12]
            .to_owned();
        let index = HashMap::from([(
            "a".to_owned(),
            Entry {
                key,
                file: "a.png".into(),
            },
        )]);
        cards_store::save_json(&cache.join("index.json"), &index).expect("writes");

        let p = gather(&[Wanted { id: "a", url }], &cache, &out, 2).expect("gathers");
        assert_eq!(p.files, vec![Some("a.jpg".to_owned())]);
        assert_eq!(p.fetched, 0);
        assert_eq!(p.atlas_size, (ATLAS_COLUMNS * ATLAS_TILE, ATLAS_TILE));
        assert!(out.join("a.jpg").is_file() && out.join(ATLAS_FILE).is_file());
    }
}
