use crate::math::{Ray, Vec3};
use crate::scene::{CORNELL_HALF_WIDTH, QuadLight, Scene, Surface};

const WALL_CLEARANCE: f32 = 0.09;
const DRAG_PARALLEL_EPSILON: f32 = 1.0e-4;
const NUDGE_METRES: f32 = 0.12;

/// Viewer-owned position and pointer gesture for Cornell's horizontal emitter.
pub struct LightControl {
    lamp: QuadLight,
    home: Vec3,
    static_surfaces: Vec<Surface>,
    grab_offset: Option<Vec3>,
}

impl LightControl {
    pub fn for_scene(scene: &Scene) -> Option<Self> {
        if !scene.runtime_light {
            return None;
        }
        let lamp = scene.light()?;
        Some(Self {
            home: lamp.origin,
            lamp,
            static_surfaces: scene.surfaces()[..scene.first_light_id].to_vec(),
            grab_offset: None,
        })
    }

    pub fn position(&self) -> Vec3 {
        self.lamp.origin
    }

    pub fn is_dragging(&self) -> bool {
        self.grab_offset.is_some()
    }

    pub fn pick(&self, ray: Ray) -> Option<Vec3> {
        let t = plane_t(ray, self.home.y)?;
        let point = ray.at(t);
        let relative = point - self.lamp.origin;
        let u_area = relative.cross(self.lamp.edge_v).dot(self.lamp.normal());
        let v_area = self.lamp.edge_u.cross(relative).dot(self.lamp.normal());
        let bounds = 0.0..=self.lamp.area();
        if !bounds.contains(&u_area) || !bounds.contains(&v_area) {
            return None;
        }
        let occluded = self
            .static_surfaces
            .iter()
            .any(|surface| surface.geometry.intersect(ray, 0.0, t).is_some());
        (!occluded).then_some(point)
    }

    pub fn begin_drag(&mut self, ray: Ray) -> bool {
        self.grab_offset = self.pick(ray).map(|point| self.lamp.origin - point);
        self.is_dragging()
    }

    pub fn drag(&mut self, ray: Ray) -> bool {
        let Some((offset, t)) = self.grab_offset.zip(plane_t(ray, self.home.y)) else {
            return false;
        };
        self.place(ray.at(t) + offset)
    }

    pub fn end_drag(&mut self) {
        self.grab_offset = None;
    }

    pub fn nudge(&mut self, x: i8, z: i8) -> bool {
        if self.is_dragging() {
            return false;
        }
        self.place(self.lamp.origin + Vec3::new(f32::from(x), 0.0, f32::from(z)) * NUDGE_METRES)
    }

    pub fn reset(&mut self) -> bool {
        self.end_drag();
        self.place(self.home)
    }

    /// Place the lamp's corner with clearance for its full footprint. The
    /// fixed ceiling plane is above both blocks across the whole range.
    pub fn place(&mut self, position: Vec3) -> bool {
        if !position.is_finite() {
            return false;
        }
        let limit = CORNELL_HALF_WIDTH - WALL_CLEARANCE;
        let next = Vec3::new(
            position.x.clamp(-limit, limit - self.lamp.edge_u.x),
            self.home.y,
            position.z.clamp(-limit, limit - self.lamp.edge_v.z),
        );
        let changed = self.lamp.origin != next;
        self.lamp.origin = next;
        changed
    }

    /// Fixed-camera light path for the drag benchmark and capture.
    pub fn script(&mut self, seconds: f32) -> bool {
        let angle = seconds * (std::f32::consts::TAU / 5.0);
        self.place(self.home + Vec3::new(0.67 * angle.sin(), 0.0, -0.17 * (1.0 - angle.cos())))
    }
}

fn plane_t(ray: Ray, height: f32) -> Option<f32> {
    if ray.direction.y.abs() < DRAG_PARALLEL_EPSILON {
        return None;
    }
    let t = (height - ray.origin.y) / ray.direction.y;
    (t.is_finite() && t > 0.0).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::cornell_playground;

    fn control() -> LightControl {
        LightControl::for_scene(&cornell_playground(4.0 / 3.0).unwrap().0).unwrap()
    }

    fn ray_to(point: Vec3) -> Ray {
        let start = Vec3::new(point.x, 2.0, point.z);
        Ray::new(start, Vec3::new(0.0, 1.0, 0.0))
    }

    #[test]
    fn picked_point_matches_the_moved_quad_and_is_occluded_above_the_ceiling() {
        let mut control = control();
        let old = control.lamp.sample(0.2, 0.4);
        assert_eq!(control.pick(ray_to(old)), Some(old));
        assert!(control.place(control.position() + Vec3::new(0.65, 0.0, 0.0)));
        let moved = control.lamp.sample(0.2, 0.4);
        assert!(control.pick(ray_to(old)).is_none());
        assert_eq!(control.pick(ray_to(moved)), Some(moved));
        let behind_ceiling = Ray::new(Vec3::new(moved.x, 3.0, moved.z), Vec3::new(0.0, -1.0, 0.0));
        assert!(control.pick(behind_ceiling).is_none());
    }

    #[test]
    fn drag_keeps_its_offset_and_suspends_for_parallel_or_lost_input() {
        let mut control = control();
        let home = control.position();
        let off_center = control.lamp.sample(0.8, 0.25);
        assert!(control.begin_drag(ray_to(off_center)));
        assert!(!control.drag(ray_to(off_center)));
        let delta = Vec3::new(-0.35, 0.0, 0.17);
        assert!(control.drag(ray_to(off_center + delta)));
        let moved = control.position();
        assert!((moved - home - delta).length() < 1e-6);
        assert!(!control.drag(Ray::new(
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1.0, 1e-5, 0.0),
        )));
        assert_eq!(control.position(), moved);
        control.end_drag();
        assert!(!control.drag(ray_to(off_center)));
        assert!(control.reset());
        assert_eq!(control.position(), home);
    }

    #[test]
    fn bounds_preserve_the_full_footprint_and_fixed_height() {
        let mut control = control();
        let home = control.position();
        assert!(control.place(Vec3::new(-20.0, 0.0, 20.0)));
        let limit = CORNELL_HALF_WIDTH - WALL_CLEARANCE;
        assert_eq!(
            control.lamp.sample(0.0, 1.0),
            Vec3::new(-limit, home.y, limit)
        );
        assert!(!control.nudge(-1, 1));
        assert!(control.nudge(1, -1));
        assert!(control.place(Vec3::new(20.0, 8.0, -20.0)));
        assert_eq!(
            control.lamp.sample(1.0, 0.0),
            Vec3::new(limit, home.y, -limit)
        );
        assert!(control.position().y > 1.38);
    }
}
