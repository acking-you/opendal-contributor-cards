//! Cards painted on the CPU, for the pictures a link to a card previews
//! with. The same layout code as in the browser ([`cards_paint`]) draws onto
//! a [`tiny_skia`] pixmap, with type set by [`fontdue`] in fonts that ship
//! with this crate (Inter and JetBrains Mono, both under the SIL Open Font
//! License, `fonts/`).

mod surface;

use cards_geom::Terrain;
use cards_model::display::thousands;
use cards_model::{Card, World};
use cards_paint::{Env, Face, Font, Land, Side, Surface};
use tiny_skia::{
    Color, GradientStop, Paint, PathBuilder, Pixmap, Point, RadialGradient, Rect, Shader,
    SpreadMode, Transform,
};

pub use surface::{Fonts, Picture, Raster};

/// A preview's size, as link previews want it.
pub const PREVIEW: (u32, u32) = (1200, 630);

/// Bumped whenever the pictures would come out differently from the same
/// card, so cached ones are redrawn.
pub const RENDER_VERSION: u32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum RasterError {
    #[error("a {0}×{1} picture is too large or empty")]
    Size(u32, u32),
    #[error("could not encode the picture")]
    Encode(#[source] image::ImageError),
}

pub use cards_paint::summits_of;

/// A card's front on the dark ground, lit in the colour of its title:
/// the picture a link to the card previews with, as a JPEG.
pub fn preview(
    fonts: &Fonts,
    world: &World,
    c: &Card,
    face: Option<&Picture>,
) -> Result<Vec<u8>, RasterError> {
    let (w, h) = PREVIEW;
    let mut pixmap = Pixmap::new(w, h).ok_or(RasterError::Size(w, h))?;
    let (wf, hf) = (w as f32, h as f32);
    ground(&mut pixmap, role_of(world, c));
    // the card, a little smaller than the picture
    let k = 0.88 * hf / cards_model::CARD_H;
    let (cw, ch) = (cards_model::CARD_W * k, cards_model::CARD_H * k);
    card_at(
        &mut pixmap,
        fonts,
        world,
        c,
        face,
        (wf - cw) / 2.0,
        (hf - ch) / 2.0 - 4.0,
        k,
    );
    jpeg(&pixmap)
}

/// The picture the whole site previews with: the words of its front page
/// beside the first card.
pub fn site_preview(
    fonts: &Fonts,
    world: &World,
    title: (&str, &str),
    first: &Card,
    face: Option<&Picture>,
) -> Result<Vec<u8>, RasterError> {
    let (w, h) = PREVIEW;
    let mut pixmap = Pixmap::new(w, h).ok_or(RasterError::Size(w, h))?;
    let (wf, hf) = (w as f32, h as f32);
    ground(&mut pixmap, [133, 169, 255]);
    let k = 0.56 * wf / cards_model::CARD_W;
    let ch = cards_model::CARD_H * k;
    card_at(
        &mut pixmap,
        fonts,
        world,
        first,
        face,
        wf * 0.405,
        (hf - ch) / 2.0 + 10.0,
        k,
    );

    let mut r = Raster::new(&mut pixmap, fonts, Transform::identity());
    let pal = cards_paint::palette::ACCENT;
    r.fill_rect(64.0, 150.0, 24.0, 8.0, pal);
    r.set_font(Font::mono(500, 13.0));
    let eyebrow = format!("{} · CONTRIBUTORS", world.site.name.to_uppercase());
    r.fill_text(
        &eyebrow,
        100.0,
        159.0,
        1.6,
        cards_paint::palette::MUTED,
        false,
    );
    r.set_font(Font::sans(700, 56.0));
    r.fill_text(
        title.0,
        62.0,
        240.0,
        -1.4,
        cards_paint::palette::STRONG,
        false,
    );
    r.fill_text(title.1, 62.0, 304.0, -1.4, pal, false);
    let t = world.totals;
    let mut x = 64.0;
    for (n, label) in [
        (t.people, "Contributors"),
        (t.commits, "Commits"),
        (t.releases, "Releases"),
    ] {
        r.set_font(Font::mono(600, 26.0));
        let v = thousands(n);
        let vw = r.measure(&v, 0.0);
        r.fill_text(&v, x, 400.0, 0.0, cards_paint::palette::STRONG, false);
        r.set_font(Font::sans(400, 15.0));
        r.fill_text(label, x, 428.0, 0.0, cards_paint::palette::SUBTLE, false);
        x += vw.max(96.0) + 34.0;
    }
    r.set_font(Font::mono(500, 14.0));
    r.fill_text(
        "A 3D world of everyone who built it",
        64.0,
        500.0,
        0.0,
        cards_paint::palette::MUTED,
        false,
    );
    drop(r);
    jpeg(&pixmap)
}

fn role_of(world: &World, c: &Card) -> [u8; 3] {
    match c.role {
        cards_model::Role::Polymath => [133, 169, 255],
        role => world.facet(role).map_or([133, 169, 255], |f| f.color),
    }
}

/// The dark ground, a glow in the card's colour, and one in the project's.
fn ground(pixmap: &mut Pixmap, role: [u8; 3]) {
    pixmap.fill(Color::from_rgba8(6, 8, 11, 255));
    let (wf, hf) = (pixmap.width() as f32, pixmap.height() as f32);
    let glow = |p: &mut Pixmap, cx: f32, cy: f32, r: f32, a: f32, rgb: [u8; 3]| {
        let stops = vec![
            GradientStop::new(
                0.0,
                Color::from_rgba8(rgb[0], rgb[1], rgb[2], (a * 255.0) as u8),
            ),
            GradientStop::new(1.0, Color::from_rgba8(rgb[0], rgb[1], rgb[2], 0)),
        ];
        if let (Some(shader), Some(rect)) = (
            RadialGradient::new(
                Point::from_xy(cx, cy),
                0.0,
                Point::from_xy(cx, cy),
                r,
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ),
            Rect::from_xywh(0.0, 0.0, wf, hf),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            p.fill_rect(rect, &paint, Transform::identity(), None);
        }
    };
    glow(pixmap, wf * 0.55, hf * 0.58, wf * 0.55, 0.2, role);
    glow(pixmap, wf * 0.8, hf * 0.1, wf * 0.42, 0.12, [44, 99, 245]);
}

/// A card's front with its shadow, `k` pixels to the unit, at (ox, oy).
#[expect(
    clippy::too_many_arguments,
    reason = "a card, where it goes and at what size"
)]
fn card_at(
    pixmap: &mut Pixmap,
    fonts: &Fonts,
    world: &World,
    c: &Card,
    face: Option<&Picture>,
    ox: f32,
    oy: f32,
    k: f32,
) {
    let (cw, ch) = (cards_model::CARD_W * k, cards_model::CARD_H * k);
    // a soft shadow: rounded rectangles spreading out, each a little more
    for i in (0..12).rev() {
        let spread = i as f32 * 3.0;
        let mut pb = PathBuilder::new();
        let (x, y, w, h, r) = (
            ox - spread,
            oy + 18.0 - spread * 0.4,
            cw + 2.0 * spread,
            ch + 2.0 * spread,
            32.0 * k + spread,
        );
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        if let Some(path) = pb.finish() {
            let paint = Paint {
                shader: Shader::SolidColor(
                    Color::from_rgba(0.0, 0.0, 0.0, 0.06).unwrap_or(Color::BLACK),
                ),
                anti_alias: true,
                ..Paint::default()
            };
            pixmap.fill_path(
                &path,
                &paint,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    let terrain = Terrain::new(c.id.as_str(), &summits_of(world, c));
    let land = Land::trace(&terrain.sample(144, 91));
    // a name the fonts cannot set is shown by its login instead
    let named;
    let c = if fonts.covers(&c.name) {
        c
    } else {
        named = Card {
            name: c.login.clone(),
            ..c.clone()
        };
        &named
    };
    let mut raster = Raster::new(pixmap, fonts, Transform::from_row(k, 0.0, 0.0, k, ox, oy));
    let env = Env {
        world,
        peaks: &terrain.peaks,
        face: face.map(|p| Face {
            image: p,
            src: [0.0, 0.0, p.width() as f32, p.height() as f32],
        }),
    };
    cards_paint::face(&mut raster, c, &env, &land, Side::Front);
}

fn jpeg(pixmap: &Pixmap) -> Result<Vec<u8>, RasterError> {
    let (w, h) = (pixmap.width(), pixmap.height());
    let rgb = image::RgbImage::from_fn(w, h, |x, y| {
        let p = pixmap
            .pixel(x, y)
            .map(|p| p.demultiply())
            .unwrap_or(tiny_skia::ColorU8::from_rgba(0, 0, 0, 255));
        image::Rgb([p.red(), p.green(), p.blue()])
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&rgb)
        .map_err(RasterError::Encode)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use cards_model::{Card, CardId, Facet, Line, Release, Role, Shipped, Site, Totals, World};

    use super::*;

    fn world() -> World {
        let facet = |k: &str, role: &str| Facet {
            key: k.into(),
            label: k.into(),
            role: role.into(),
            color: [133, 169, 255],
        };
        let card = |no: u32, name: &str| Card {
            id: CardId::new(format!("c{no}")).expect("a valid id"),
            login: format!("c{no}"),
            github: true,
            name: name.into(),
            no,
            role: Role::Area(0),
            commits: 12,
            reviews: 3,
            issues: 0,
            discussions: 0,
            since: 1_643_718_896,
            since_release: Some(Shipped::In(0)),
            last: 1_700_000_000,
            releases: vec![0, 1],
            areas: vec![(0, 12)],
            places: vec![("s3".into(), 9), ("gcs".into(), 3)],
            avatar: None,
            latest: vec![Line {
                shipped: Shipped::Next,
                scope: "services/s3".into(),
                place: "s3".into(),
                kind: "feat".into(),
                subject: "support conditional writes".into(),
                pr: Some(1),
                area: 0,
                breaking: false,
                hash: "0123456789".into(),
                at: 1_700_000_000,
            }],
            latest_acts: vec![],
        };
        World {
            format: cards_model::FORMAT,
            site: Site {
                name: "Apache OpenDAL".into(),
                short: "OpenDAL".into(),
                github: "https://github.com/apache/opendal".into(),
                website: "https://opendal.apache.org".into(),
                removal: String::new(),
                official: false,
                areas: vec![facet("service", "Storage Cartographer")],
                kinds: vec![
                    facet("review", "Reviewer"),
                    facet("issue", "Pathfinder"),
                    facet("discussion", "Guide"),
                ],
                polymath: facet("polymath", "All-Layer Polymath"),
            },
            releases: vec![
                Release {
                    tag: "v0.1.0".into(),
                    at: 1_643_718_896,
                },
                Release {
                    tag: "v0.2.0".into(),
                    at: 1_650_000_000,
                },
            ],
            totals: Totals {
                people: 2,
                commits: 24,
                releases: 2,
                ..Totals::default()
            },
            cards: vec![card(1, "Someone"), card(2, "张三")],
        }
    }

    #[test]
    fn draws_previews_link_cards_can_show() {
        let fonts = Fonts::bundled();
        let world = world();
        assert!(fonts.covers("Xuanwo Ondřej Pražák"));
        assert!(
            !fonts.covers("张三"),
            "no CJK in the bundled fonts: such names fall back to the login"
        );
        for c in &world.cards {
            let jpeg = preview(&fonts, &world, c, None).expect("draws");
            let im = image::load_from_memory(&jpeg).expect("decodes");
            assert_eq!((im.width(), im.height()), PREVIEW);
            // something was drawn on the dark ground: the card's type is light
            let bright = im
                .to_rgb8()
                .pixels()
                .filter(|p| p.0.iter().all(|&v| v > 200))
                .count();
            assert!(bright > 500, "{bright}");
        }
        let site = site_preview(
            &fonts,
            &world,
            ("One Layer,", "Many Hands."),
            &world.cards[0],
            None,
        )
        .expect("draws");
        assert!(image::load_from_memory(&site).is_ok());
    }
}
