//! A whole face, flattened into one picture: the body, the land and the
//! ink, as the browser's GPU draws them layer by layer. For pictures to take
//! away (a saved image, a link's preview).

use cards_geom::{H as GH, Heights, R as GR, W as GW, contours};
use cards_model::Card;

use crate::layout::{Env, back_over, front_over};
use crate::surface::{Rgba, Surface, palette as C};

const W: f32 = GW as f32;
const H: f32 = GH as f32;
const R: f32 = GR as f32;

/// How the land is drawn: its contour lines, traced once and kept.
pub struct Land {
    /// Segments for each level, in card units, lowest level first.
    levels: Vec<Vec<[f32; 4]>>,
}

/// How many contour levels a face shows.
pub const LEVELS: usize = 32;

impl Land {
    /// The contour lines of sampled heights.
    pub fn trace(heights: &Heights) -> Self {
        let (sx, sy) = (
            W / (heights.width - 1) as f32,
            H / (heights.height - 1) as f32,
        );
        let levels = contours(heights, LEVELS)
            .into_iter()
            .map(|segs| {
                segs.into_iter()
                    .map(|s| [s[0] * sx, s[1] * sy, s[2] * sx, s[3] * sy])
                    .collect()
            })
            .collect();
        Self { levels }
    }
}

/// Which way a face looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
}

/// How strongly the land shows at `x` (0-1 across the card): the front
/// keeps it clear of the type on the left, the back shows it from behind,
/// fainter.
fn fade(side: Side, x: f32) -> f32 {
    match side {
        Side::Front => {
            if x < 0.32 {
                x / 0.32 * 0.05
            } else if x < 0.62 {
                0.05 + (x - 0.32) / 0.3 * 0.95
            } else {
                1.0
            }
        }
        Side::Back => {
            let t = 1.0 - x;
            0.45 * if t < 0.55 {
                0.9 - t / 0.55 * 0.6
            } else {
                0.3 - (t - 0.55) / 0.45 * 0.2
            }
        }
    }
}

/// Paints one face, whole, at the surface's origin.
pub fn face<S: Surface>(s: &mut S, c: &Card, env: &Env<'_, S::Image>, land: &Land, side: Side) {
    s.save();
    s.clip_rrect(0.0, 0.0, W, H, R);

    // the body: the dark ink ramp lit a little from above
    s.fill_linear(
        [0.0, 0.0, W, H],
        [0.0, 0.0],
        [W * 0.6, H],
        &[(0.0, C::SURFACE2), (0.55, C::SURFACE), (1.0, C::BG)],
    );
    // the blueprint grid, washed out from the top right, in short pieces
    let wash = |x: f32, y: f32| {
        let d = ((x - W * 0.7).powi(2) + y * y).sqrt() / (W * 0.95);
        (1.0 - d / 0.72).clamp(0.0, 1.0)
    };
    let mut by_alpha: Vec<Vec<[f32; 4]>> = vec![Vec::new(); 16];
    let step = 22.0;
    let mut gx = 0.0;
    while gx <= W {
        let mut y = 0.0;
        while y < H {
            let a = wash(gx, y + step / 2.0);
            if let Some(bucket) = by_alpha.get_mut((a * 15.99) as usize).filter(|_| a > 0.02) {
                bucket.push([gx + 0.5, y, gx + 0.5, (y + step).min(H)]);
            }
            y += step;
        }
        gx += 44.0;
    }
    let mut gy = 0.0;
    while gy <= H {
        let mut x = 0.0;
        while x < W {
            let a = wash(x + step / 2.0, gy);
            if let Some(bucket) = by_alpha.get_mut((a * 15.99) as usize).filter(|_| a > 0.02) {
                bucket.push([x, gy + 0.5, (x + step).min(W), gy + 0.5]);
            }
            x += step;
        }
        gy += 44.0;
    }
    for (k, segs) in by_alpha.iter().enumerate() {
        let a = (k as f32 + 0.5) / 16.0;
        s.stroke_segments(segs, 1.0, Rgba::hex(0xffffff).alpha(0.05 * a));
    }
    // falling off towards the edges
    s.fill_radial(
        [0.0, 0.0, W, H],
        [W * 0.5, H * 0.47],
        H * 0.3,
        W * 0.75,
        &[
            (0.0, Rgba::hex(0).alpha(0.0)),
            (1.0, Rgba::hex(0).alpha(0.32)),
        ],
    );

    // the land, in vertical strips so its fade follows x
    const STRIPS: usize = 16;
    for (l, segs) in land.levels.iter().enumerate() {
        let lift = (l + 1) as f32 / LEVELS as f32;
        let major = (l + 1) % 5 == 0;
        let base = if major {
            0.12 + 0.07 * lift
        } else {
            0.04 + 0.035 * lift
        };
        let mut strips: Vec<Vec<[f32; 4]>> = vec![Vec::new(); STRIPS];
        for seg in segs {
            let seg = match side {
                Side::Front => *seg,
                Side::Back => [W - seg[0], seg[1], W - seg[2], seg[3]],
            };
            let mid = (seg[0] + seg[2]) / 2.0 / W;
            if let Some(strip) = strips.get_mut(((mid * STRIPS as f32) as usize).min(STRIPS - 1)) {
                strip.push(seg);
            }
        }
        for (k, strip) in strips.iter().enumerate() {
            let a = base * fade(side, (k as f32 + 0.5) / STRIPS as f32);
            if a > 0.004 && !strip.is_empty() {
                s.stroke_segments(strip, if major { 1.1 } else { 0.8 }, C::FG.alpha(a));
            }
        }
    }
    s.restore();

    // the ink, then a fine bevel at the edge
    match side {
        Side::Front => front_over(s, None, None, c, env, false),
        Side::Back => back_over(s, None, None, c, env, false),
    }
    s.stroke_rrect(
        1.0,
        1.0,
        W - 2.0,
        H - 2.0,
        R - 1.0,
        1.5,
        C::STRONG.alpha(0.07),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_keeps_the_land_off_the_type() {
        assert!(fade(Side::Front, 0.1) < 0.05);
        assert!((fade(Side::Front, 0.8) - 1.0).abs() < 1e-6);
        // the back sees the land from behind: it rises on the right
        assert!(fade(Side::Back, 0.9) > fade(Side::Back, 0.1));
        let land = Land::trace(&cards_geom::Terrain::new("x", &[("s3", 3)]).sample(40, 26));
        assert_eq!(land.levels.len(), LEVELS - 1);
        assert!(
            land.levels
                .iter()
                .flatten()
                .all(|s| s.iter().all(|v| v.is_finite()))
        );
    }
}
