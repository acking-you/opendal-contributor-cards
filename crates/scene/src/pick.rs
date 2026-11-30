use glam::{Quat, Vec3};

use crate::{CARD_ASPECT, Instance};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Unit length.
    pub dir: Vec3,
}

impl Ray {
    /// Where the ray meets a card's plane, in the card's own units (x right,
    /// y up, from its centre; a card spans ±0.5 × ±0.3155), and how far.
    pub fn hit_card(&self, pos: Vec3, rot: Quat, scale: f32) -> Option<(f32, [f32; 2])> {
        let (t, p) = self.hit_plane(pos, rot, scale)?;
        (p[0].abs() <= 0.5 && p[1].abs() <= CARD_ASPECT / 2.0).then_some((t, p))
    }

    /// Where the ray meets a card's plane, in the card's own units, on the
    /// card or off it.
    pub fn hit_plane(&self, pos: Vec3, rot: Quat, scale: f32) -> Option<(f32, [f32; 2])> {
        let inv = rot.conjugate();
        let o = inv * (self.origin - pos) / scale;
        let d = inv * self.dir / scale;
        if d.z.abs() < 1e-7 {
            return None;
        }
        let t = -o.z / d.z;
        if t <= 0.0 {
            return None;
        }
        let p = o + d * t;
        Some((t, [p.x, p.y]))
    }
}

/// The nearest card the ray hits, of those `skip` keeps.
pub fn pick(ray: &Ray, cards: &[Instance], skip: impl Fn(usize) -> bool) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, c) in cards.iter().enumerate() {
        if skip(i) {
            continue;
        }
        let rot = Quat::from_array(c.rot);
        if let Some((t, _)) = ray.hit_card(Vec3::from_array(c.pos), rot, c.scale)
            && best.is_none_or(|b| t < b.1)
        {
            best = Some((i, t));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_nearest_card_under_the_ray() {
        let card = |z: f32| Instance {
            pos: [0.0, 0.0, z],
            scale: 1.0,
            rot: Quat::IDENTITY.to_array(),
            state: [0.0; 4],
        };
        let cards = [card(-5.0), card(-2.0), card(-9.0)];
        let ray = Ray {
            origin: Vec3::ZERO,
            dir: Vec3::NEG_Z,
        };
        assert_eq!(pick(&ray, &cards, |_| false), Some(1));
        assert_eq!(pick(&ray, &cards, |i| i == 1), Some(0));
        let miss = Ray {
            origin: Vec3::new(0.6, 0.0, 0.0),
            dir: Vec3::NEG_Z,
        };
        assert_eq!(pick(&miss, &cards, |_| false), None);
        let turned = Instance {
            rot: Quat::from_rotation_y(1.2).to_array(),
            ..card(-3.0)
        };
        assert_eq!(pick(&ray, &[turned], |_| false), Some(0));
    }
}
