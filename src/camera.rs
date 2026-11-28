use crate::math::{Ray, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub(crate) origin: Vec3,
    pub(crate) forward: Vec3,
    pub(crate) horizontal: Vec3,
    pub(crate) vertical: Vec3,
}

impl Camera {
    pub fn origin(self) -> Vec3 {
        self.origin
    }

    pub fn forward(self) -> Vec3 {
        self.forward
    }

    pub fn vertical_fov_degrees(self) -> f32 {
        (2.0 * self.vertical.length().atan()).to_degrees()
    }

    pub fn look_at(
        origin: Vec3,
        target: Vec3,
        up: Vec3,
        vertical_fov_degrees: f32,
        aspect: f32,
    ) -> Result<Self, &'static str> {
        if !origin.is_finite() || !target.is_finite() || !up.is_finite() {
            return Err("camera vectors must be finite");
        }
        if !(0.0 < vertical_fov_degrees && vertical_fov_degrees < 180.0) {
            return Err("vertical FOV must be between 0 and 180 degrees");
        }
        if !aspect.is_finite() || aspect <= 0.0 {
            return Err("camera aspect must be finite and positive");
        }
        let forward = (target - origin)
            .try_unit()
            .ok_or("camera origin and target must differ")?;
        let up = up.try_unit().ok_or("camera up vector must be nonzero")?;
        let right = forward.cross(up);
        if right.length_squared() < 1.0e-10 {
            return Err("camera up vector must not be parallel to the view");
        }
        let right = right / right.length();
        let up = right.cross(forward);
        let half_height = (0.5 * vertical_fov_degrees.to_radians()).tan();
        let half_width = half_height * aspect;
        if half_height <= 0.0 || half_width <= 0.0 || !half_width.is_finite() {
            return Err("camera projection is outside the supported range");
        }
        Ok(Self {
            origin,
            forward,
            horizontal: right * half_width,
            vertical: up * half_height,
        })
    }

    /// Film coordinates run from the top-left (0, 0) to the bottom-right (1, 1).
    pub fn ray(&self, u: f32, v: f32) -> Ray {
        let direction =
            self.forward + self.horizontal * (2.0 * u - 1.0) + self.vertical * (1.0 - 2.0 * v);
        // Typical projections can normalize directly. Scale extreme values first
        // to avoid overflowing the length calculation.
        let length_squared = direction.length_squared();
        let unit = if length_squared.is_finite() {
            direction * length_squared.sqrt().recip()
        } else {
            direction.try_unit().expect("finite film coordinate")
        };
        Ray::new(self.origin, unit)
    }
}

pub const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

impl CameraPose {
    pub fn from_camera(camera: Camera) -> Self {
        let forward = camera.forward();
        Self {
            eye: camera.origin(),
            yaw: forward.x.atan2(-forward.z),
            pitch: forward.y.clamp(-1.0, 1.0).asin(),
            fov: camera.vertical_fov_degrees(),
        }
    }

    pub fn camera(self, [width, height]: [u32; 2]) -> Result<Camera, &'static str> {
        let ground = self.horizontal();
        let forward = ground * self.pitch.cos() + UP * self.pitch.sin();
        Camera::look_at(
            self.eye,
            self.eye + forward,
            UP,
            self.fov,
            width as f32 / height as f32,
        )
    }

    pub fn horizontal(self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    pub fn look(&mut self, dx: f64, dy: f64) {
        self.yaw = (self.yaw + dx as f32 * 0.004).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy as f32 * 0.004).clamp(-1.553_343, 1.553_343);
    }

    pub fn advance(&mut self, axis: Vec3, speed: f32, seconds: f32) {
        let forward = self.horizontal();
        let right = forward.cross(UP);
        let direction = right * axis.x + UP * axis.y + forward * axis.z;
        if let Some(unit) = direction.try_unit() {
            self.eye += unit * (speed * seconds.clamp(0.0, 0.15));
        }
    }

    pub fn zoom(&mut self, degrees: f32) {
        self.fov = (self.fov + degrees).clamp(20.0, 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_center_and_corner_orientation() {
        let camera = Camera::look_at(
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.0, 1.0, 0.0),
            90.0,
            800.0 / 600.0,
        )
        .unwrap();
        assert_eq!(
            camera.ray(400.0 / 800.0, 300.0 / 600.0).direction,
            Vec3::new(0.0, 0.0, -1.0)
        );
        let corner = camera.ray(0.0, 0.0).direction;
        assert!(corner.x < 0.0 && corner.y > 0.0 && corner.z < 0.0);
        assert!((corner.length() - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn invalid_camera_settings_are_rejected() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let front = Vec3::new(0.0, 0.0, -1.0);
        assert!(Camera::look_at(Vec3::ZERO, Vec3::ZERO, up, 90.0, 1.0).is_err());
        assert!(Camera::look_at(Vec3::ZERO, up, up, 90.0, 1.0).is_err());
        assert!(Camera::look_at(Vec3::ZERO, front, up, f32::NAN, 1.0).is_err());
        assert!(Camera::look_at(Vec3::ZERO, front, up, 90.0, 0.0).is_err());
        assert!(Camera::look_at(Vec3::ZERO, front, up, 180.0, 1.0).is_err());
    }
}
