/// The outline of a `w` × `h` rectangle centred on the origin with corners
/// of radius `r`, counter-clockwise (y up) from the right edge's middle,
/// with `per_corner` segments to each corner.
pub fn outline(w: f32, h: f32, r: f32, per_corner: usize) -> Vec<[f32; 2]> {
    let (hw, hh) = (w / 2.0, h / 2.0);
    let r = r.min(hw).min(hh);
    let n = per_corner.max(1);
    let centres = [
        [hw - r, hh - r],
        [-hw + r, hh - r],
        [-hw + r, -hh + r],
        [hw - r, -hh + r],
    ];
    let mut pts = Vec::with_capacity(4 * (n + 1));
    for (k, c) in centres.iter().enumerate() {
        let start = k as f32 * std::f32::consts::FRAC_PI_2;
        for i in 0..=n {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / n as f32;
            pts.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    }
    pts
}

/// Signed distance from `p` to a rounded rectangle of half-size `half` and
/// corner radius `r`, centred on the origin: negative inside.
pub fn rounded_rect_sdf(p: [f32; 2], half: [f32; 2], r: f32) -> f32 {
    let q = [p[0].abs() - half[0] + r, p[1].abs() - half[1] + r];
    let outside = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    outside + q[0].max(q[1]).min(0.0) - r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_lies_on_the_rounded_rectangle() {
        let pts = outline(1.0, 0.631, 0.032, 6);
        assert_eq!(pts.len(), 28);
        for p in pts {
            assert!(
                rounded_rect_sdf(p, [0.5, 0.3155], 0.032).abs() < 1e-5,
                "{p:?}"
            );
        }
        assert!(rounded_rect_sdf([0.0, 0.0], [0.5, 0.3], 0.03) < 0.0);
        assert!(rounded_rect_sdf([0.6, 0.0], [0.5, 0.3], 0.03) > 0.0);
    }
}
