use crate::camera::{CameraPose, UP};
use crate::math::Vec3;
use serde_json::Value;

pub const PATHS: &str = include_str!("../benchmarks/paths/native-v1.json");
type PathResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct MotionPath {
    cycle: f32,
    translation: Vec3,
    yaw: f32,
    pitch: f32,
}

impl MotionPath {
    pub fn load(scene: &str) -> PathResult<Self> {
        let source: Value = serde_json::from_str(PATHS)?;
        let setting = |key: &str| -> PathResult<f32> {
            let value = source[scene][key]
                .as_f64()
                .ok_or_else(|| format!("path missing {scene}.{key}"))?;
            Ok(value as f32)
        };
        Ok(Self {
            cycle: setting("cycle_seconds")?,
            translation: Vec3::new(
                setting("lateral_metres")?,
                setting("vertical_metres")?,
                setting("forward_metres")?,
            ),
            yaw: setting("yaw_degrees")?.to_radians(),
            pitch: setting("pitch_degrees")?.to_radians(),
        })
    }

    pub fn pose(&self, start: CameraPose, seconds: f32) -> CameraPose {
        let turn = seconds / self.cycle * std::f32::consts::TAU;
        let forward = start.horizontal();
        let right = forward.cross(UP);
        let offset = right * (self.translation.x * turn.sin())
            + UP * (self.translation.y * (2.0 * turn).sin())
            + forward * (self.translation.z * (1.0 - turn.cos()) * 0.5);
        CameraPose {
            eye: start.eye + offset,
            yaw: start.yaw + self.yaw * turn.sin(),
            pitch: start.pitch + self.pitch * (2.0 * turn).sin(),
            ..start
        }
    }
}
