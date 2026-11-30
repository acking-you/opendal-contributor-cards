use crate::{H, Rng, W};

const G: usize = 24;

/// A summit named after a place someone worked on, with the number of
/// changes they landed there; or an unnamed hill.
#[derive(Debug, Clone, PartialEq)]
pub struct Peak {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub h: f64,
    pub s: f64,
    pub name: Option<String>,
    pub n: u32,
}

/// Someone's land: a height for every point of the card, in card units.
#[derive(Debug, Clone)]
pub struct Terrain {
    lattice: [f64; G * G],
    ox: f64,
    oy: f64,
    pub peaks: Vec<Peak>,
}

/// Heights sampled on a grid, scaled to `[0, 1]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Heights {
    pub width: usize,
    pub height: usize,
    /// Row by row from the card's top edge.
    pub values: Vec<f32>,
    /// The lowest and highest raw heights, which 0 and 1 stand for.
    pub lo: f32,
    pub hi: f32,
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

impl Terrain {
    /// The land for card `id`, with summits for `places` (most worked on
    /// first; only the first three rise).
    pub fn new(id: &str, places: &[(&str, u32)]) -> Self {
        let mut rand = Rng::new(&format!("terrain/{id}"));
        let mut lattice = [0.0; G * G];
        for v in &mut lattice {
            *v = rand.next_f64();
        }
        let ox = rand.next_f64() * 50.0;
        let oy = rand.next_f64() * 50.0;
        let mut t = Self {
            lattice,
            ox,
            oy,
            peaks: Vec::new(),
        };

        let places = places.get(..places.len().min(3)).unwrap_or_default();
        let top = places.first().map_or(1.0, |p| f64::from(p.1.max(1)));
        for k in 0..places.len().max(2) {
            let mut best: Option<(f64, f64, f64)> = None;
            for _ in 0..40 {
                let px = W * (0.54 + rand.next_f64() * 0.36);
                let py = H * (0.22 + rand.next_f64() * 0.38);
                let clear = t
                    .peaks
                    .iter()
                    .map(|p| (p.x - px).hypot((p.y - py) * 1.3))
                    .fold(f64::INFINITY, f64::min);
                if best.is_none_or(|b| clear > b.2) {
                    best = Some((px, py, clear));
                }
                if clear > 190.0 {
                    break;
                }
            }
            let (x, y, _) = best.unwrap_or((W * 0.7, H * 0.4, 0.0));
            let place = places.get(k);
            let weight = match place {
                Some(p) => 0.5 + 0.5 * (f64::from(p.1) / top).sqrt(),
                None => 0.3 + rand.next_f64() * 0.2,
            };
            let r = 58.0 + 52.0 * weight + rand.next_f64() * 20.0;
            let s = 0.75 + rand.next_f64() * 0.5;
            t.peaks.push(Peak {
                x,
                y,
                r,
                h: 0.5 * weight + 0.24,
                s,
                name: place.map(|p| p.0.to_owned()),
                n: place.map_or(0, |p| p.1),
            });
        }
        t.climb();
        t
    }

    fn lat(&self, i: i64, j: i64) -> f64 {
        let g = G as i64;
        let at = j.rem_euclid(g) * g + i.rem_euclid(g);
        self.lattice
            .get(usize::try_from(at).unwrap_or(0))
            .copied()
            .unwrap_or(0.0)
    }

    fn noise(&self, u: f64, v: f64) -> f64 {
        let (i, j) = (u.floor(), v.floor());
        let (fu, fv) = (smooth(u - i), smooth(v - j));
        let (i, j) = (i as i64, j as i64);
        let a = self.lat(i, j);
        let b = self.lat(i + 1, j);
        let c = self.lat(i, j + 1);
        let d = self.lat(i + 1, j + 1);
        a + (b - a) * fu + (c - a) * fv + (a - b - c + d) * fu * fv
    }

    fn fbm(&self, x: f64, y: f64) -> f64 {
        let (ox, oy) = (self.ox, self.oy);
        let wx = x + 90.0 * (self.noise(ox + 7.0 + x * 1.3 / W, oy + y * 1.3 / W) - 0.5);
        let wy = y + 90.0 * (self.noise(ox + y * 1.3 / W, oy + 11.0 + x * 1.3 / W) - 0.5);
        let (mut s, mut amp, mut f) = (0.0, 0.5, 3.4 / W);
        for _ in 0..5 {
            s += amp * self.noise(ox + wx * f, oy + wy * f);
            f *= 2.07;
            amp *= 0.48;
        }
        s
    }

    /// The height at a point of the card, in card units.
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let mut v = self.fbm(x, y) * 0.62;
        for p in &self.peaks {
            let d2 = ((x - p.x).powi(2) / p.s + (y - p.y).powi(2) * p.s * 1.1) / (p.r * p.r);
            v += p.h * (-d2).exp();
        }
        v + 0.05 * (x / W)
    }

    /// Moves each summit from where it was meant to be to the highest point
    /// near it, but not so far it walks onto another's.
    fn climb(&mut self) {
        const STEPS: [(f64, f64); 8] = [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (1.0, 1.0),
            (-1.0, -1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
        ];
        for k in 0..self.peaks.len() {
            let Some(p) = self.peaks.get(k) else { continue };
            let (px, py, reach) = (p.x, p.y, p.r * 0.5);
            let (mut x, mut y) = (px, py);
            let mut z = self.at(x, y);
            let mut step = 6.0;
            while step >= 0.5 {
                let mut moved = true;
                let mut guard = 0;
                while moved && guard < 80 {
                    moved = false;
                    guard += 1;
                    for (dx, dy) in STEPS {
                        let (nx, ny) = (x + dx * step, y + dy * step);
                        if (nx - px).hypot(ny - py) > reach {
                            continue;
                        }
                        let nz = self.at(nx, ny);
                        if nz > z {
                            (x, y, z) = (nx, ny, nz);
                            moved = true;
                            break;
                        }
                    }
                }
                step /= 2.0;
            }
            if let Some(p) = self.peaks.get_mut(k) {
                (p.x, p.y) = (x, y);
            }
        }
    }

    /// The land sampled on a `width` × `height` grid spanning the card edge
    /// to edge, scaled so its lowest point is 0 and its highest 1.
    pub fn sample(&self, width: usize, height: usize) -> Heights {
        let (width, height) = (width.max(2), height.max(2));
        let mut values = Vec::with_capacity(width * height);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for j in 0..height {
            let y = H * j as f64 / (height - 1) as f64;
            for i in 0..width {
                let z = self.at(W * i as f64 / (width - 1) as f64, y);
                lo = lo.min(z);
                hi = hi.max(z);
                values.push(z as f32);
            }
        }
        let span = (hi - lo).max(1e-9) as f32;
        let (lo, hi) = (lo as f32, hi as f32);
        for v in &mut values {
            *v = (*v - lo) / span;
        }
        Heights {
            width,
            height,
            values,
            lo,
            hi,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_id_draws_the_same_land() {
        let a = Terrain::new("xuanwo", &[("core", 235), ("s3", 72), ("python", 57)]);
        let b = Terrain::new("xuanwo", &[("core", 235), ("s3", 72), ("python", 57)]);
        assert_eq!(a.peaks, b.peaks);
        assert_eq!(a.sample(16, 10), b.sample(16, 10));
        assert_ne!(Terrain::new("tison", &[]).peaks, a.peaks);
    }

    #[test]
    fn summits_stand_where_they_are_named_and_rise_highest() {
        let t = Terrain::new("xuanwo", &[("core", 235), ("s3", 72), ("python", 57)]);
        assert_eq!(t.peaks.len(), 3);
        assert_eq!(t.peaks[0].name.as_deref(), Some("core"));
        let h = t.sample(64, 40);
        assert_eq!(h.values.len(), 64 * 40);
        let max = h.values.iter().copied().fold(f32::MIN, f32::max);
        let min = h.values.iter().copied().fold(f32::MAX, f32::min);
        assert!((max - 1.0).abs() < 1e-6 && min.abs() < 1e-6);
        // summits stand on the right, among the highest ground
        let mut sorted: Vec<f64> = (0..64 * 40)
            .map(|k| t.at(W * f64::from(k % 64) / 63.0, H * f64::from(k / 64) / 39.0))
            .collect();
        sorted.sort_by(f64::total_cmp);
        let p90 = sorted[sorted.len() * 9 / 10];
        for p in &t.peaks {
            assert!(p.x > W * 0.4 && p.x < W && p.y > 0.0 && p.y < H, "{p:?}");
            assert!(t.at(p.x, p.y) > p90, "{p:?}");
        }
    }

    #[test]
    fn anyone_gets_two_hills_at_least() {
        assert_eq!(Terrain::new("someone", &[]).peaks.len(), 2);
        assert!(
            Terrain::new("someone", &[])
                .peaks
                .iter()
                .all(|p| p.name.is_none())
        );
    }
}
