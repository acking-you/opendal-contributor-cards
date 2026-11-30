use crate::Heights;

/// The contour lines of `heights` at `levels` evenly spaced levels (the
/// lowest and highest left out), by marching squares: for each level, line
/// segments `[x0, y0, x1, y1]` in grid units (0..width-1, 0..height-1).
pub fn contours(heights: &Heights, levels: usize) -> Vec<Vec<[f32; 4]>> {
    let (gw, gh) = (heights.width, heights.height);
    let at = |i: usize, j: usize| heights.values.get(j * gw + i).copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(levels.saturating_sub(1));
    for l in 1..levels {
        let t = l as f32 / levels as f32;
        let mut segs = Vec::new();
        for j in 0..gh.saturating_sub(1) {
            for i in 0..gw.saturating_sub(1) {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                let k = usize::from(a > t)
                    | usize::from(b > t) << 1
                    | usize::from(c > t) << 2
                    | usize::from(d > t) << 3;
                if k == 0 || k == 15 {
                    continue;
                }
                let (x, y) = (i as f32, j as f32);
                let lerp = |p: f32, q: f32| {
                    if (q - p).abs() < 1e-12 {
                        0.5
                    } else {
                        (t - p) / (q - p)
                    }
                };
                let e = [
                    [x + lerp(a, b), y],
                    [x + 1.0, y + lerp(b, c)],
                    [x + lerp(d, c), y + 1.0],
                    [x, y + lerp(a, d)],
                ];
                let mut seg = |p: usize, q: usize| segs.push([e[p][0], e[p][1], e[q][0], e[q][1]]);
                match k {
                    1 | 14 => seg(3, 0),
                    2 | 13 => seg(0, 1),
                    3 | 12 => seg(3, 1),
                    4 | 11 => seg(1, 2),
                    6 | 9 => seg(0, 2),
                    7 | 8 => seg(3, 2),
                    5 => {
                        seg(3, 0);
                        seg(1, 2);
                    }
                    10 => {
                        seg(0, 1);
                        seg(2, 3);
                    }
                    _ => {}
                }
            }
        }
        out.push(segs);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cone_has_one_ring_per_level() {
        let (w, h) = (41, 41);
        let values = (0..w * h)
            .map(|k| {
                let (x, y) = ((k % w) as f32 - 20.0, (k / w) as f32 - 20.0);
                (1.0 - (x * x + y * y).sqrt() / 20.0).max(0.0)
            })
            .collect();
        let rings = contours(
            &Heights {
                width: w,
                height: h,
                values,
                lo: 0.0,
                hi: 1.0,
            },
            4,
        );
        assert_eq!(rings.len(), 3);
        for (l, segs) in rings.iter().enumerate() {
            let r = 20.0 * (1.0 - (l + 1) as f32 / 4.0);
            assert!(!segs.is_empty());
            for s in segs {
                let d = ((s[0] - 20.0).powi(2) + (s[1] - 20.0).powi(2)).sqrt();
                assert!((d - r).abs() < 0.8, "level {l}: {d} vs {r}");
            }
        }
    }
}
