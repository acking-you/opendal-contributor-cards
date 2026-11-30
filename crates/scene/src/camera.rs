use glam::camera::rh::{proj::opengl, view};
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::pick::Ray;

/// An orbit camera: it looks at `target` from `distance` away, turned by
/// `yaw` about the vertical and tipped by `pitch` (negative looks down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// The vertical field of view, radians.
    pub fov: f32,
    pub aspect: f32,
    /// Where on screen (in NDC) the view's centre lands: shifts the picture
    /// without turning the camera, to leave room for a panel.
    pub shift: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: -0.35,
            distance: 40.0,
            fov: 45f32.to_radians(),
            aspect: 16.0 / 9.0,
            shift: Vec2::ZERO,
        }
    }
}

impl Camera {
    /// The direction the camera looks in.
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(-sy * cp, sp, -cy * cp)
    }

    pub fn eye(&self) -> Vec3 {
        self.target - self.forward() * self.distance
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::Y).normalize_or(Vec3::X)
    }

    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward())
    }

    pub fn view(&self) -> Mat4 {
        view::look_at_mat4(self.eye(), self.target, Vec3::Y)
    }

    pub fn near_far(&self) -> (f32, f32) {
        let near = (self.distance * 0.01).clamp(0.02, 1.0);
        (near, 400.0 + self.distance * 2.0)
    }

    pub fn proj(&self) -> Mat4 {
        let (near, far) = self.near_far();
        Mat4::from_translation(self.shift.extend(0.0))
            * opengl::perspective(self.fov, self.aspect, near, far)
    }

    pub fn view_proj(&self) -> Mat4 {
        self.proj() * self.view()
    }

    /// The ray through a point of the screen in NDC (x right, y up).
    pub fn ray(&self, ndc: Vec2) -> Ray {
        let inv = self.view_proj().inverse();
        let unproject = |z: f32| {
            let p: Vec4 = inv * Vec4::new(ndc.x, ndc.y, z, 1.0);
            p.truncate() / p.w
        };
        let (a, b) = (unproject(-1.0), unproject(1.0));
        Ray {
            origin: a,
            dir: (b - a).normalize_or(self.forward()),
        }
    }

    /// Where a world point lands on screen in NDC, and whether it is in
    /// front of the camera.
    pub fn project(&self, p: Vec3) -> Option<Vec2> {
        let c = self.view_proj() * p.extend(1.0);
        (c.w > 1e-4).then(|| Vec2::new(c.x / c.w, c.y / c.w))
    }

    /// How far away a card `width` wide fills `fill` of a `stage` that is
    /// `stage_w` × `stage_h` of the screen (fractions).
    pub fn fit_distance(&self, width: f32, height: f32, stage_w: f32, stage_h: f32) -> f32 {
        let t = (self.fov / 2.0).tan();
        let by_w = width / (stage_w.max(0.05) * 2.0 * t * self.aspect);
        let by_h = height / (stage_h.max(0.05) * 2.0 * t);
        by_w.max(by_h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_go_through_what_projects_there() {
        let cam = Camera {
            target: Vec3::new(1.0, 2.0, 3.0),
            yaw: 0.7,
            pitch: -0.4,
            distance: 12.0,
            ..Camera::default()
        };
        let p = Vec3::new(2.0, 1.0, 0.5);
        let ndc = cam.project(p).expect("in front");
        let ray = cam.ray(ndc);
        let along = (p - ray.origin).dot(ray.dir);
        assert!((ray.origin + ray.dir * along - p).length() < 1e-3);
        assert!(cam.project(cam.eye() - cam.forward()).is_none());
    }

    #[test]
    fn the_centre_projects_to_the_shift() {
        let cam = Camera {
            shift: Vec2::new(-0.3, 0.1),
            ..Camera::default()
        };
        let c = cam.project(cam.target).expect("in front");
        assert!((c - cam.shift).length() < 1e-5);
    }
}
