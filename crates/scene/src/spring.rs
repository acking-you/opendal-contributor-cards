use glam::Vec3;

/// One step of a critically damped spring towards `target`, exactly (no
/// overshoot, frame-rate independent); `omega` is its speed.
pub fn damp(x: &mut f32, v: &mut f32, target: f32, omega: f32, dt: f32) {
    let exp = (-omega * dt).exp();
    let dx = *x - target;
    let temp = (*v + omega * dx) * dt;
    *v = (*v - omega * temp) * exp;
    *x = target + (dx + temp) * exp;
}

/// [`damp`] for vectors.
pub fn damp_vec3(x: &mut Vec3, v: &mut Vec3, target: Vec3, omega: f32, dt: f32) {
    let exp = (-omega * dt).exp();
    let dx = *x - target;
    let temp = (*v + omega * dx) * dt;
    *v = (*v - omega * temp) * exp;
    *x = target + (dx + temp) * exp;
}

/// A damped spring that may overshoot: `omega` sets its speed, `zeta` its
/// damping (1 is critical).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(x: f32, omega: f32, zeta: f32) -> Self {
        Self {
            x,
            v: 0.0,
            target: x,
            omega,
            zeta,
        }
    }

    /// Advances by `dt` seconds in small fixed steps; returns whether it is
    /// still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let a = -self.omega * self.omega * (self.x - self.target)
                - 2.0 * self.zeta * self.omega * self.v;
            self.v += a * h;
            self.x += self.v * h;
            left -= h;
        }
        self.moving()
    }

    pub fn moving(&self) -> bool {
        (self.x - self.target).abs() > 1e-4 || self.v.abs() > 1e-4
    }

    pub fn snap(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damping_settles_the_same_at_any_frame_rate() {
        let run = |dt: f32| {
            let (mut x, mut v) = (0.0, 0.0);
            let mut t = 0.0;
            while t < 1.0 {
                damp(&mut x, &mut v, 1.0, 10.0, dt);
                t += dt;
            }
            x
        };
        assert!((run(1.0 / 30.0) - run(1.0 / 144.0)).abs() < 1e-3);
        assert!((run(1.0 / 60.0) - 1.0).abs() < 1e-2);
    }

    #[test]
    fn springs_settle() {
        let mut s = Spring::new(0.0, 9.0, 0.9);
        s.target = std::f32::consts::PI;
        let mut frames = 0;
        while s.step(1.0 / 60.0) && frames < 600 {
            frames += 1;
        }
        assert!(frames < 600 && (s.x - std::f32::consts::PI).abs() < 1e-3);
    }
}
