use std::f32::consts::{PI, TAU};

use glam::{Mat3, Quat, Vec3};

/// What a layout needs to know of a card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardInfo {
    /// How much they did, from 0 (the least) to 1 (the most).
    pub weight: f32,
    /// Which title group they are in (an index into the group names).
    pub group: u8,
    /// When they arrived, from 0 (the first) to 1 (the latest).
    pub when: f32,
    /// A number in `[0, 1)` of their own.
    pub seed: f32,
}

/// Where a card should be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: f32,
    /// Turned to face the camera rather than held at `rot`.
    pub billboard: bool,
}

/// Words floating in the world: a year on the helix, a title over its group.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub pos: Vec3,
    pub text: String,
    /// A second line, smaller.
    pub note: String,
    pub kind: LabelKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelKind {
    Year,
    Group,
    Summit,
    Release,
}

/// The ways the crowd can stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layout {
    /// A spiral galaxy in arrival order, the first at its heart.
    Galaxy,
    /// A helix climbing through time.
    Helix,
    /// Everyone on a globe.
    Globe,
    /// Constellations, one per title.
    Clusters,
    /// A curved wall, in number order.
    Wall,
}

const GOLDEN: f32 = 2.399_963;

/// The galaxy's spiral arms.
pub const ARMS: f32 = 4.0;
/// How hard the arms pull the crowd towards them (below 1, so the order of
/// cards around the galaxy never changes and none land on each other).
pub const ARM_PULL: f32 = 0.72;
/// How fast the whole pattern turns, radians per second: a turn in about
/// two and a half minutes, so the galaxy is plainly alive.
pub const PATTERN_SPEED: f32 = 0.04;
/// How much faster than the pattern the dust orbits towards the heart: a
/// mote at radius `r` turns at `PATTERN_SPEED + DUST_FLOW / (r + 2)`, so it
/// streams through the arms as gas does through a density wave.
pub const DUST_FLOW: f32 = 0.6;
/// How far a card in the galaxy rises and falls as it orbits.
const BOB: f32 = 0.12;

/// The angle the arms pass through at radius `r`: a logarithmic spiral.
pub fn arm_phase(r: f32) -> f32 {
    2.4 * (1.0 + r / 4.0).ln()
}

/// The galaxy's radius for `n` cards: wide enough that a card has about
/// 2.5 card widths of disk to itself.
pub fn galaxy_radius(n: usize) -> f32 {
    1.45 * (n.max(1) as f32).sqrt()
}

/// The thickness of the disk at radius `r`: a bulge at the heart.
pub fn galaxy_thickness(r: f32) -> f32 {
    0.35 + 2.2 * (-r / 4.5).exp()
}

/// The rotation that turns a card's front (+Z) to `normal`, its top (+Y)
/// as near `up` as it can.
pub fn facing(normal: Vec3, up: Vec3) -> Quat {
    let z = normal.normalize_or(Vec3::Z);
    let x = up.cross(z).normalize_or(Vec3::X);
    let y = z.cross(x);
    Quat::from_mat3(&Mat3::from_cols(x, y, z))
}

impl Layout {
    pub const ALL: [Layout; 5] = [
        Layout::Galaxy,
        Layout::Helix,
        Layout::Globe,
        Layout::Clusters,
        Layout::Wall,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Layout::Galaxy => "galaxy",
            Layout::Helix => "helix",
            Layout::Globe => "globe",
            Layout::Clusters => "clusters",
            Layout::Wall => "wall",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == key)
    }

    /// The camera's home: what it looks at, from how far, how steeply.
    pub fn home(self, n: usize) -> (Vec3, f32, f32) {
        let r = galaxy_radius(n);
        let n = n.max(1) as f32;
        match self {
            Layout::Galaxy => (Vec3::new(0.0, -0.5, 0.0), 8.0 + 2.05 * r, -0.62),
            Layout::Helix => {
                let height = n / HELIX_TURN * HELIX_RISE;
                (
                    Vec3::ZERO,
                    HELIX_TURN * 1.2 / TAU + 1.3 * height + 4.0,
                    -0.16,
                )
            }
            Layout::Globe => (Vec3::ZERO, 10.0 + 0.62 * n.sqrt(), -0.18),
            Layout::Clusters => (
                Vec3::new(0.0, -0.5, 0.0),
                10.0 + 2.3 * ring_radius_for(n),
                -0.5,
            ),
            Layout::Wall => (Vec3::ZERO, wall_radius(n), 0.0),
        }
    }

    /// Where the floor lies.
    pub fn floor(self, n: usize) -> f32 {
        let n = n.max(1) as f32;
        match self {
            Layout::Galaxy => -7.0,
            Layout::Helix => -(n / HELIX_TURN) * HELIX_RISE / 2.0 - 4.0,
            Layout::Globe => -globe_radius(n) - 4.0,
            Layout::Clusters => -7.0,
            Layout::Wall => -(wall_rows(n) * WALL_DY) / 2.0 - 3.0,
        }
    }

    /// Every card's place at time `t` (seconds), and the labels that go
    /// with them. `groups` names the title groups, `years` gives each year's
    /// start on the arrival scale.
    pub fn place(
        self,
        cards: &[CardInfo],
        groups: &[String],
        years: &[(f32, i64)],
        t: f32,
        out: &mut Vec<Placement>,
        labels: &mut Vec<Label>,
    ) {
        out.clear();
        labels.clear();
        let n = cards.len().max(1) as f32;
        match self {
            Layout::Galaxy => {
                let big_r = galaxy_radius(cards.len());
                for (i, c) in cards.iter().enumerate() {
                    if i == 0 {
                        // the first to arrive holds the heart
                        out.push(Placement {
                            pos: Vec3::new(0.0, 0.9 + 0.08 * (t * 0.7).sin(), 0.0),
                            rot: Quat::IDENTITY,
                            scale: 1.25 + 0.6 * c.weight,
                            billboard: true,
                        });
                        continue;
                    }
                    let k = i as f32;
                    // a sunflower fills the disk evenly in arrival order;
                    // the arms then gather it, without reordering it
                    let r = big_r * ((k + 0.5) / n).sqrt();
                    let th0 = k * GOLDEN;
                    let th = th0 - ARM_PULL * (ARMS * (th0 - arm_phase(r))).sin() / ARMS
                        + PATTERN_SPEED * t;
                    let warp = 0.6 * (r / big_r).powi(2) * (th * 2.0 + 0.4).sin();
                    // each rides its orbit with a slow swell of its own
                    let bob = BOB * (t * (0.45 + 0.5 * c.seed) + c.seed * TAU).sin();
                    let y = (c.seed - 0.5) * galaxy_thickness(r) + warp + bob;
                    out.push(Placement {
                        pos: Vec3::new(r * th.cos(), y, r * th.sin()),
                        rot: Quat::IDENTITY,
                        scale: 0.56 + 0.8 * c.weight,
                        billboard: true,
                    });
                }
            }
            Layout::Helix => {
                let height = n / HELIX_TURN * HELIX_RISE;
                let radius = HELIX_TURN * 1.2 / TAU;
                for (i, c) in cards.iter().enumerate() {
                    let th = i as f32 * TAU / HELIX_TURN + t * 0.01;
                    let along = 0.55 * c.when + 0.45 * (i as f32 / n);
                    let y = along * height - height / 2.0;
                    let normal = Vec3::new(th.cos(), 0.0, th.sin());
                    out.push(Placement {
                        pos: normal * radius + Vec3::Y * y,
                        rot: facing(normal, Vec3::Y),
                        scale: 0.72 + 0.38 * c.weight,
                        billboard: false,
                    });
                }
                for &(when, year) in years {
                    let y = (0.55 * when + 0.45 * when) * height - height / 2.0;
                    labels.push(Label {
                        pos: Vec3::new(0.0, y, 0.0),
                        text: year.to_string(),
                        note: String::new(),
                        kind: LabelKind::Year,
                    });
                }
            }
            Layout::Globe => {
                let radius = globe_radius(n);
                for (i, c) in cards.iter().enumerate() {
                    let y = 1.0 - 2.0 * (i as f32 + 0.5) / n;
                    let r = (1.0 - y * y).max(0.0).sqrt();
                    let th = i as f32 * GOLDEN + t * 0.035;
                    let normal = Vec3::new(r * th.cos(), y, r * th.sin());
                    let up = if y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
                    out.push(Placement {
                        pos: normal * radius,
                        rot: facing(normal, up),
                        scale: 0.86 + 0.3 * c.weight,
                        billboard: false,
                    });
                }
            }
            Layout::Clusters => {
                // a small planet of cards for every title, the planets in a ring
                let count = groups.len().max(1);
                let mut sizes = vec![0usize; count];
                for c in cards {
                    if let Some(s) = sizes.get_mut(usize::from(c.group)) {
                        *s += 1;
                    }
                }
                let radii: Vec<f32> = sizes.iter().map(|&s| planet_radius(s)).collect();
                let room: Vec<f32> = sizes
                    .iter()
                    .zip(&radii)
                    .map(|(&s, &r)| if s == 0 { 0.0 } else { 2.0 * r + 3.2 })
                    .collect();
                let total: f32 = room.iter().sum::<f32>().max(1.0);
                let ring = (total / TAU).max(4.0);
                let mut start = 0.0;
                let mut centres = vec![Vec3::ZERO; count];
                for (g, r) in room.iter().enumerate() {
                    let a = (start + r / 2.0) / total * TAU + t * 0.012;
                    start += r;
                    let centre = Vec3::new(ring * a.cos(), 0.35 * (a * 3.0).sin(), ring * a.sin());
                    if let Some(c) = centres.get_mut(g) {
                        *c = centre;
                    }
                    let size = sizes.get(g).copied().unwrap_or(0);
                    if size > 0 {
                        labels.push(Label {
                            pos: centre + Vec3::Y * (radii.get(g).copied().unwrap_or(1.0) + 1.1),
                            text: groups.get(g).cloned().unwrap_or_default(),
                            note: size.to_string(),
                            kind: LabelKind::Group,
                        });
                    }
                }
                let mut seen = vec![0usize; count];
                for c in cards {
                    let g = usize::from(c.group);
                    let k = seen.get(g).copied().unwrap_or(0) as f32;
                    if let Some(s) = seen.get_mut(g) {
                        *s += 1;
                    }
                    let size = sizes.get(g).copied().unwrap_or(1).max(1) as f32;
                    // a Fibonacci sphere: even spacing over the planet
                    let y = 1.0 - 2.0 * (k + 0.5) / size;
                    let rr = (1.0 - y * y).max(0.0).sqrt();
                    let th = k * GOLDEN + t * 0.06;
                    let normal = Vec3::new(rr * th.cos(), y, rr * th.sin());
                    let up = if y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
                    let radius = radii.get(g).copied().unwrap_or(1.0);
                    out.push(Placement {
                        pos: centres.get(g).copied().unwrap_or_default() + normal * radius,
                        rot: facing(normal, up),
                        scale: 0.62 + 0.4 * c.weight,
                        billboard: false,
                    });
                }
            }
            Layout::Wall => {
                // a curved wall, the camera at the centre of its curve, so
                // every card is as near as every other
                let rows = wall_rows(n);
                let cols = (n / rows).ceil().max(1.0);
                let radius = wall_radius(n);
                for (i, _) in cards.iter().enumerate() {
                    let (col, row) = ((i as f32 % cols).floor(), (i as f32 / cols).floor());
                    let phi = (col - (cols - 1.0) / 2.0) * WALL_DX / radius;
                    let y = ((rows - 1.0) / 2.0 - row) * WALL_DY;
                    let normal = Vec3::new(-phi.sin(), 0.0, phi.cos());
                    out.push(Placement {
                        pos: Vec3::new(radius * phi.sin(), y, radius - radius * phi.cos()),
                        rot: facing(normal, Vec3::Y),
                        scale: 1.0,
                        billboard: false,
                    });
                }
            }
        }
    }

    /// How strongly the cards' halos glow: where they crowd, less.
    pub fn halo(self) -> f32 {
        match self {
            Layout::Galaxy => 1.0,
            Layout::Helix => 0.7,
            Layout::Globe => 0.45,
            Layout::Clusters => 0.75,
            Layout::Wall => 0.25,
        }
    }
}

/// A title's planet: room for each of its `size` cards.
fn planet_radius(size: usize) -> f32 {
    ((size as f32) * 0.9 / (4.0 * PI)).sqrt().max(0.9)
}

fn ring_radius(sizes: impl Iterator<Item = usize>) -> f32 {
    let total: f32 = sizes
        .filter(|&s| s > 0)
        .map(|s| 2.0 * planet_radius(s) + 3.2)
        .sum();
    (total / TAU).max(4.0)
}

fn wall_radius(n: f32) -> f32 {
    let cols = (n / wall_rows(n)).ceil().max(1.0);
    (cols * WALL_DX / 1.8).max(8.0)
}

const HELIX_TURN: f32 = 84.0;
const HELIX_RISE: f32 = 2.6;
const WALL_DX: f32 = 1.12;
const WALL_DY: f32 = 0.79;

/// The ring of planets for `n` cards in about eleven titles, for framing
/// before the titles are known.
fn ring_radius_for(n: f32) -> f32 {
    let per = (n / 11.0).max(1.0) as usize;
    ring_radius(std::iter::repeat_n(per, 11))
}

fn globe_radius(n: f32) -> f32 {
    (n * 1.3 / (4.0 * PI)).sqrt().max(3.0)
}

fn wall_rows(n: f32) -> f32 {
    (n / 1.9).sqrt().ceil().max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crowd(n: usize) -> Vec<CardInfo> {
        (0..n)
            .map(|i| CardInfo {
                weight: (i % 7) as f32 / 6.0,
                group: (i % 5) as u8,
                when: i as f32 / n as f32,
                seed: (i as f32 * 0.37).fract(),
            })
            .collect()
    }

    #[test]
    fn every_layout_places_everyone_somewhere_finite_and_apart() {
        let cards = crowd(700);
        let groups: Vec<String> = (0..5).map(|g| format!("group {g}")).collect();
        let years = vec![(0.0, 2022), (0.5, 2024)];
        let (mut out, mut labels) = (Vec::new(), Vec::new());
        for layout in Layout::ALL {
            layout.place(&cards, &groups, &years, 3.0, &mut out, &mut labels);
            assert_eq!(out.len(), cards.len(), "{layout:?}");
            assert!(
                out.iter()
                    .all(|p| p.pos.is_finite() && p.rot.is_normalized() && p.scale > 0.0),
                "{layout:?}"
            );
            // no two cards share a spot
            let mut close = 0;
            for (i, a) in out.iter().enumerate().step_by(7) {
                for b in out.iter().skip(i + 1) {
                    if a.pos.distance(b.pos) < 0.2 {
                        close += 1;
                    }
                }
            }
            assert_eq!(close, 0, "{layout:?}");
            assert!(
                layout.floor(cards.len()) < out.iter().map(|p| p.pos.y).fold(f32::MAX, f32::min),
                "{layout:?}"
            );
            assert_eq!(Layout::from_key(layout.key()), Some(layout));
        }
    }

    #[test]
    fn facing_turns_the_front_to_the_normal() {
        let n = Vec3::new(1.0, 0.2, -0.4).normalize();
        let q = facing(n, Vec3::Y);
        assert!((q * Vec3::Z - n).length() < 1e-5);
        assert!((q * Vec3::Y).y > 0.0);
    }
}
