//! The meshes, built once: the card as a thin slab with rounded corners,
//! the land that rises out of it, a bar for the release ring, the stars.

use cards_geom::{Rng, outline};

/// The card's thickness, in card widths.
pub const THICKNESS: f32 = 0.0085;
const ASPECT: f32 = 0.631;
const RADIUS: f32 = 0.032;

/// position (3), normal (3), uv (2), face (1: 0 front, 1 back, 2 side)
pub const CARD_STRIDE: usize = 9;

/// A slab: the front facing +Z, the back facing -Z (its texture reads
/// correctly from behind), and the rim between them.
pub fn card(per_corner: usize) -> (Vec<f32>, Vec<u16>) {
    let ring = outline(1.0, ASPECT, RADIUS, per_corner);
    let n = ring.len();
    let half = THICKNESS / 2.0;
    let mut v: Vec<f32> = Vec::with_capacity((2 * (n + 1) + 4 * n) * CARD_STRIDE);
    let mut idx: Vec<u16> = Vec::new();
    let uv = |x: f32, y: f32, back: bool| {
        let u = if back { 0.5 - x } else { x + 0.5 };
        [u, 0.5 - y / ASPECT]
    };
    for (face, z, nz) in [(0.0f32, half, 1.0f32), (1.0, -half, -1.0)] {
        let base = (v.len() / CARD_STRIDE) as u16;
        let back = face > 0.5;
        let c = uv(0.0, 0.0, back);
        v.extend_from_slice(&[0.0, 0.0, z, 0.0, 0.0, nz, c[0], c[1], face]);
        for p in &ring {
            let t = uv(p[0], p[1], back);
            v.extend_from_slice(&[p[0], p[1], z, 0.0, 0.0, nz, t[0], t[1], face]);
        }
        for i in 0..n {
            let (a, b) = (base + 1 + i as u16, base + 1 + ((i + 1) % n) as u16);
            if back {
                idx.extend_from_slice(&[base, b, a]);
            } else {
                idx.extend_from_slice(&[base, a, b]);
            }
        }
    }
    // the rim, with each point's normal pointing out from its corner
    let (hw, hh) = (0.5 - RADIUS, ASPECT / 2.0 - RADIUS);
    let centres = [[hw, hh], [-hw, hh], [-hw, -hh], [hw, -hh]];
    let per = n / 4;
    let base = (v.len() / CARD_STRIDE) as u16;
    for (i, p) in ring.iter().enumerate() {
        let c = centres
            .get((i / per.max(1)).min(3))
            .copied()
            .unwrap_or([0.0, 0.0]);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (nx, ny) = (dx / l, dy / l);
        let u = i as f32 / n as f32;
        v.extend_from_slice(&[p[0], p[1], half, nx, ny, 0.0, u, 0.0, 2.0]);
        v.extend_from_slice(&[p[0], p[1], -half, nx, ny, 0.0, u, 1.0, 2.0]);
    }
    for i in 0..n {
        let a = base + 2 * i as u16;
        let b = base + 2 * ((i + 1) % n) as u16;
        idx.extend_from_slice(&[a, a + 1, b, b, a + 1, b + 1]);
    }
    (v, idx)
}

/// The land: a grid over the card (u, v, 0), and its cut side along the
/// rounded outline (u, v, 1 at the land, 2 at the card) with the outward
/// normal. Stride 5: grid (3) and side normal (2).
pub fn terrain(cols: usize, rows: usize) -> (Vec<f32>, Vec<u16>) {
    let mut v = Vec::with_capacity((cols * rows + 400) * 5);
    let mut idx = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            v.extend_from_slice(&[
                i as f32 / (cols - 1) as f32,
                j as f32 / (rows - 1) as f32,
                0.0,
                0.0,
                0.0,
            ]);
        }
    }
    for j in 0..rows - 1 {
        for i in 0..cols - 1 {
            let a = (j * cols + i) as u16;
            let b = a + 1;
            let c = a + cols as u16;
            let d = c + 1;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let inset = 4.0 / 1000.0;
    let ring = outline(1.0 - 2.0 * inset, ASPECT - 2.0 * inset, RADIUS - 0.004, 10);
    let n = ring.len();
    // densify the straight edges so the side follows the land
    let mut pts: Vec<[f32; 2]> = Vec::new();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = ((len / 0.008).ceil() as usize).max(1);
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    let m = pts.len();
    let base = (v.len() / 5) as u16;
    for i in 0..m {
        let p = pts[i];
        let prev = pts[(i + m - 1) % m];
        let next = pts[(i + 1) % m];
        let (tx, ty) = (next[0] - prev[0], next[1] - prev[1]);
        let l = (tx * tx + ty * ty).sqrt().max(1e-6);
        let (nx, ny) = (ty / l, -tx / l);
        let (u, vv) = (p[0] + 0.5, 0.5 - p[1] / ASPECT);
        v.extend_from_slice(&[u, vv, 1.0, nx, ny]);
        v.extend_from_slice(&[u, vv, 2.0, nx, ny]);
    }
    for i in 0..m {
        let a = base + 2 * i as u16;
        let b = base + 2 * ((i + 1) % m) as u16;
        idx.extend_from_slice(&[a, a + 1, b, b, a + 1, b + 1]);
    }
    (v, idx)
}

/// A unit bar for the release ring: x across the ring (-0.5..0.5), y along
/// it (-0.5..0.5), z up (0..1). Stride 6: position, normal.
pub fn bar() -> (Vec<f32>, Vec<u16>) {
    let mut v = Vec::new();
    let mut idx = Vec::new();
    let faces: [([f32; 3], [[f32; 3]; 4]); 5] = [
        (
            [0.0, 0.0, 1.0],
            [
                [-0.5, -0.5, 1.0],
                [0.5, -0.5, 1.0],
                [0.5, 0.5, 1.0],
                [-0.5, 0.5, 1.0],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                [0.5, -0.5, 0.0],
                [0.5, 0.5, 0.0],
                [0.5, 0.5, 1.0],
                [0.5, -0.5, 1.0],
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [-0.5, 0.5, 0.0],
                [-0.5, -0.5, 0.0],
                [-0.5, -0.5, 1.0],
                [-0.5, 0.5, 1.0],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                [0.5, 0.5, 0.0],
                [-0.5, 0.5, 0.0],
                [-0.5, 0.5, 1.0],
                [0.5, 0.5, 1.0],
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [-0.5, -0.5, 0.0],
                [0.5, -0.5, 0.0],
                [0.5, -0.5, 1.0],
                [-0.5, -0.5, 1.0],
            ],
        ),
    ];
    for (n, quad) in faces {
        let base = (v.len() / 6) as u16;
        for p in quad {
            v.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (v, idx)
}

/// Stars on the sky sphere: direction (3), size (1), seeds (2).
pub fn stars(count: usize) -> Vec<f32> {
    let mut r = Rng::new("stars");
    let mut v = Vec::with_capacity(count * 6);
    for _ in 0..count {
        let z = r.next_f64() as f32 * 2.0 - 1.0;
        let a = r.next_f64() as f32 * std::f32::consts::TAU;
        let s = (1.0 - z * z).sqrt();
        let big = r.next_f64() as f32;
        let size = 0.8 + big.powi(9) * 4.0;
        v.extend_from_slice(&[
            s * a.cos(),
            z,
            s * a.sin(),
            size,
            r.next_f64() as f32,
            r.next_f64() as f32,
        ]);
    }
    v
}

/// The galaxy's dust: for each mote, where in the disk (radius share,
/// angle share), its height, size and colour seeds. The vertex shader
/// gathers them into the same arms the cards follow.
pub fn dust(count: usize) -> Vec<f32> {
    let mut r = Rng::new("dust");
    let mut v = Vec::with_capacity(count * 5);
    for _ in 0..count {
        let a = r.next_f64() as f32;
        let b = r.next_f64() as f32;
        // heights cluster at the plane: the sum of two uniforms
        let h = (r.next_f64() as f32 + r.next_f64() as f32) / 2.0;
        v.extend_from_slice(&[a, b, h, r.next_f64() as f32, r.next_f64() as f32]);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meshes_index_inside_themselves() {
        for (v, i, stride) in [
            {
                let (v, i) = card(8);
                (v, i, CARD_STRIDE)
            },
            {
                let (v, i) = terrain(40, 26);
                (v, i, 5)
            },
            {
                let (v, i) = bar();
                (v, i, 6)
            },
        ] {
            assert_eq!(v.len() % stride, 0);
            let n = v.len() / stride;
            assert!(i.iter().all(|&k| usize::from(k) < n));
            assert_eq!(i.len() % 3, 0);
        }
    }

    #[test]
    fn the_front_faces_the_viewer_on_plus_z() {
        let (v, i) = card(4);
        // the first triangle of the front is counter-clockwise seen from +z
        let p = |k: u16| {
            let o = usize::from(k) * CARD_STRIDE;
            (v[o], v[o + 1])
        };
        let (a, b, c) = (p(i[0]), p(i[1]), p(i[2]));
        let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        assert!(cross > 0.0);
    }
}
