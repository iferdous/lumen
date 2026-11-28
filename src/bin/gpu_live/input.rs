use lumen::camera::Camera;
use lumen::gpu::GpuResult;
use lumen::math::Vec3;
use winit::keyboard::KeyCode;

pub const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

impl Pose {
    pub fn from_camera(camera: Camera) -> Self {
        let forward = camera.forward();
        Self {
            eye: camera.origin(),
            yaw: forward.x.atan2(-forward.z),
            pitch: forward.y.clamp(-1.0, 1.0).asin(),
            fov: camera.vertical_fov_degrees(),
        }
    }

    pub fn camera(self, [width, height]: [u32; 2]) -> GpuResult<Camera> {
        let ground = self.horizontal();
        let forward = ground * self.pitch.cos() + UP * self.pitch.sin();
        Ok(Camera::look_at(
            self.eye,
            self.eye + forward,
            UP,
            self.fov,
            width as f32 / height as f32,
        )?)
    }

    pub fn horizontal(self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn look(&mut self, dx: f64, dy: f64) {
        self.yaw = (self.yaw + dx as f32 * 0.004).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy as f32 * 0.004).clamp(-1.553_343, 1.553_343);
    }

    pub fn zoom(&mut self, degrees: f32) {
        self.fov = (self.fov + degrees).clamp(20.0, 100.0);
    }
}

#[derive(Default)]
pub struct Input {
    keys: [bool; 6],
    pub dragging: bool,
    pub cursor: Option<(f64, f64)>,
}

impl Input {
    pub fn movement_key(&mut self, key: KeyCode, pressed: bool) {
        let index = match key {
            KeyCode::KeyW => 0,
            KeyCode::KeyS => 1,
            KeyCode::KeyD => 2,
            KeyCode::KeyA => 3,
            KeyCode::KeyE => 4,
            KeyCode::KeyQ => 5,
            _ => return,
        };
        self.keys[index] = pressed;
    }

    pub fn moving(&self) -> bool {
        self.keys.chunks_exact(2).any(|pair| pair[0] != pair[1])
    }

    pub fn advance(&self, pose: &mut Pose, speed: f32, seconds: f32) {
        let forward = pose.horizontal();
        let right = forward.cross(UP);
        let axis = |i: usize| f32::from(self.keys[i]) - f32::from(self.keys[i + 1]);
        let direction = forward * axis(0) + right * axis(2) + UP * axis(4);
        if let Some(unit) = direction.try_unit() {
            pose.eye += unit * (speed * seconds.clamp(0.0, 0.15));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose() -> Pose {
        Pose {
            eye: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            fov: 50.0,
        }
    }

    #[test]
    fn held_keys_use_elapsed_time_and_normalize_diagonal_speed() {
        let mut controls = Input::default();
        controls.movement_key(KeyCode::KeyW, true);
        controls.movement_key(KeyCode::KeyD, true);
        let mut a = pose();
        let mut b = pose();
        controls.advance(&mut a, 2.0, 0.1);
        for _ in 0..2 {
            controls.advance(&mut b, 2.0, 0.05);
        }
        assert!((a.eye - b.eye).length() < 1e-6);
        assert!((a.eye.length() - 0.2).abs() < 1e-6);
        controls.movement_key(KeyCode::KeyS, true);
        controls.movement_key(KeyCode::KeyA, true);
        assert!(!controls.moving());
        assert!(a.eye.x > 0.0 && a.eye.z < 0.0);
        controls.movement_key(KeyCode::KeyQ, true);
        controls.advance(&mut a, 2.0, 0.1);
        assert_eq!(a.eye.y, -0.2);
    }

    #[test]
    fn pointer_and_zoom_remain_valid_at_extremes() -> GpuResult<()> {
        let mut p = pose();
        p.look(150.0, -50_000.0);
        assert_eq!(p.pitch, 1.553_343);
        assert!(p.yaw > 0.0);
        p.zoom(-1_000.0);
        assert_eq!(p.fov, 20.0);
        assert!(p.camera([800, 600])?.forward().y > 0.99);
        p.look(0.0, 50_000.0);
        p.zoom(1_000.0);
        assert_eq!(p.fov, 100.0);
        assert!(p.camera([1280, 720])?.forward().y < -0.99);
        Ok(())
    }
}
