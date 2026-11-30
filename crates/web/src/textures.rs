//! What the cards are textured with, and the jobs that make it:
//!
//! - the avatar atlas, as served;
//! - everyone's land, computed here, a few cards a frame, into one
//!   half-float atlas whose contour lines the GPU draws at any distance;
//! - a sheet of digits for numbers read from afar;
//! - who is in which release, one byte per person per release;
//! - a small cache of fully painted fronts for the cards nearest the eye;
//! - the card in focus, painted at the screen's resolution.

use cards_geom::Terrain;
use cards_gl::{Context as GL, Filter, Gl, Texture};
use cards_model::{ATLAS_COLUMNS, ATLAS_TILE, Card, World};
use cards_paint::{Env, Face, Spot};
use web_sys::HtmlImageElement;

use crate::canvas2d::{Canvas2d, MONO, Source};
use crate::error::WebError;

/// The land of a card seen from afar, in texels.
const LAND: (usize, usize) = (64, 40);
const LAND_COLUMNS: usize = 32;

pub use cards_paint::terrain_of;

pub struct Atlases {
    pub avatars: Texture,
    pub avatar_grid: [f32; 2],
    pub heights: Texture,
    pub height_grid: [f32; 4],
    pub height_size: [f32; 2],
    pub digits: Texture,
    pub releases: Texture,
    land_next: usize,
}

impl Atlases {
    pub fn new(gl: &Gl, world: &World, avatars: &HtmlImageElement) -> Result<Self, WebError> {
        let g = &gl.gl;
        let n = world.cards.len().max(1);
        let avatars_tex = Texture::from_image(g, avatars, false, Filter::Mipmap)?;
        avatars_tex.anisotropy(g, &gl.caps, 4.0);
        let rows = n.div_ceil(ATLAS_COLUMNS as usize).max(1);
        let avatar_grid = [
            ATLAS_COLUMNS as f32,
            (avatars.natural_height() / ATLAS_TILE).max(rows as u32) as f32,
        ];

        let land_rows = n.div_ceil(LAND_COLUMNS);
        let (tw, th) = (LAND.0 + 2, LAND.1 + 2);
        let (aw, ah) = ((LAND_COLUMNS * tw) as i32, (land_rows * th) as i32);
        let heights = Texture::empty(g, GL::R16F, aw, ah, Filter::Linear)?;
        // nothing computed yet reads as "no land"
        heights.put_red_f32(g, 0, 0, aw, ah, &vec![-1.0; (aw * ah) as usize])?;

        let digits = digit_sheet(gl)?;

        let r = world.releases.len().max(1);
        let mut bytes = vec![0u8; r * n];
        for (y, c) in world.cards.iter().enumerate() {
            let first = c.releases.first().copied();
            for &rel in &c.releases {
                if let Some(b) = bytes.get_mut(y * r + usize::from(rel)) {
                    *b = if Some(rel) == first { 255 } else { 160 };
                }
            }
        }
        let releases = Texture::empty(g, GL::R8, r as i32, n as i32, Filter::Nearest)?;
        releases.put_red_u8(g, 0, 0, r as i32, n as i32, &bytes)?;

        Ok(Self {
            avatars: avatars_tex,
            avatar_grid,
            heights,
            height_grid: [LAND_COLUMNS as f32, LAND.0 as f32, LAND.1 as f32, 0.0],
            height_size: [aw as f32, ah as f32],
            digits,
            releases,
            land_next: 0,
        })
    }

    /// Whether everyone's land is in.
    pub fn lands_done(&self, world: &World) -> bool {
        self.land_next >= world.cards.len()
    }

    /// Computes lands until `budget_ms` has passed.
    pub fn grow_lands(&mut self, gl: &GL, world: &World, budget_ms: f64) -> Result<(), WebError> {
        let start = crate::dom::now();
        let (tw, th) = (LAND.0 + 2, LAND.1 + 2);
        let mut tile = vec![0f32; tw * th];
        while let Some(c) = world.cards.get(self.land_next) {
            let land = terrain_of(world, c).sample(LAND.0, LAND.1);
            // a one-texel border copied from the edge, so filtering never
            // reads a neighbour's land
            for y in 0..th {
                for x in 0..tw {
                    let sx = x.saturating_sub(1).min(LAND.0 - 1);
                    let sy = y.saturating_sub(1).min(LAND.1 - 1);
                    if let (Some(t), Some(v)) =
                        (tile.get_mut(y * tw + x), land.values.get(sy * LAND.0 + sx))
                    {
                        *t = *v;
                    }
                }
            }
            let k = self.land_next;
            let (cx, cy) = ((k % LAND_COLUMNS) * tw, (k / LAND_COLUMNS) * th);
            self.heights
                .put_red_f32(gl, cx as i32, cy as i32, tw as i32, th as i32, &tile)?;
            self.land_next += 1;
            if crate::dom::now() - start > budget_ms {
                break;
            }
        }
        Ok(())
    }
}

/// Ten digits, set once in the system's monospace, for numbers seen from
/// afar.
fn digit_sheet(gl: &Gl) -> Result<Texture, WebError> {
    let (cw, ch) = (52.0, 84.0);
    let sheet = Canvas2d::new(520, 520.0, 84.0)?;
    let ctx = sheet.ctx();
    ctx.set_font(&format!("600 72px {MONO}"));
    ctx.set_text_align("center");
    ctx.set_fill_style_str("#ffffff");
    for d in 0..10 {
        let _ = ctx.fill_text(&d.to_string(), cw * f64::from(d) + cw / 2.0, ch * 0.8);
    }
    let t = Texture::empty(&gl.gl, GL::RGBA8, 520, 84, Filter::Mipmap)?;
    t.put_canvas(&gl.gl, &sheet.canvas, 0, 0)?;
    t.mipmap(&gl.gl);
    Ok(t)
}

/// Fully painted fronts for the cards nearest the eye, in an array texture.
pub struct NearCache {
    pub texture: Texture,
    canvas: Canvas2d,
    /// The card in each slot.
    slots: Vec<Option<usize>>,
    /// When each slot was last wanted.
    used: Vec<f64>,
    /// Each card's slot, and how far it has faded in.
    pub of_card: Vec<(i32, f32)>,
}

pub const NEAR_W: u32 = 640;

impl NearCache {
    pub fn new(gl: &Gl, cards: usize, slots: usize) -> Result<Self, WebError> {
        let canvas = Canvas2d::new(NEAR_W, 1000.0, 631.0)?;
        let (w, h) = (canvas.canvas.width() as i32, canvas.canvas.height() as i32);
        let texture = Texture::empty_array(&gl.gl, GL::RGBA8, w, h, slots as i32, Filter::Linear)?;
        Ok(Self {
            texture,
            canvas,
            slots: vec![None; slots],
            used: vec![0.0; slots],
            of_card: vec![(-1, 0.0); cards],
        })
    }

    /// Keeps the `wanted` cards (nearest first) painted, painting at most
    /// `per_frame` new ones, and fades cards in and out.
    pub fn update(
        &mut self,
        gl: &GL,
        world: &World,
        atlas: &HtmlImageElement,
        wanted: &[usize],
        per_frame: usize,
        dt: f32,
    ) {
        let now = crate::dom::now();
        let mut painted = 0;
        for &card in wanted.iter().take(self.slots.len()) {
            if let Some(slot) = self.slots.iter().position(|s| *s == Some(card)) {
                if let Some(u) = self.used.get_mut(slot) {
                    *u = now;
                }
                continue;
            }
            if painted >= per_frame {
                continue;
            }
            // the slot wanted longest ago
            let Some(slot) =
                (0..self.slots.len()).min_by(|&a, &b| self.used[a].total_cmp(&self.used[b]))
            else {
                break;
            };
            if let Some(Some(old)) = self.slots.get(slot)
                && let Some(o) = self.of_card.get_mut(*old)
            {
                *o = (-1, 0.0);
            }
            let Some(c) = world.cards.get(card) else {
                continue;
            };
            paint_front(&mut self.canvas, None, None, world, c, atlas, None);
            if self
                .texture
                .put_canvas_layer(gl, &self.canvas.canvas, slot as i32)
                .is_ok()
            {
                self.slots[slot] = Some(card);
                self.used[slot] = now;
                if let Some(o) = self.of_card.get_mut(card) {
                    *o = (slot as i32, 0.0);
                }
                painted += 1;
            }
        }
        for (card, entry) in self.of_card.iter_mut().enumerate() {
            if entry.0 < 0 {
                continue;
            }
            let wanted_now = wanted.contains(&card);
            let goal = if wanted_now { 1.0 } else { 0.0 };
            entry.1 += (goal - entry.1) * (1.0 - (-8.0 * dt).exp());
        }
    }
}

/// Paints a card's front ink (and mask) with its picture: the big one when
/// given, else its tile of the atlas; where its parts went, into `spots`.
pub fn paint_front(
    ink: &mut Canvas2d,
    mask: Option<&mut Canvas2d>,
    spots: Option<&mut Vec<Spot>>,
    world: &World,
    c: &Card,
    atlas: &HtmlImageElement,
    big: Option<&HtmlImageElement>,
) {
    let land = terrain_of(world, c);
    let source;
    let face = match (big, &c.avatar) {
        (Some(im), _) => {
            source = Source::Image(im.clone());
            Some(Face {
                image: &source,
                src: [
                    0.0,
                    0.0,
                    im.natural_width() as f32,
                    im.natural_height() as f32,
                ],
            })
        }
        (None, Some(a)) => {
            source = Source::Image(atlas.clone());
            let t = ATLAS_TILE as f32;
            let (x, y) = (
                (a.tile % ATLAS_COLUMNS) as f32 * t,
                (a.tile / ATLAS_COLUMNS) as f32 * t,
            );
            Some(Face {
                image: &source,
                src: [x, y, t, t],
            })
        }
        (None, None) => None,
    };
    let env = Env {
        world,
        peaks: &land.peaks,
        face,
    };
    cards_paint::front(ink, mask, spots, c, &env);
}

pub fn paint_back(
    ink: &mut Canvas2d,
    mask: Option<&mut Canvas2d>,
    spots: Option<&mut Vec<Spot>>,
    world: &World,
    c: &Card,
) {
    let env: Env<'_, Source> = Env {
        world,
        peaks: &[],
        face: None,
    };
    cards_paint::back(ink, mask, spots, c, &env);
}

/// The card in focus, painted at the screen's resolution.
pub struct HeroTextures {
    pub card: usize,
    pub ink: Texture,
    pub ink_back: Texture,
    pub mask: Texture,
    pub mask_back: Texture,
    pub height: Texture,
    /// The land, for labelling its summits.
    pub land: Terrain,
    pub lo_hi: (f64, f64),
    /// The parts of both faces the reader can point at, the back's marked
    /// true.
    pub spots: Vec<(bool, Spot)>,
}

pub const HERO_LAND: (usize, usize) = (448, 283);

impl HeroTextures {
    pub fn paint(
        gl: &Gl,
        world: &World,
        card: usize,
        width: u32,
        atlas: &HtmlImageElement,
        big: Option<&HtmlImageElement>,
    ) -> Result<Self, WebError> {
        let g = &gl.gl;
        let c = world
            .cards
            .get(card)
            .ok_or(WebError::Missing("that card"))?;
        let mut ink = Canvas2d::new(width, 1000.0, 631.0)?;
        let mut mask = Canvas2d::new(width, 1000.0, 631.0)?;
        let (w, h) = (ink.canvas.width() as i32, ink.canvas.height() as i32);
        let upload = |canvas: &Canvas2d| -> Result<Texture, WebError> {
            let t = Texture::empty(g, GL::RGBA8, w, h, Filter::Mipmap)?;
            t.put_canvas(g, &canvas.canvas, 0, 0)?;
            t.mipmap(g);
            t.anisotropy(g, &gl.caps, 8.0);
            Ok(t)
        };
        let (mut front, mut back) = (Vec::new(), Vec::new());
        paint_front(
            &mut ink,
            Some(&mut mask),
            Some(&mut front),
            world,
            c,
            atlas,
            big,
        );
        let (ink_t, mask_t) = (upload(&ink)?, upload(&mask)?);
        paint_back(&mut ink, Some(&mut mask), Some(&mut back), world, c);
        let (ink_b, mask_b) = (upload(&ink)?, upload(&mask)?);
        let spots = front
            .into_iter()
            .map(|s| (false, s))
            .chain(back.into_iter().map(|s| (true, s)))
            .collect();

        let land = terrain_of(world, c);
        let heights = land.sample(HERO_LAND.0, HERO_LAND.1);
        let height = Texture::empty(
            g,
            GL::R16F,
            HERO_LAND.0 as i32,
            HERO_LAND.1 as i32,
            Filter::Linear,
        )?;
        height.put_red_f32(
            g,
            0,
            0,
            HERO_LAND.0 as i32,
            HERO_LAND.1 as i32,
            &heights.values,
        )?;
        let lo_hi = (f64::from(heights.lo), f64::from(heights.hi));
        Ok(Self {
            card,
            ink: ink_t,
            ink_back: ink_b,
            mask: mask_t,
            mask_back: mask_b,
            height,
            land,
            lo_hi,
            spots,
        })
    }

    pub fn delete(self, gl: &GL) {
        for t in [
            self.ink,
            self.ink_back,
            self.mask,
            self.mask_back,
            self.height,
        ] {
            t.delete(gl);
        }
    }
}
