use lumen::camera::CameraPose as Pose;
use lumen::math::Vec3;
use winit::keyboard::KeyCode;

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
        let axis = |i: usize| f32::from(self.keys[i]) - f32::from(self.keys[i + 1]);
        pose.advance(Vec3::new(axis(2), axis(4), axis(0)), speed, seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen::gpu::GpuResult;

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
