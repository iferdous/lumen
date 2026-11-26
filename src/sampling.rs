use std::f32::consts::{PI, TAU};

use crate::math::Vec3;

const MULTIPLIER: u32 = 747_796_405;
const INCREMENT: u32 = 2_891_336_453;
const PERMUTATION_MULTIPLIER: u32 = 277_803_737;

#[derive(Clone, Copy, Debug)]
pub struct SampleRng {
    state: u32,
}

impl SampleRng {
    /// Each camera path has an independent deterministic starting state.
    pub fn new(seed: u32, pixel_id: u32, sample_index: u32) -> Self {
        let pixel_seed = hash(hash(seed) ^ pixel_id);
        Self {
            state: hash(pixel_seed ^ sample_index),
        }
    }

    pub fn next_u32(&mut self) -> u32 {
        self.state = advance(self.state);
        permute(self.state)
    }

    pub fn uniform(&mut self) -> f32 {
        // Use the high 24 bits so even the largest result is strictly below 1.
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

fn advance(state: u32) -> u32 {
    state.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT)
}

fn permute(state: u32) -> u32 {
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(PERMUTATION_MULTIPLIER);
    (word >> 22) ^ word
}

fn hash(value: u32) -> u32 {
    permute(advance(value))
}

/// Returns a cosine-weighted unit direction and its solid-angle density.
pub fn cosine_hemisphere(normal: Vec3, radius_sample: f32, angle_sample: f32) -> (Vec3, f32) {
    let radius = radius_sample.sqrt();
    let (sin, cos) = (TAU * angle_sample).sin_cos();
    let z = (1.0 - radius_sample).sqrt();

    // The signed denominator stays away from zero at both poles.
    let sign = 1.0_f32.copysign(normal.z);
    let a = -1.0 / (sign + normal.z);
    let b = normal.x * normal.y * a;
    let tangent = Vec3::new(
        1.0 + sign * normal.x * normal.x * a,
        sign * b,
        -sign * normal.x,
    );
    let bitangent = Vec3::new(b, sign + normal.y * normal.y * a, -normal.y);
    (
        tangent * (radius * cos) + bitangent * (radius * sin) + normal * z,
        z * (1.0 / PI),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_rng_golden_stream_and_range() {
        let mut rng = SampleRng::new(42, 17, 3);
        assert_eq!(
            [
                rng.next_u32(),
                rng.next_u32(),
                rng.next_u32(),
                rng.next_u32()
            ],
            [570_294_654, 2_598_499_900, 1_995_377_253, 197_623_150]
        );
        let a = SampleRng::new(42, 17, 3).next_u32();
        assert_ne!(a, SampleRng::new(42, 18, 3).next_u32());
        assert_ne!(a, SampleRng::new(42, 17, 4).next_u32());
        assert_ne!(a, SampleRng::new(43, 17, 3).next_u32());
        for _ in 0..1_000 {
            assert!((0.0..1.0).contains(&rng.uniform()));
        }
    }

    #[test]
    fn cosine_sample_has_unit_length_and_expected_pdf_on_either_pole() {
        for normal in [
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(1.0, -2.0, 3.0).try_unit().unwrap(),
        ] {
            let (direction, pdf) = cosine_hemisphere(normal, 0.75, 0.33);
            assert!((direction.length() - 1.0).abs() < 1.0e-6);
            assert!((direction.dot(normal) - 0.5).abs() < 1.0e-6);
            assert!((pdf - 0.5 / PI).abs() < 1.0e-6);
        }
    }
}
